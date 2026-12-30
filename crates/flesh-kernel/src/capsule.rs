use std::f32::consts::{FRAC_PI_2, PI, TAU};

use glam::{Quat, Vec2, Vec3};

use crate::{
    Contour, CrossSection, Distance, Miter, Shaped,
    clay::share_out,
    contour::turned_ends,
    memo::{Digest, Memo},
};

/// Headroom on the sampled slope bound. See [`TaperedCapsule::slope_bound`].
const SLOPE_MARGIN: f32 = 1.05;
/// See [`TaperedCapsule::measured_slope`].
static SLOPES: Memo<f32, 8192> = Memo::new();
/// The steepest that the profile of a swelling gets, for one of height and length 1.
const SWELL_SLOPE: f32 = 3.0793;
/// The most that a cap goes on with the slope of a curved bone. Beyond that it would
/// turn into a spike.
const STEEPEST_CAP: f32 = 0.5;
/// How far from a bowed capsule the closest place on it is still looked for, relative to
/// its radius. From further away the closest place straight across the bone has to do.
const BOW_NEAR: f32 = 3.0;

/// A point described by the bone it sits on, so it can follow that bone anywhere.
///
/// Any point has coordinates on any bone, and [`TaperedCapsule::point`] turns
/// them back into the same point. Unlike an angle around the bone, `direction`
/// also works on the end caps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coords {
    /// Position along the bone, from 0 to 1.
    pub t: f32,
    /// Unit direction from the bone to the point, in the bone's own frame: side,
    /// along, front. Square to the bone except on the end caps, whatever the
    /// taper, so it means the same place after the bone stretches.
    pub direction: Vec3,
    /// Distance above the bone's surface, measured along `direction`.
    pub height: f32,
}

/// How a capsule bows and twists on the way from its start to its end.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bow {
    /// Which way it goes at each end, off the straight line: sideways and to the front,
    /// for the whole length of the bone.
    pub slopes: [Vec2; 2],
    /// How far the section is turned at each end, from the front to the side.
    pub twist: [f32; 2],
}

impl Bow {
    /// How far off the straight line it is at `t`. It goes on straight past the ends.
    pub(crate) fn offset(&self, t: f32) -> Vec2 {
        let [a, b] = self.slopes;
        let past = t;
        let t = t.clamp(0.0, 1.0);
        let on = a * (t * (1.0 - t) * (1.0 - t)) - b * (t * t * (1.0 - t));
        on + a * past.min(0.0) + b * (past - 1.0).max(0.0)
    }

    /// Which way it goes at `t`, off the straight line, for the whole length of the bone.
    fn slope(&self, t: f32) -> Vec2 {
        let [a, b] = self.slopes;
        let t = t.clamp(0.0, 1.0);
        a * ((1.0 - t) * (1.0 - 3.0 * t)) - b * (t * (2.0 - 3.0 * t))
    }

    fn turn(&self, t: f32) -> Vec2 {
        let [a, b] = self.twist;
        Vec2::from_angle(a + (b - a) * t.clamp(0.0, 1.0))
    }

    /// The most that it is off the line anywhere.
    fn most(&self) -> f32 {
        let [a, b] = self.slopes.map(Vec2::length);
        // A curve like that peaks at 4/27 of its slope.
        0.149 * (a + b)
    }
}

/// The line in the middle of a bone, to draw it or to point at it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BoneLine {
    pub ends: [Vec3; 2],
    /// How it leaves the straight line at each end, for its whole length. Zero if it does not.
    ways: [Vec3; 2],
}

impl BoneLine {
    /// The straight pieces that a curved one is drawn in.
    const PIECES: usize = 12;

    pub fn is_straight(&self) -> bool {
        self.ways == [Vec3::ZERO; 2]
    }

    fn at(&self, t: f32) -> Vec3 {
        let [start, end] = self.ends;
        let [a, b] = self.ways;
        let s = 1.0 - t;
        start.lerp(end, t) + a * (t * s * s) - b * (t * t * s)
    }

    /// Straight pieces that look like it, one after the other.
    pub fn pieces(self) -> impl Iterator<Item = [Vec3; 2]> {
        let count = if self.is_straight() { 1 } else { Self::PIECES };
        let at = move |i: usize| match i {
            0 => self.ends[0],
            _ if i == count => self.ends[1],
            _ => self.at(i as f32 / count as f32),
        };
        (0..count).map(move |i| [at(i), at(i + 1)])
    }
}

/// A capsule whose radius runs from `r0` to `r1` and whose cross-section can
/// change along its length.
///
/// With round sections this is the exact distance to the convex hull of the two
/// end spheres. Shaped sections push the surface in and out along rays from the
/// bone, which keeps the surface exact but only approximates distance away
/// from it. The [`Distance`] carries a slope that makes up for that.
#[derive(Clone, Debug, PartialEq)]
pub struct TaperedCapsule {
    start: Vec3,
    side: Vec3,
    axis: Vec3,
    front: Vec3,
    /// Zero when the capsule is a single sphere.
    inv_length: f32,
    /// How far the closest sphere slides along the bone per unit of distance
    /// from it. Zero without taper.
    lean: f32,
    /// How fast the radius changes at each end, per length of the bone, beyond an
    /// even taper. Zero unless curved.
    bend: [f32; 2],
    /// How much thicker it is halfway along. Below zero it is thinner.
    swell: f32,
    /// See [`bowed`](Self::bowed). Zero when it is straight.
    bow: Bow,
    /// The slopes at each end of the bow that somebody gave the bone it is on. Whatever sits on
    /// it follows this one. Zero when it is straight.
    curve: [Vec2; 2],
    /// See [`wrung`](Self::wrung).
    wring: [f32; 2],
    r0: f32,
    r1: f32,
    sections: [CrossSection; 2],
    shaped: Option<Shaped>,
    miter: Miter,
    slope_bound: f32,
}

/// The part of `front` square to a bone, or an arbitrary side if it runs along
/// the bone.
pub fn square_front(front: Vec3, axis: Vec3) -> Vec3 {
    let square = front.reject_from_normalized(axis);
    // Rounding leaves a little of a front that runs along the bone.
    if square.length() <= 1e-5 * front.length() {
        return axis.any_orthonormal_vector();
    }
    square.normalize()
}

impl TaperedCapsule {
    /// `front` picks which way the section's front faces. Only the part of it
    /// perpendicular to the bone counts.
    ///
    /// If one end sphere swallows the other, the result is the larger sphere.
    pub fn new(
        start: Vec3,
        end: Vec3,
        r0: f32,
        r1: f32,
        front: Vec3,
        sections: [CrossSection; 2],
    ) -> Self {
        Self::build(start, end, [r0, r1], front, sections, None)
    }

    /// Like [`new`](Self::new), but the radius follows a curve that starts and ends
    /// with the given slopes, in radius per length. Bones that agree on the slope
    /// where they meet show no ring there. The caps go on with the slope, so that
    /// neither bone's cap sticks out of the other.
    ///
    /// The distance is measured straight out from the bone. That overestimates on
    /// steep parts, which the slope bound makes up for.
    pub fn curved(
        start: Vec3,
        end: Vec3,
        radii: [f32; 2],
        slopes: [f32; 2],
        front: Vec3,
        sections: [CrossSection; 2],
    ) -> Self {
        Self::build(start, end, radii, front, sections, Some(slopes))
    }

    fn build(
        start: Vec3,
        end: Vec3,
        [r0, r1]: [f32; 2],
        front: Vec3,
        sections: [CrossSection; 2],
        slopes: Option<[f32; 2]>,
    ) -> Self {
        let bone = end - start;
        let length = bone.length();
        let axis = bone.try_normalize().unwrap_or(Vec3::Y);
        let front = square_front(front, axis);
        let side = axis.cross(front);

        let taper = (r1 - r0) / length;
        let mut capsule = if length > 0.0 && taper.abs() < 0.999 {
            Self {
                start,
                side,
                axis,
                front,
                inv_length: 1.0 / length,
                lean: if slopes.is_some() {
                    0.0
                } else {
                    taper / (1.0 - taper * taper).sqrt()
                },
                bend: slopes.map_or([0.0; 2], |slopes| slopes.map(|m| m * length - (r1 - r0))),
                swell: 0.0,
                bow: Bow::default(),
                curve: [Vec2::ZERO; 2],
                wring: [0.0; 2],
                r0,
                r1,
                sections,
                shaped: None,
                miter: Miter::default(),
                slope_bound: 1.0,
            }
        } else {
            let (center, radius, section) = if r0 > r1 {
                (start, r0, sections[0])
            } else {
                (end, r1, sections[1])
            };
            Self {
                start: center,
                side,
                axis,
                front,
                inv_length: 0.0,
                lean: 0.0,
                bend: [0.0; 2],
                swell: 0.0,
                bow: Bow::default(),
                curve: [Vec2::ZERO; 2],
                wring: [0.0; 2],
                r0: radius,
                r1: radius,
                sections: [section; 2],
                shaped: None,
                miter: Miter::default(),
                slope_bound: 1.0,
            }
        };
        if sections != [CrossSection::ROUND; 2] {
            capsule.slope_bound = capsule.measured_slope() * SLOPE_MARGIN;
        } else if slopes.is_some() {
            // Out from the bone the distance has a slope of 1, and along it that of
            // the radius.
            let body = capsule.steepest_radius().hypot(1.0);
            let caps = [0.0, 1.0].map(|t| 1.0 / (1.0 - capsule.cap_slope(t).powi(2)).sqrt());
            capsule.slope_bound = body.max(caps[0]).max(caps[1]);
        }
        capsule
    }

    /// The same capsule, but this much thicker halfway along, or thinner below zero.
    /// The ends stay as they are, and level where they meet the caps. A single sphere
    /// does not change.
    pub fn swollen(mut self, swell: f32) -> Self {
        if self.inv_length == 0.0 || swell == 0.0 {
            return self;
        }
        self.swell = swell;
        let is_plain = self.sections == [CrossSection::ROUND; 2] && self.bend == [0.0; 2];
        self.slope_bound = if is_plain {
            // This goes along the cone, and the slope of the cone goes out of it.
            let along = SWELL_SLOPE * swell * self.inv_length * self.lean.hypot(1.0);
            along.hypot(1.0)
        } else {
            self.measured_slope() * SLOPE_MARGIN
        };
        self
    }

    /// The same capsule with flesh of any shape on it. What it is on should be
    /// [`curved`](Self::curved), or the shape is stretched along the bone.
    ///
    /// The caps go on with the shape beyond the ends of the bone. The next bone of the
    /// limb has that there, so neither cap sticks out of the other.
    pub fn shaped(mut self, shaped: Option<Shaped>) -> Self {
        if shaped.is_some() {
            self.shaped = shaped;
            self.slope_bound = self.measured_slope() * SLOPE_MARGIN;
        }
        self
    }

    /// The same capsule along the smooth line of its limb. This goes before
    /// [`shaped`](Self::shaped), and does nothing for a capsule without a shape.
    pub fn mitred(mut self, miter: Miter) -> Self {
        self.miter = miter;
        self
    }

    /// See [`mitred`](Self::mitred). Straight for a capsule without a shape.
    pub fn miter(&self) -> Miter {
        if self.shaped.is_some() && self.inv_length > 0.0 {
            self.miter
        } else {
            Miter::default()
        }
    }

    /// The same capsule with its flesh turned about the bone, by this much at its start and
    /// at its end and evenly in between, on top of any other turn. The bone stays as it is.
    /// This goes last, because the rest of its shape decides how steep that makes it.
    pub fn wrung(mut self, wring: [f32; 2]) -> Self {
        if wring == [0.0; 2] {
            return self;
        }
        self.wring = wring;
        self.miter = self.miter.wrung(wring, self.widest() * self.inv_length);
        // The line of a curved limb goes on into the next bone, so its ends turn as well.
        if self.curve != [Vec2::ZERO; 2] {
            self.curve = turned_ends(self.curve, wring);
            if self.shaped.is_none() {
                self.bow.slopes = self.curve;
                self.slope_bound = self.slope_bound.max(self.bowed_slope());
            }
        }
        let is_round = self.sections == [CrossSection::ROUND; 2] && self.shaped.is_none();
        if self.inv_length > 0.0 && !is_round {
            // How steep it is around the bone, at most, is how steep it gets along it.
            let around = (self.slope_bound * self.slope_bound - 1.0).max(0.0).sqrt();
            let turning = (wring[1] - wring[0]).abs() * self.inv_length;
            self.slope_bound += around * turning * self.widest();
        }
        self
    }

    /// See [`wrung`](Self::wrung).
    pub fn wring(&self) -> [f32; 2] {
        self.wring
    }

    /// How far its flesh is turned about the bone at `t`.
    fn wrung_by(&self, t: f32) -> f32 {
        let [from, to] = self.wring;
        from + (to - from) * t.clamp(0.0, 1.0)
    }

    /// A direction in the frame of the bone, or of a section, seen from the flesh at `t`.
    /// With `is_back`, the other way around.
    fn unwrung(&self, t: f32, n: Vec3, is_back: bool) -> Vec3 {
        if self.wring == [0.0; 2] {
            return n;
        }
        let angle = self.wrung_by(t);
        Quat::from_rotation_y(if is_back { angle } else { -angle }) * n
    }

    /// See [`shaped`](Self::shaped).
    pub fn shape(&self) -> Option<&Shaped> {
        self.shaped.as_ref()
    }

    /// A capsule along a curve between its ends. Its radius has these slopes there, as in
    /// [`curved`](Self::curved). Where two of them agree on the slope and go the same way at
    /// the end that they share, they make one smooth shape. If one end swallows the other, the bow does not matter.
    pub fn bowed(
        start: Vec3,
        end: Vec3,
        radii: [f32; 2],
        slopes: [f32; 2],
        front: Vec3,
        sections: [CrossSection; 2],
        bow: Bow,
    ) -> Self {
        let round = [CrossSection::ROUND; 2];
        let mut capsule = Self::build(start, end, radii, front, round, Some(slopes));
        capsule.sections = sections;
        if capsule.inv_length > 0.0 {
            capsule.bow = bow;
        }
        capsule.slope_bound = capsule.bowed_slope();
        capsule
    }

    /// The same capsule along a curve between its ends, whatever else it is like. This goes
    /// after its shape is known. One with flesh of any shape has a [`miter`](Self::mitred) for
    /// that, and here only what sits on it learns of it.
    pub(crate) fn along(mut self, slopes: [Vec2; 2]) -> Self {
        if slopes == [Vec2::ZERO; 2] || self.inv_length == 0.0 {
            return self;
        }
        let length = self.length();
        self.curve = slopes.map(|slope| slope * length);
        if self.shaped.is_some() {
            return self;
        }
        self.bow = Bow {
            slopes: slopes.map(|slope| slope * length),
            twist: [0.0; 2],
        };
        // It is steeper in the air on the inside of the bend than on the skin.
        let measured = self.measured_slope() * SLOPE_MARGIN;
        self.slope_bound = measured.max(self.bowed_slope());
        self
    }

    /// The steepest slope of a bowed capsule, or a bit more. There can be hundreds, all
    /// new in every pose, so nothing is measured.
    fn bowed_slope(&self) -> f32 {
        let most = |of: fn(&CrossSection) -> f32| {
            let [a, b] = [0, 1].map(|end| of(&self.sections[end]));
            (a.max(b), (a - b).abs())
        };
        let (aspect, _) = most(|section| section.aspect.max(1.0 / section.aspect));
        let (widest, widens) = most(CrossSection::max_reach);
        // Straight out of an ellipse is at most this far off from its middle.
        let around = (0.5 * (aspect - 1.0 / aspect)).hypot(1.0);
        let [a, b] = self.bow.slopes.map(Vec2::length);
        let [from, to] = self.bow.twist;
        let radius = self.r0.max(self.r1) * widest;
        let turning = (to - from).abs() * radius;
        // An S-curve is half as steep again in its middle as a straight line.
        let widening = self.r0.max(self.r1) * widens;
        let rising = self.steepest_radius() * widest + 1.5 * widening * self.inv_length;
        let along = rising + (a.max(b) + turning) * around * self.inv_length;
        // On the caps, the way out can lean along it.
        let shear = a.max(b) * self.inv_length;
        let cap = around * 0.5 * (shear + shear.hypot(2.0));
        let leans = [0.0, 1.0].map(|t| 1.0 / (1.0 - self.cap_slope(t).powi(2)).sqrt());
        around.hypot(along).max(cap * leans[0].max(leans[1]))
    }

    pub fn sphere(center: Vec3, radius: f32) -> Self {
        let round = [CrossSection::ROUND; 2];
        Self::new(center, center, radius, radius, Vec3::Z, round)
    }

    /// The same capsule after turning about `pivot` and moving that to `to`. Much
    /// cheaper than making a new one, which has to measure its slope.
    pub(crate) fn carried(&self, pivot: Vec3, turn: Quat, to: Vec3) -> Self {
        Self {
            start: to + turn * (self.start - pivot),
            side: turn * self.side,
            axis: turn * self.axis,
            front: turn * self.front,
            ..self.clone()
        }
    }

    /// The same capsule between other ends.
    pub(crate) fn between(&self, [start, end]: [Vec3; 2]) -> Self {
        let bone = end - start;
        let length = bone.length();
        if self.inv_length == 0.0 || length < 1e-6 {
            return Self {
                start,
                ..self.clone()
            };
        }
        let axis = bone / length;
        let turn = Quat::from_rotation_arc(self.axis, axis);
        let mut capsule = Self {
            start,
            side: turn * self.side,
            axis,
            front: turn * self.front,
            inv_length: 1.0 / length,
            ..self.clone()
        };
        capsule.slope_bound = self.slope_bound.max(capsule.bowed_slope());
        capsule
    }

    pub fn distance(&self, p: Vec3) -> Distance {
        Distance {
            value: self.height(p),
            slope: self.slope_bound,
        }
    }

    /// Distance to the piece of the capsule between two places along the bone.
    pub(crate) fn distance_within(&self, p: Vec3, span: [f32; 2]) -> f32 {
        let (t, away, n) = self.project_within(p, span);
        away - self.surface_near(t, n, away)
    }

    /// Distance to the ball of flesh that the bone starts from.
    pub fn start_ball(&self, p: Vec3) -> f32 {
        let mut q = self.in_frame(p);
        let miter = self.miter();
        if !miter.is_straight() {
            q = miter
                .frame(0.0, self.wring[0])
                .map(|axis| axis.dot(q))
                .into();
        } else {
            q = self.unwrung(0.0, q, false);
        }
        let away = q.length();
        let n = if away > 0.0 { q / away } else { Vec3::Z };
        away - self.surface_near(0.0, n, away)
    }

    pub fn coords(&self, p: Vec3) -> Coords {
        let (t, away, n) = self.project(p);
        let tilt = n.y.atan2(n.x.hypot(n.z));
        let lean = self.body_tilt();
        Coords {
            t,
            direction: tilted(n, (tilt - lean) * FRAC_PI_2 / cap_span(tilt < lean, lean)),
            height: away - self.surface(t, n),
        }
    }

    /// The point that has these coordinates on this bone.
    pub fn point(&self, at: Coords) -> Vec3 {
        let n = at.direction;
        let tilt = n.y.atan2(n.x.hypot(n.z));
        let lean = self.body_tilt();
        let n = tilted(n, lean + tilt * cap_span(tilt < 0.0, lean) / FRAC_PI_2);
        self.place(at.t, n * (self.surface(at.t, n) + at.height))
    }

    /// The place on the skin at `t` along the bone and this far around it, as an angle from
    /// the front to the side, and how far that is from the bone.
    pub fn skin_at(&self, t: f32, around: f32) -> (Vec3, f32) {
        let (sin, cos) = around.sin_cos();
        let n = Vec3::new(sin, 0.0, cos);
        let away = self.surface(t, n);
        (self.place(t, n * away), away)
    }

    /// Angles that the start and end caps cover, from their edge to their pole.
    /// The caps of a cone share a half turn unevenly.
    pub(crate) fn cap_spans(&self) -> [f32; 2] {
        [true, false].map(|start| cap_span(start, self.body_tilt()))
    }

    /// Steepest slope of the distance outside the surface.
    ///
    /// Exact for round sections, and 1 if they are not curved. For shaped ones it
    /// is measured on the surface, where the slope peaks, and padded by 5%, so it
    /// is a well-tested estimate and not a proof.
    pub fn slope_bound(&self) -> f32 {
        self.slope_bound
    }

    pub fn start(&self) -> Vec3 {
        self.start
    }

    /// Unit vectors for the section's side, the bone's direction, and the
    /// section's front.
    pub fn frame(&self) -> [Vec3; 3] {
        [self.side, self.axis, self.front]
    }

    /// The same for the flesh at `t`, which may be [wrung](Self::wrung).
    pub fn frame_at(&self, t: f32) -> [Vec3; 3] {
        let turn = Quat::from_axis_angle(self.axis, self.wrung_by(t));
        self.frame().map(|way| turn * way)
    }

    /// The place in the middle of the limb at `t`, on the curve if the bone has one.
    pub fn middle(&self, t: f32) -> Vec3 {
        let straight = self.start.lerp(self.end(), t);
        if self.curve == [Vec2::ZERO; 2] {
            return straight;
        }
        let off = self.curve_only().offset(t);
        straight + self.side * off.x + self.front * off.y
    }

    /// The line in its middle.
    pub fn line(&self) -> BoneLine {
        BoneLine {
            ends: [self.start(), self.end()],
            ways: self.curve.map(|way| self.side * way.x + self.front * way.y),
        }
    }

    /// The frame there, for whatever sits on the limb: it turns with the curve.
    pub(crate) fn seat_frame(&self, t: f32) -> [Vec3; 3] {
        let frame = self.frame_at(t);
        if self.curve == [Vec2::ZERO; 2] {
            return frame;
        }
        let slope = self.curve_only().slope(t) * self.inv_length;
        let way = self.axis + self.side * slope.x + self.front * slope.y;
        let turn = Quat::from_rotation_arc(self.axis, way.normalize_or(self.axis));
        frame.map(|side| turn * side)
    }

    fn curve_only(&self) -> Bow {
        Bow {
            slopes: self.curve,
            twist: [0.0; 2],
        }
    }

    pub fn inv_length(&self) -> f32 {
        self.inv_length
    }

    pub fn lean(&self) -> f32 {
        self.lean
    }

    /// The slopes of a [`curved`](Self::curved) radius at each end, less the even
    /// taper, for the whole length of the bone.
    pub fn bend(&self) -> [f32; 2] {
        self.bend
    }

    /// See [`swollen`](Self::swollen).
    pub fn swell(&self) -> f32 {
        self.swell
    }

    /// See [`bowed`](Self::bowed).
    pub fn bow(&self) -> Bow {
        self.bow
    }

    pub fn radii(&self) -> [f32; 2] {
        [self.r0, self.r1]
    }

    /// No part of the flesh is further from the bone than this, but for its sections.
    pub fn thickest(&self) -> f32 {
        let most = self
            .shaped
            .as_ref()
            .map_or(1.0, |shaped| shaped.contour.most());
        self.r0.max(self.r1) * most
    }

    pub fn sections(&self) -> [CrossSection; 2] {
        self.sections
    }

    pub fn end(&self) -> Vec3 {
        self.start + self.axis * self.length()
    }

    /// Center and radius of a sphere around the whole capsule.
    ///
    /// The distance is never less than the distance to this sphere, which makes
    /// it a cheap test for skipping the capsule.
    pub fn bounding_sphere(&self) -> (Vec3, f32) {
        let half = 0.5 * self.length();
        (
            self.start + self.axis * half,
            half + self.widest() + self.bow.most() + self.miter().most() * self.length(),
        )
    }

    /// No part of the flesh is further from the bone than this.
    fn widest(&self) -> f32 {
        // Between its ends the section never reaches further than the wider of
        // the two aspects with the stronger pinch.
        let [a, b] = self.sections;
        let pinch = a.pinch.max(b.pinch);
        let widest = |s: CrossSection| CrossSection { pinch, ..s }.max_reach();
        let bulge = 0.25 * (self.bend[0].max(0.0) + (-self.bend[1]).max(0.0));
        // A cap that goes on widening reaches furthest at its pole.
        let cap = |t: f32| self.radius(t) / (1.0 - self.cap_slope(t).abs());
        let body = self.r0.max(self.r1) + bulge + self.swell.max(0.0);
        let most = self
            .shaped
            .as_ref()
            .map_or(1.0, |shaped| shaped.contour.most());
        body.max(cap(0.0)).max(cap(1.0)) * widest(a).max(widest(b)) * most
    }

    /// Whether two of them are the same, give or take what rounding does.
    pub(crate) fn is_like(&self, other: &Self) -> bool {
        let near = |a: Vec3, b: Vec3| a.distance_squared(b) < 1e-11;
        near(self.start(), other.start())
            && near(self.end(), other.end())
            && self
                .frame()
                .iter()
                .zip(other.frame())
                .all(|(a, b)| near(*a, b))
            && self.radii() == other.radii()
            && self.sections() == other.sections()
            && self.swell() == other.swell()
            && self.bend() == other.bend()
            && self.shaped == other.shaped
            && self.miter() == other.miter()
            && self.wring == other.wring
            && self.bow() == other.bow()
            && self.curve == other.curve
    }

    pub fn length(&self) -> f32 {
        if self.inv_length > 0.0 {
            1.0 / self.inv_length
        } else {
            0.0
        }
    }

    pub fn radius(&self, t: f32) -> f32 {
        let [b0, b1] = self.bend;
        let curve = t * (1.0 - t) * (b0 * (1.0 - t) - b1 * t);
        let hump = 4.0 * t * (1.0 - t);
        self.r0 + (self.r1 - self.r0) * t + curve + self.swell * hump * hump
    }

    /// How fast the radius of a bone that is not swollen changes along it.
    fn radius_slope(&self, t: f32) -> f32 {
        let [b0, b1] = self.bend;
        let curve = b0 * (1.0 - t) * (1.0 - 3.0 * t) - b1 * t * (2.0 - 3.0 * t);
        (self.r1 - self.r0 + curve) * self.inv_length
    }

    /// The most that the radius changes per unit along the bone.
    fn steepest_radius(&self) -> f32 {
        let [b0, b1] = self.bend;
        let slope = |t: f32| self.radius_slope(t).abs();
        // The slope is a parabola, so it peaks at an end or at its turning point.
        let turn = (2.0 * b0 + b1) / (3.0 * (b0 + b1));
        let turn = if turn.is_finite() {
            turn.clamp(0.0, 1.0)
        } else {
            0.0
        };
        slope(0.0).max(slope(1.0)).max(slope(turn))
    }

    /// Distance from the bone to its surface at `t` in direction `n`.
    fn surface(&self, t: f32, n: Vec3) -> f32 {
        if self.shaped.is_none() || n.y == 0.0 {
            return self.surface_near(t, n, 0.0);
        }
        // How far out it is depends on how far along that is, so close in on it.
        let (mut low, mut high) = (0.0, self.radius(t) * Contour::OUT[1]);
        for _ in 0..24 {
            let away = 0.5 * (low + high);
            if away < self.surface_near(t, n, away) {
                low = away;
            } else {
                high = away;
            }
        }
        0.5 * (low + high)
    }

    /// The same as seen from a point that is `away` from the bone.
    fn surface_near(&self, t: f32, n: Vec3, away: f32) -> f32 {
        self.radius(t)
            * CrossSection::between(self.sections[0], self.sections[1], t).reach(n)
            * self.out(t, n, away)
            / (1.0 - self.cap_slope(t) * n.y)
    }

    /// How much further out the skin is for the shape of the flesh.
    fn out(&self, t: f32, n: Vec3, away: f32) -> f32 {
        let Some(Shaped { contour, span }) = &self.shaped else {
            return 1.0;
        };
        // A point past the end of the bone is on a section further along. So what a bone
        // has there stays below the skin of the next one, also where that gets thin fast.
        let away = away.min(self.radius(t) * Contour::OUT[1]);
        let along = self.miter.along(t + n.y * away * self.inv_length);
        contour.at(span[0] + (span[1] - span[0]) * along, n)
    }

    /// How fast the radius of a cap at `t` changes along the bone. Only a curved bone's
    /// caps do that. Others lean instead. On the body of a curved bone, `n` never points
    /// along it, so this matters on the caps alone.
    fn cap_slope(&self, t: f32) -> f32 {
        if self.bend == [0.0; 2] {
            return 0.0;
        }
        self.radius_slope(t).clamp(-STEEPEST_CAP, STEEPEST_CAP)
    }

    /// Position along the bone of the sphere closest to `p`, the distance from
    /// that sphere's center to `p`, and the direction in the bone's frame.
    fn project(&self, p: Vec3) -> (f32, f32, Vec3) {
        self.project_within(p, [0.0, 1.0])
    }

    fn project_within(&self, p: Vec3, [from, to]: [f32; 2]) -> (f32, f32, Vec3) {
        let miter = self.miter();
        if !miter.is_straight() {
            let q = self.in_frame(p);
            let t = miter.section(q * self.inv_length).clamp(from, to);
            let q = q - miter.middle(t) * self.length();
            let away = q.length();
            let n = miter.frame(t, self.wrung_by(t)).map(|axis| axis.dot(q));
            let n = if away > 0.0 {
                Vec3::from(n) / away
            } else {
                Vec3::Z
            };
            return (t, away, n);
        }
        let Vec3 { x, y, z } = self.unbowed(self.in_frame(p));
        let off_axis = (x * x + z * z).sqrt();
        let t = ((y + off_axis * self.lean) * self.inv_length).clamp(from, to);
        let q = Vec3::new(x, y - t * self.length(), z);
        let away = q.length();
        let n = if away > 0.0 { q / away } else { Vec3::Z };
        (t, away, self.unwrung(t, n, false))
    }

    /// `p` relative to the start of the bone, in the bone's frame.
    fn in_frame(&self, p: Vec3) -> Vec3 {
        let d = p - self.start;
        Vec3::new(d.dot(self.side), d.dot(self.axis), d.dot(self.front))
    }

    fn height(&self, p: Vec3) -> f32 {
        let (t, away, n) = self.project(p);
        away - self.surface_near(t, n, away)
    }

    /// The point offset by `q`, in the bone's frame, from the bone at `t`.
    fn place(&self, t: f32, q: Vec3) -> Vec3 {
        let miter = self.miter();
        if !miter.is_straight() {
            let [side, along, front] = miter.frame(t, self.wrung_by(t));
            let q = miter.middle(t) * self.length() + side * q.x + along * q.y + front * q.z;
            return self.start + self.side * q.x + self.axis * q.y + self.front * q.z;
        }
        let q = self.unwrung(t, q, true);
        let goal = Vec3::new(q.x, t * self.length() + q.y, q.z);
        let mut at = goal;
        if self.bow != Bow::default() {
            for _ in 0..12 {
                at += self.turned_back(goal - self.unbowed(at), at.y * self.inv_length);
            }
        }
        self.start + self.axis * at.y + self.side * at.x + self.front * at.z
    }

    /// An offset from the straight bone, turned like the section at `t`.
    fn turned_back(&self, q: Vec3, t: f32) -> Vec3 {
        let turn = self.bow.turn(t);
        Vec3::new(
            q.x * turn.x + q.z * turn.y,
            q.y,
            q.z * turn.x - q.x * turn.y,
        )
    }

    /// Where a point in the bone's frame would be if it were straight: as far along, and as
    /// far from the curve. Two pieces that go the same way where they meet agree on that.
    fn unbowed(&self, q: Vec3) -> Vec3 {
        if self.bow == Bow::default() {
            return q;
        }
        let t = q.y * self.inv_length;
        let off = Vec2::new(q.x, q.z) - self.bow.offset(t);
        // The closest place on the curve is where that goes square to the way there.
        let way = self.bow.slope(t) * self.inv_length;
        let near = BOW_NEAR * self.r0.max(self.r1);
        let near = (near / off.length().max(1e-20)).min(1.0);
        let along = near * off.dot(way) / (1.0 + way.length_squared());
        let y = q.y + along;
        let t = y * self.inv_length;
        let off = Vec2::new(q.x, q.z) - self.bow.offset(t);
        let away = off.length_squared();
        let off = off * ((away + along * along) / away.max(1e-20)).sqrt();
        // Past the ends the curve is longer than the straight line.
        let on = y.clamp(0.0, self.length());
        let past = (y - on) * (self.bow.slope(t) * self.inv_length).length().hypot(1.0);
        let turn = self.bow.turn(t);
        // From the front to the side.
        Vec3::new(
            off.x * turn.x - off.y * turn.y,
            on + past,
            off.x * turn.y + off.y * turn.x,
        )
    }

    /// How far the way out of the bone leans along it, between the caps. A
    /// tapered bone's closest sphere is not straight below the surface.
    fn body_tilt(&self) -> f32 {
        -self.lean.atan()
    }

    /// The steepest slope that [`sample_slope`](Self::sample_slope) finds. That takes long,
    /// and a pose turns and moves bones without changing their shape, so it is remembered.
    ///
    /// It is measured on a bone of nearly the same shape, always the same one, so that it
    /// makes no difference what was measured before.
    fn measured_slope(&self) -> f32 {
        // Turning a bone changes the last digits of all its numbers.
        const STEPS: f32 = 16384.0;
        // Finding out about flesh with a shape takes milliseconds, and where a limb glides its
        // proportions change with every pose. This is well within the margin.
        const ROUGH_STEPS: f32 = 1024.0;
        let mut digest = Digest::new();
        let mut round_to = |n: f32, steps: f32| {
            let whole = (n * steps).round();
            digest.put(whole as i32);
            whole / steps
        };
        let size_steps = if self.shaped.is_some() {
            ROUGH_STEPS
        } else {
            STEPS
        };
        // Only its proportions matter.
        let size = self.length().max(self.r0).max(self.r1);
        let share = 1.0 / size;
        if !share.is_finite() {
            return self.sample_slope();
        }
        let miter = self.miter();
        let length = round_to(self.length() * share, size_steps);
        let shape = Self {
            start: Vec3::ZERO,
            side: Vec3::X,
            axis: Vec3::Y,
            front: Vec3::Z,
            inv_length: if length > 0.0 { 1.0 / length } else { 0.0 },
            lean: round_to(self.lean, STEPS),
            bend: self.bend.map(|n| round_to(n * share, size_steps)),
            swell: round_to(self.swell * share, size_steps),
            bow: Bow {
                slopes: self
                    .bow
                    .slopes
                    .map(|v| (v * share).map(|n| round_to(n, STEPS))),
                twist: self.bow.twist.map(|n| round_to(n, STEPS)),
            },
            r0: round_to(self.r0 * share, size_steps),
            r1: round_to(self.r1 * share, size_steps),
            curve: [Vec2::ZERO; 2],
            wring: [0.0; 2],
            sections: self.sections.map(|section| CrossSection {
                aspect: round_to(section.aspect, STEPS),
                pinch: round_to(section.pinch, STEPS),
                flatten: round_to(section.flatten, STEPS),
            }),
            miter: Miter {
                slopes: miter.slopes.map(|v| v.map(|n| round_to(n, STEPS))),
                tip: round_to(miter.tip, STEPS),
                paces: miter.paces.map(|n| round_to(n, STEPS)),
            },
            shaped: self.shaped.as_ref().map(|shaped| Shaped {
                contour: shaped.contour.clone(),
                span: shaped.span.map(|n| round_to(n, STEPS)),
            }),
            slope_bound: 1.0,
        };
        digest.put(self.shaped.as_ref().map(|shaped| shaped.contour.stamp()));
        SLOPES.get(digest.key(), || shape.sample_slope())
    }

    /// Puts all that it is into a digest.
    pub(crate) fn digest(&self, digest: &mut Digest) {
        // Whoever adds something here has to put it in, too.
        let Self {
            start,
            side,
            axis,
            front,
            inv_length,
            lean,
            bend,
            swell,
            bow: Bow { slopes, twist },
            curve,
            wring,
            r0,
            r1,
            sections,
            shaped,
            miter,
            slope_bound,
        } = self;
        for p in [start, side, axis, front] {
            digest.point(*p);
        }
        digest.numbers([*inv_length, *lean, *swell, *r0, *r1, *slope_bound]);
        digest.numbers(*bend);
        for slope in slopes.iter().chain(curve) {
            digest.numbers(slope.to_array());
        }
        digest.numbers(*twist).numbers(*wring);
        for CrossSection {
            aspect,
            pinch,
            flatten,
        } in sections
        {
            digest.numbers([*aspect, *pinch, *flatten]);
        }
        let Miter { slopes, tip, paces } = miter;
        for slope in slopes {
            digest.numbers(slope.to_array());
        }
        digest.number(*tip).numbers(*paces);
        digest.put(shaped.is_some());
        if let Some(Shaped { contour, span }) = shaped {
            digest.numbers(*span).put(contour.stamp());
        }
    }

    fn sample_slope(&self) -> f32 {
        const RINGS: usize = 24;
        const SPOKES: usize = 96;
        const CAP_RINGS: usize = 12;

        let visit = |&(t, tilt): &(f32, f32)| {
            // Half way around is enough. Sections mirror themselves across their
            // front, unless the flesh has a shape of its own.
            let spokes = if self.shaped.is_some() {
                SPOKES
            } else {
                SPOKES / 2
            };
            let slopes = (0..=spokes).map(|spoke| {
                let angle = TAU * spoke as f32 / SPOKES as f32;
                let n = Vec3::new(
                    angle.sin() * tilt.cos(),
                    tilt.sin(),
                    angle.cos() * tilt.cos(),
                );
                self.slope_at(self.place(t, n * self.surface(t, n)))
            });
            slopes.fold(1.0, f32::max)
        };
        // On the body the closest sphere is seen at a fixed tilt set by the taper.
        let body_tilt = self.body_tilt();
        let body = (0..=RINGS).map(|ring| (ring as f32 / RINGS as f32, body_tilt));
        let caps = (0..=CAP_RINGS).map(|ring| {
            let tilt = PI * (ring as f32 / CAP_RINGS as f32 - 0.5);
            (if tilt < body_tilt { 0.0 } else { 1.0 }, tilt)
        });
        let rings: Vec<_> = body.chain(caps).collect();
        if self.shaped.is_none() {
            return rings.iter().map(visit).fold(1.0, f32::max);
        }
        // This is most of the time that a drag on a shaped limb takes.
        share_out(&rings, 2, visit).into_iter().fold(1.0, f32::max)
    }

    fn slope_at(&self, p: Vec3) -> f32 {
        let h = self.r0.max(self.r1) * 2e-3;
        let along = |e: Vec3| self.height(p + e * h) - self.height(p - e * h);
        Vec3::new(along(Vec3::X), along(Vec3::Y), along(Vec3::Z)).length() / (2.0 * h)
    }
}

/// Angle from the edge of the start or end cap to its pole.
fn cap_span(start: bool, body_tilt: f32) -> f32 {
    if start {
        FRAC_PI_2 + body_tilt
    } else {
        FRAC_PI_2 - body_tilt
    }
}

/// `n` with its angle along the bone replaced.
fn tilted(n: Vec3, tilt: f32) -> Vec3 {
    let around = Vec3::new(n.x, 0.0, n.z).normalize_or(Vec3::Z);
    around * tilt.cos() + Vec3::Y * tilt.sin()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bowed_capsule_is_no_steeper_than_it_says() {
        let v = Vec2::new;
        for (aspect, radii, slopes, twist) in [
            (1.0, [0.02, 0.05], [v(0.0, 0.1), v(0.0, -0.1)], [0.0, 0.0]),
            (
                2.2,
                [0.03, 0.03],
                [v(0.05, 0.1), v(-0.02, -0.12)],
                [0.4, -0.4],
            ),
            (3.0, [0.05, 0.02], [v(0.1, 0.0), v(0.1, 0.05)], [-0.2, 0.5]),
            (3.0, [0.04, 0.05], [Vec2::ZERO; 2], [0.0, 0.0]),
        ] {
            let section = CrossSection::new(aspect, 0.0, 0.0);
            let wider = CrossSection::new(1.8 * aspect, 0.0, 0.0);
            let bow = Bow { slopes, twist };
            let end = Vec3::new(0.05, 0.25, 0.0);
            let bone = TaperedCapsule::bowed(
                Vec3::ZERO,
                end,
                radii,
                [0.05, -0.08],
                Vec3::Z,
                [section, wider],
                bow,
            );
            let (told, found) = (bone.slope_bound(), bone.sample_slope());
            assert!(told >= found && told < 1.4 * found, "{told} {found}");
            // Every point has its own coordinates.
            for p in [Vec3::new(0.08, 0.1, 0.02), Vec3::new(-0.05, 0.27, 0.06)] {
                assert!(bone.point(bone.coords(p)).distance(p) < 1e-5);
            }
        }
    }
}
