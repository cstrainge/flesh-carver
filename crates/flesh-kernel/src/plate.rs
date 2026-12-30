use std::{
    f32::consts::{PI, TAU},
    ops::Range,
    sync::Arc,
};

use glam::{IVec3, Mat3, Quat, Vec2, Vec3, Vec4};

use crate::{
    Coords, Drift, Field, Part, Shades, Shift, Stuff, TaperedCapsule, Window,
    capsule::square_front,
    fat::Fat,
    field::descend,
    memo::{Digest, Key, Memo},
    shades::light,
};

/// The steepest that the grooves around a solid limb are cut.
const STEEPEST_RIDGE: f32 = 1.2;
/// How far out from it they can still be told, in radii.
const GROOVE_FADE: f32 = 0.3;
/// How steep the ring of flesh around one is at most, for its height over its breadth.
const COLLAR_SLOPE: f32 = 2.1;
/// The most corners that a drawn plate or rod keeps.
const PLATE_CORNERS: usize = 9;
const ROD_CORNERS: usize = 6;
/// How deep a plate lies where it was drawn, in thicknesses. Only its face shows.
const BED: f32 = 0.55;
/// The depth at which nothing holds the skin on any more, in thicknesses.
const BARE: f32 = 1.45;
/// How much further the skin blends out for every thickness that it inflates.
const SPREAD: f32 = 1.0;
/// How much further the skin blends out for every thickness that it is lifted. Below 2 it
/// comes off the body around the plate instead of running down to it.
const TENT: f32 = 2.0;
/// Anything deeper than this counts as under the skin, in thicknesses.
const BURIED: f32 = 0.7;
/// How far the torn edge of the skin strays, in thicknesses.
const TATTER: f32 = 0.6;
/// The most that [`tatter`] changes per unit travelled.
const TATTER_SLOPE: f32 = 1.12;
/// Points on the curve from one corner to the next.
pub(crate) const ROUNDING: usize = 4;
/// The steepest that a plate gets where it curves around a limb.
const STEEPEST: f32 = 1.4;
/// How steep the fullest dome is at its edge.
const BULGE: f32 = 1.2;
/// How steep a plate can stand up from the skin.
const HIGHEST_LIFT: f32 = 1.0;
/// How high the highest arch of a rod is, compared with its length.
const ARCH: f32 = 0.35;

/// The least that what is carved into a solid limb is measured by, for how thick the limb is.
const LEAST_UNIT: f32 = 0.15;
/// The first place along one that something is told to be at. Zero is for how it was told before.
const FIRST: f32 = 1e-4;
/// How often the nearest place on the curve of a solid limb is brought closer.
const LIMB_STEPS: usize = 5;
/// The longest of those steps, in pieces of the curve. Inside of a bend many places are about as
/// near, and longer ones jump back and forth past the nearest.
const LONGEST: f32 = 0.5;
/// How far the straight pieces between its points can be from the curve, for how thick it is.
const STRAIGHT: f32 = 0.1;

/// A hard piece in a creature's body: a plate of bone or a rod.
///
/// It is drawn on the skin, and can then be pushed under it or pulled out through
/// it. It moves with the bone it was drawn on and keeps its shape in any pose.
#[derive(Clone, Debug, PartialEq)]
pub struct Plate {
    /// Unique among the plates and joints of a creature, because scars on it refer
    /// to it.
    pub name: Arc<str>,
    /// The bone it moves with.
    pub home: Arc<str>,
    /// How far along that bone its seat is, from 0 to 1.
    pub along: f32,
    /// The corners as they were drawn on the skin at rest, from the seat, in the
    /// bone's frame: side, along, front.
    pub outline: Vec<Vec3>,
    /// Which corners are points. The curve goes smoothly through the others.
    pub sharp: Vec<usize>,
    /// Where each hole starts in the outline. What comes before the first is the rim.
    pub holes: Vec<usize>,
    /// How much it bulges out in the middle, more than the skin that it was drawn on,
    /// from -1 for a dish to 1. A rod arches.
    pub dome: f32,
    /// Which edge stands up from the skin, so that it can lie over the next plate like a
    /// shingle. It points at that edge in the frame of the seat, and is as long as the
    /// plate is steep. The edge across from it stays down. Rods have none.
    pub lift: Vec3,
    /// Whether the outline is a rod's path and not the edge of a plate.
    pub is_rod: bool,
    /// Half of how thick it is, in meters.
    pub thickness: f32,
    /// How far it stands out from where it was drawn, in thicknesses. Below zero it
    /// is under the skin.
    pub depth: f32,
    /// Whether the skin stretches over it however far it is pulled out, like a tent.
    /// Otherwise it tears, and the plate comes out bare.
    pub stretches: bool,
    /// How torn the skin is where the plate breaks through. 0 is a clean, tight
    /// edge and 1 is raw.
    pub raw: f32,
    /// How much the skin around it inflates while it is under there, in thicknesses.
    pub swell: f32,
    /// How much it lags behind and swings when it is moved, from 0 for fixed to 1.
    pub loose: f32,
    /// How it rides over the joint at the end of its bone that is nearest, like a kneecap:
    /// 0 stays with the bone before the joint, 1 goes with the one after it, and in between
    /// it takes that share of the turn. Without this, it only turns as far as it reaches
    /// over the joint.
    pub ride: Option<f32>,
    /// How much deeper it sinks when that joint is bent as far as a knee goes, in
    /// thicknesses. Below 0 it comes out.
    pub sink: f32,
    /// Its color as a screen shows it, and how much it shines, from 0 to 1.
    pub color: Vec3,
    pub shine: f32,
}

/// The end of a stroke meets its start when it comes this close, relative to its length.
const MEETS: f32 = 0.04;
/// How round a stroke must be to go around something, if its ends are near each other and
/// if they are not. A circle has 1 and a line 0.
const ROUND: [f32; 2] = [0.1, 0.4];

impl Plate {
    /// As deep as a plate goes, and as far out.
    pub const DEPTHS: [f32; 2] = [-3.5, 1.5];
    /// As far out as it goes under skin that stretches.
    pub const HIGHEST: f32 = 6.0;
    /// How far it can come out and sink in when the joint that it rides on bends.
    pub const SINKS: [f32; 2] = [-3.0, 3.0];
    /// The most that a plate inflates the skin, in thicknesses.
    pub const FULLEST: f32 = 4.0;

    /// As deep as this one goes, and as far out.
    pub fn depths(&self) -> [f32; 2] {
        let [deepest, highest] = Self::DEPTHS;
        let highest = if self.stretches {
            Self::HIGHEST
        } else {
            highest
        };
        [deepest, highest]
    }

    /// Whether there is skin over it.
    pub fn is_buried(&self) -> bool {
        self.stretches || self.depth < BURIED
    }

    /// The part of a stroke on the surface of `flesh` that is the edge of a plate. The
    /// end joins the start, wherever the stroke stopped, and what overshoots is left
    /// out. Returns `None` if the stroke goes along rather than around something.
    pub fn edge<'a>(flesh: &Field, stroke: &'a [Vec3]) -> Option<&'a [Vec3]> {
        let n = stroke.len();
        if n < 3 {
            return None;
        }
        let length = length_of(stroke);
        // Where the end comes closest to the start.
        let part = (n / 4).max(1);
        let ends = (0..part).flat_map(|i| (n - part..n).map(move |j| (i, j)));
        let gap = |(i, j): (usize, usize)| stroke[i].distance(stroke[j]);
        let (i, j) = ends.min_by(|a, b| gap(*a).total_cmp(&gap(*b)))?;
        let edge = if gap((i, j)) < MEETS * length {
            &stroke[i..=j]
        } else {
            stroke
        };

        let gap = edge[0].distance(edge[edge.len() - 1]);
        let around = length_of(edge) + gap;
        let middle = edge.iter().sum::<Vec3>() / edge.len() as f32;
        // Seen from above, so that a rib around a round limb is no loop.
        let next = edge.iter().cycle().skip(1);
        let area = edge.iter().zip(next);
        let area: Vec3 = area.map(|(a, b)| (*a - middle).cross(*b - middle)).sum();
        let area = 0.5 * area.dot(flesh.normal(flesh.settle(middle))).abs();
        let roundness = 4.0 * PI * area / (around * around).max(1e-12);
        let [closed, open] = ROUND;
        let least = if gap < 0.25 * around { closed } else { open };
        (roundness > least).then_some(edge)
    }

    /// A plate from a stroke on the surface of `flesh`, in any pose, or a rod if the
    /// stroke has no [`edge`](Self::edge). Returns `None` if it is too small to make
    /// anything of.
    pub fn drawn(name: impl Into<Arc<str>>, flesh: &Field, stroke: &[Vec3]) -> Option<Self> {
        match Self::edge(flesh, stroke) {
            Some(edge) => Self::along(name.into(), flesh, edge, false),
            None => Self::rod(name, flesh, stroke),
        }
    }

    /// A rod along a stroke, whatever its shape. Returns `None` if it is too small.
    pub fn rod(name: impl Into<Arc<str>>, flesh: &Field, stroke: &[Vec3]) -> Option<Self> {
        Self::along(name.into(), flesh, stroke, true)
    }

    fn along(name: Arc<str>, flesh: &Field, stroke: &[Vec3], is_rod: bool) -> Option<Self> {
        if stroke.is_empty() {
            return None;
        }
        let length = length_of(stroke);
        let middle = stroke.iter().sum::<Vec3>() / stroke.len() as f32;
        let weights = flesh.weights(flesh.settle(middle), 0.0);
        let (home, _) = weights.into_iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
        let bone = &home.posed;
        // Right at the start it would be hard to tell from the bone before.
        let along = match bone.coords(middle).t {
            along if bone.length() > 0.0 => along.max(0.01),
            along => along,
        };
        let limb = flesh.settle(middle).distance(bone.middle(along));
        if length < 0.15 * limb {
            return None;
        }
        // Small ones are as thick as they can be without turning into a pebble.
        let thickness = if is_rod {
            (0.13 * limb).min(0.12 * length)
        } else {
            (0.08 * limb).min(0.05 * length)
        };
        let corners = if is_rod { ROD_CORNERS } else { PLATE_CORNERS };
        let seat = Seat::on(bone, along);
        let rest = Seat::on(&home.rest, along);
        let outline = simplified(stroke, corners, !is_rod)
            .into_iter()
            // Drawn on flesh that bulges, it still belongs on the skin at rest.
            .map(|p| rest.inside(flesh.settle_at_rest(rest.outside(seat.inside(p)))))
            .collect();
        Some(Self {
            name,
            home: home.name.clone(),
            along,
            outline,
            sharp: Vec::new(),
            holes: Vec::new(),
            dome: 0.0,
            lift: Vec3::ZERO,
            is_rod,
            thickness,
            depth: Self::DEPTHS[1],
            stretches: false,
            raw: 1.0,
            // Ribs fill out the skin that they are under.
            swell: if is_rod { 1.0 } else { 0.0 },
            loose: 0.0,
            ride: None,
            sink: 0.0,
            color: Stuff::Plate.shown(),
            shine: 0.0,
        })
    }

    /// The same plate with its seat elsewhere on its bone, which is `length` long.
    pub fn reseated(mut self, along: f32, length: f32) -> Self {
        for corner in &mut self.outline {
            corner.y += (self.along - along) * length;
        }
        self.along = along;
        self
    }

    /// Puts all that it is into a digest.
    pub(crate) fn digest(&self, digest: &mut Digest) {
        // Whoever adds something here has to put it in, too.
        let Self {
            name,
            home,
            along,
            outline,
            sharp,
            holes,
            dome,
            lift,
            is_rod,
            thickness,
            depth,
            stretches,
            raw,
            swell,
            loose,
            ride,
            sink,
            color,
            shine,
        } = self;
        digest.put((name, home, sharp, holes, is_rod, stretches));
        digest.numbers([*along, *dome, *thickness, *depth, *raw, *swell, *loose]);
        digest.put(ride.is_some());
        digest.numbers([ride.unwrap_or_default(), *sink, *shine]);
        digest.point(*color).point(*lift).put(outline.len());
        for corner in outline {
            digest.point(*corner);
        }
    }

    /// Where its middle is on the resting skin, with the way its own frame is turned.
    /// All in the frame of its seat.
    pub(crate) fn bed(&self, flesh: &Field, rest: Seat) -> Bed {
        // The middle, by the length of the edges, however unevenly the corners lie.
        let edges = self.edges();
        let weights = edges.iter().map(|[a, b]| (*a + *b, a.distance(*b)));
        let (sum, total) = weights.fold((Vec3::ZERO, 0.0), |(sum, total), (ends, long)| {
            (sum + ends * 0.5 * long, total + long)
        });
        let middle = flesh.surface_at_rest(rest.outside(sum / total.max(1e-9)), self.is_buried());
        let out = rest.turn.inverse() * flesh.normal_at_rest(middle);
        let along = square_front(Vec3::Y, out);
        Bed {
            middle: rest.inside(middle),
            frame: Quat::from_mat3(&Mat3::from_cols(along.cross(out), along, out)).normalize(),
        }
    }

    /// Puts it in the body. `near` are the parts whose flesh carries it. It is shifted
    /// for good, and then some more while it swings. `bedded` stands for itself, the resting
    /// flesh and which of that is `near`.
    #[expect(clippy::too_many_arguments)]
    pub(crate) fn placed(
        &self,
        bedded: Key,
        flesh: &Field,
        near: &[&Part],
        [rest, posed]: [Seat; 2],
        bed: Bed,
        cover: Cover,
        [shift, swing]: [Shift; 2],
    ) -> PosedPlate {
        // The resting flesh and its bed on it are in there already.
        let mut digest = Digest::new();
        digest.put(bedded).put(near.len());
        for part in near {
            part.posed.digest(&mut digest);
        }
        digest.point(posed.at).turn(posed.turn);
        digest.numbers([cover.fat.0, cover.limb, cover.sunk]);
        for Shift {
            slide,
            turn,
            rise,
            swell,
        } in [shift, swing]
        {
            digest.point(slide).point(turn).numbers([rise, swell]);
        }
        PLACED.get(digest.key(), || {
            self.placed_anew(flesh, near, [rest, posed], bed, cover, [shift, swing])
        })
    }

    fn placed_anew(
        &self,
        flesh: &Field,
        near: &[&Part],
        [rest, posed]: [Seat; 2],
        bed: Bed,
        cover: Cover,
        [shift, swing]: [Shift; 2],
    ) -> PosedPlate {
        let calm = shift;
        let shift = calm.plus(swing, 1.0);
        let r = self.thickness;
        let [deepest, _] = Self::DEPTHS;
        let deep = |depth| {
            let fat = &cover.fat;
            fat.plate_depth(depth, cover.limb / r, BARE).max(deepest)
        };
        let lifted_at = |depth: f32| (depth / BARE).clamp(0.0, 1.0);
        // What sinks in a bend still goes by the skin there, as it did before it sank.
        let lifted = lifted_at(deep(self.depth + shift.rise));
        let depth = deep(self.depth + shift.rise - cover.sunk);
        let shown = if self.stretches {
            0.0
        } else {
            lifted_at(depth)
        };
        let tent = if self.stretches { depth.max(0.0) } else { 0.0 };
        // Where flesh swells or thins in this pose, what lies on it comes along.
        let height = |p: Vec3, place: fn(&Part) -> &TaperedCapsule| {
            let heights = near.iter().map(|part| place(part).distance(p).value);
            heights.fold(f32::INFINITY, f32::min)
        };
        let swell = |p: Vec3| match near {
            [] => 0.0,
            _ => {
                height(rest.outside(p), |part| &part.rest)
                    - height(posed.outside(p), |part| &part.posed)
            }
        };
        let rise = |swell: f32| swell * lifted + r * (depth - BED);
        let normal = |p: Vec3| rest.turn.inverse() * flesh.normal_at_rest(rest.outside(p));
        let settle =
            |p: Vec3| rest.inside(flesh.surface_at_rest(rest.outside(p), self.is_buried()));

        let rim = self.rim();
        let count = rim.len() as f32;
        // Its shape goes by where it was drawn. It does not bend when it slides.
        let Bed { middle, frame } = bed;
        let out = frame * Vec3::Z;
        let Bed {
            middle: moved,
            frame: turned,
        } = bed.shifted(shift, near, rest, &settle, &normal);
        let home = match self.loose {
            0.0 => bed,
            _ => bed.shifted(calm, near, rest, &settle, &normal),
        };
        let home = Bed {
            middle: posed.outside(home.middle + home.frame * Vec3::Z * (calm.rise * r)),
            frame: posed.turn * home.frame,
        };
        let carry = |p: Vec3| moved + turned * (frame.inverse() * (p - middle));

        let (mut origin, mut path, mut dome);
        if self.is_rod {
            // It bends with the skin that it is pushed through, like a rib.
            origin = moved;
            let laid = self.outline.iter().map(|corner| {
                let p = settle(carry(settle(*corner)));
                turned.inverse() * (p + normal(p) * rise(swell(p)) - origin)
            });
            path = laid.collect::<Vec<_>>();
            arch(&mut path, self.dome * ARCH);
            dome = [0.0; 3];
        } else {
            // The limb may have been made thicker or thinner since.
            let mut lift = 0.0;
            for _ in 0..3 {
                let away = |p: &Vec3| flesh.body_at_rest(rest.outside(*p + out * lift));
                lift -= rim.iter().map(away).sum::<f32>() / count;
            }
            path = self.outline.iter().map(|p| *p + out * lift).collect();
            let edge = &path[..rim.len()];
            let swell = edge.iter().map(|p| swell(carry(*p))).sum::<f32>() / count;
            origin = moved + turned * Vec3::Z * rise(swell);
            for p in &mut path {
                *p = frame.inverse() * (*p - middle);
            }
            // A hole does not change how the rest lies.
            dome = curvature(&path[..rim.len()]);
            path.iter_mut().for_each(|p| p.z = 0.0);
            let flat = dome;
            let edge = &path[..rim.len()];
            dome = bulging(dome, self.dome, edge);
            // Its edge stays where it was, and the middle comes out.
            let fall = |dome| edge.iter().map(|p| domed(dome, *p)).sum::<f32>() / count;
            origin += turned * Vec3::Z * (fall(flat) - fall(dome));
        }
        let loops = self.loops().into_iter().map(|part| {
            let sharp = self.sharp.iter().filter(|i| part.contains(i));
            let sharp: Vec<_> = sharp.map(|i| i - part.start).collect();
            rounded(&path[part], &sharp, !self.is_rod)
        });
        let path = loops.collect::<Vec<_>>().concat();
        let lift = (frame.inverse() * self.lift).with_z(0.0);
        let mut stand = Quat::IDENTITY;
        if !self.is_rod && lift.length() > 1e-4 {
            let way = lift.normalize();
            let angle = lift.length().min(HIGHEST_LIFT).atan();
            stand = Quat::from_axis_angle(way.cross(Vec3::Z), angle);
            let lowest = path
                .iter()
                .map(|p| p.dot(way))
                .fold(f32::INFINITY, f32::min);
            let hinge = way * lowest;
            origin += turned * (hinge - stand * hinge);
        }

        let on_it = |p: &Vec3| *p + Vec3::Z * domed(dome, *p);
        let points = || path.iter().map(on_it).chain([Vec3::ZERO]);
        let low = points().fold(Vec3::INFINITY, Vec3::min);
        let high = points().fold(Vec3::NEG_INFINITY, Vec3::max);
        let bounds = (low + high) * 0.5;
        let radius = points().map(|p| p.distance(bounds)).fold(0.0, f32::max) * 1.02 + r;
        let steepest = path.iter().map(|p| tilt(dome, *p)).fold(0.0, f32::max);

        // Once it is out, there is no skin over it to inflate.
        let swollen = (self.swell + shift.swell).clamp(0.0, Self::FULLEST) * (1.0 - shown);

        // It appears as the skin starts to give, and calms down once all is out.
        let give = ((shown - 0.25) / 0.35).clamp(0.0, 1.0);
        let torn = self.raw * give * give * (3.0 - 2.0 * give) * (1.0 - 0.35 * shown);
        let turn = posed.turn * turned * stand;
        let origin = posed.outside(origin);
        PosedPlate {
            name: self.name.clone(),
            origin,
            turn,
            path,
            holes: self.holes.iter().map(|start| start * ROUNDING).collect(),
            is_rod: self.is_rod,
            dome,
            steepness: steepest.hypot(1.0) * 1.05,
            center: origin + turn * bounds,
            radius,
            thickness: r,
            peel: r * (1.27 * shown - 0.36 - swollen),
            softness: r * (2.9 - 1.8 * shown + SPREAD * swollen + TENT * tent),
            height: r * tent,
            torn,
            home,
            ridden: Vec3::ZERO,
            is_limb: false,
            color: self.color,
            tip_color: Stuff::ClawTip.shown(),
            fade: 0.0,
            mottle: 0.0,
            shine: self.shine,
            radii: Vec::new(),
            narrow: 1.0,
            hollow: 1.0,
            bulge: 0.0,
            collar: 0.0,
            ridge: 0.0,
            rings: 0.0,
            windows: Vec::new(),
        }
    }

    /// The corners of the outer edge, or all of a rod.
    pub fn rim(&self) -> &[Vec3] {
        &self.outline[..self.holes.first().copied().unwrap_or(self.outline.len())]
    }

    /// Which corners belong to the rim, and which to each hole.
    pub fn loops(&self) -> Vec<Range<usize>> {
        loops(&self.holes, self.outline.len())
    }

    /// Whether each hole and the rim have enough corners to go around something.
    pub fn has_sound_holes(&self) -> bool {
        let starts = [0].iter().chain(&self.holes);
        let count = self.outline.len();
        let ends = self.holes.iter().chain([&count]);
        self.holes.is_empty()
            || !self.is_rod && starts.zip(ends).all(|(start, end)| start + 3 <= *end)
    }

    fn edges(&self) -> Vec<[Vec3; 2]> {
        let rim = self.rim();
        let mut edges: Vec<_> = rim.windows(2).map(|e| [e[0], e[1]]).collect();
        if let (false, Some(first), Some(last)) = (self.is_rod, rim.first(), rim.last()) {
            edges.push([*last, *first]);
        }
        edges
    }

    pub(crate) fn problem(&self) -> Option<&'static str> {
        let fewest = if self.is_rod { 2 } else { 3 };
        let numbers = [
            self.along, self.depth, self.dome, self.raw, self.swell, self.loose,
        ];
        if !self.lift.is_finite() {
            Some("lift must be finite")
        } else if self.outline.len() < fewest || !self.outline.iter().all(|p| p.is_finite()) {
            Some("needs an outline")
        } else if !self.has_sound_holes() {
            Some("needs three corners for every hole")
        } else if !(self.thickness.is_finite() && self.thickness > 0.0) {
            Some("thickness must be positive")
        } else if !numbers.iter().all(|n| n.is_finite()) {
            Some("depth, dome, raw, swell, loose and place must be finite")
        } else {
            None
        }
    }
}

/// The corners of each loop, by where the holes start.
fn loops(holes: &[usize], count: usize) -> Vec<Range<usize>> {
    let starts = [0].into_iter().chain(holes.iter().copied());
    let ends = holes.iter().copied().chain([count]);
    starts.zip(ends).map(|(start, end)| start..end).collect()
}

fn length_of(stroke: &[Vec3]) -> f32 {
    stroke.windows(2).map(|s| s[0].distance(s[1])).sum()
}

/// Drops corners that matter least until few enough are left.
fn simplified(stroke: &[Vec3], most: usize, closed: bool) -> Vec<Vec3> {
    let mut corners = stroke.to_vec();
    while corners.len() > most {
        let n = corners.len();
        let ends = if closed { 0 } else { 1 };
        let matters = |i: usize| {
            let (before, p, after) = (corners[(i + n - 1) % n], corners[i], corners[(i + 1) % n]);
            (before - p).cross(after - p).length_squared()
        };
        let least = (ends..n - ends).min_by(|a, b| matters(*a).total_cmp(&matters(*b)));
        corners.remove(least.expect("more corners than ends"));
    }
    corners
}

/// A smooth curve through corners, closed or not. It has a kink at the `sharp` ones.
pub(crate) fn rounded(corners: &[Vec3], sharp: &[usize], closed: bool) -> Vec<Vec3> {
    let n = corners.len();
    let at = |i: isize| match closed {
        true => corners[i.rem_euclid(n as isize) as usize],
        false => corners[i.clamp(0, n as isize - 1) as usize],
    };
    let spans = if closed { n } else { n - 1 };
    let mut curve = Vec::with_capacity(spans * ROUNDING + 1);
    for span in 0..spans as isize {
        let [a, b, c, d] = [-1, 0, 1, 2].map(|i| at(span + i));
        let is_sharp = |i: isize| sharp.contains(&(i.rem_euclid(n as isize) as usize));
        let leaving = if is_sharp(span) { c - b } else { (c - a) * 0.4 };
        let arriving = if is_sharp(span + 1) {
            c - b
        } else {
            (d - b) * 0.4
        };
        for step in 0..ROUNDING {
            let t = step as f32 / ROUNDING as f32;
            curve.push(
                b.lerp(c, t * t * (3.0 - 2.0 * t)) + leaving * (t * (1.0 - t) * (1.0 - t))
                    - arriving * (t * t * (1.0 - t)),
            );
        }
    }
    if !closed {
        curve.extend(corners.last());
    }
    curve
}

/// How a plate through its middle curves, to come as close to its corners as it can.
/// See [`domed`].
fn curvature(corners: &[Vec3]) -> [f32; 3] {
    let far = corners
        .iter()
        .map(|p| p.truncate().length())
        .fold(0.0, f32::max);
    let far = far.max(1e-6);
    // Least squares. The bit on the diagonal keeps a thin sliver from curling.
    let mut squares = Mat3::from_diagonal(Vec3::splat(1e-3 * corners.len() as f32));
    let mut heights = Vec3::ZERO;
    for p in corners {
        let q = *p / far;
        let terms = Vec3::new(0.5 * q.x * q.x, q.x * q.y, 0.5 * q.y * q.y);
        squares += Mat3::from_cols(terms * terms.x, terms * terms.y, terms * terms.z);
        heights += terms * q.z;
    }
    let dome = (squares.inverse() * heights / far).to_array();
    let steepest = corners.iter().map(|p| tilt(dome, *p)).fold(0.0, f32::max);
    dome.map(|bend| bend * (STEEPEST / steepest.max(STEEPEST)))
}

/// The same curves with more of a bulge, from -1 to 1.
fn bulging(dome: [f32; 3], more: f32, path: &[Vec3]) -> [f32; 3] {
    if more == 0.0 {
        return dome;
    }
    let far = path.iter().map(|p| p.length()).fold(1e-6, f32::max);
    let bend = more * BULGE / far;
    let dome = [dome[0] - bend, dome[1], dome[2] - bend];
    let steepest = path.iter().map(|p| tilt(dome, *p)).fold(0.0, f32::max);
    dome.map(|bend| bend * (STEEPEST / steepest.max(STEEPEST)))
}

/// Lifts the middle of a path by a part of its length.
fn arch(path: &mut [Vec3], by: f32) {
    let length = length_of(path);
    let mut gone = 0.0;
    let mut last = path.first().copied().unwrap_or_default();
    for p in path {
        gone += p.distance(last);
        last = *p;
        let t = gone / length.max(1e-9);
        p.z += by * length * 4.0 * t * (1.0 - t);
    }
}

/// How high a curved plate is over the plane through its middle.
fn domed([a, b, c]: [f32; 3], p: Vec3) -> f32 {
    0.5 * (a * p.x * p.x + c * p.y * p.y) + b * p.x * p.y
}

/// How steep it is there.
fn tilt([a, b, c]: [f32; 3], p: Vec3) -> f32 {
    (a * p.x + b * p.y).hypot(b * p.x + c * p.y)
}

/// See [`Plate::placed`].
static PLACED: Memo<PosedPlate, 2048> = Memo::new();

/// What is between a plate and the skin besides what the artist put there.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Cover {
    /// How much deeper it is than at rest, in thicknesses. See [`Plate::sink`].
    pub sunk: f32,
    pub fat: Fat,
    /// How thick the limb is, without the fat.
    pub limb: f32,
}

/// Where a plate lies on the resting skin, in the frame of its [`Seat`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct Bed {
    pub middle: Vec3,
    /// From the plate's frame, where z is out of the body.
    pub frame: Quat,
}

impl Bed {
    /// Moves over the skin, and then turns on the spot.
    fn shifted(
        mut self,
        shift: Shift,
        near: &[&Part],
        rest: Seat,
        settle: &dyn Fn(Vec3) -> Vec3,
        normal: &dyn Fn(Vec3) -> Vec3,
    ) -> Self {
        const STEPS: usize = 4;
        if shift.slide != Vec3::ZERO {
            // It may go around the limb, but not off the end of its bone.
            let ends = near.iter().find(|part| !part.is_muscle).map(|part| {
                let bone = &part.rest;
                let [low, high] = [bone.start(), bone.end()].map(|p| rest.inside(p).y);
                let [a, b] = bone.radii();
                [low - a, high + b]
            });
            for _ in 0..STEPS {
                let step = self.frame * shift.slide.with_z(0.0) / STEPS as f32;
                let mut there = self.middle + step;
                if let Some([low, high]) = ends {
                    there.y = there
                        .y
                        .clamp(low.min(self.middle.y), high.max(self.middle.y));
                }
                self.middle = settle(there);
                let out = normal(self.middle);
                self.frame = Quat::from_rotation_arc(self.frame * Vec3::Z, out) * self.frame;
            }
        }
        self.frame = (self.frame * Quat::from_scaled_axis(shift.turn)).normalize();
        self
    }
}

/// A place on a bone that things are measured from.
#[derive(Clone, Copy, Debug)]
pub struct Seat {
    pub at: Vec3,
    /// From the bone's frame to the world.
    pub turn: Quat,
}

impl Seat {
    pub(crate) fn on(bone: &TaperedCapsule, along: f32) -> Self {
        let [side, axis, front] = bone.seat_frame(along);
        Self {
            at: bone.middle(along),
            turn: Quat::from_mat3(&Mat3::from_cols(side, axis, front)).normalize(),
        }
    }

    /// The same after turning about a point.
    pub(crate) fn turned(self, turn: Quat, about: Vec3) -> Self {
        Self {
            at: about + turn * (self.at - about),
            turn: (turn * self.turn).normalize(),
        }
    }

    /// Where a point of the world is from here: side, along, front.
    pub fn inside(self, p: Vec3) -> Vec3 {
        self.turn.inverse() * (p - self.at)
    }

    /// The point of the world that is there from here.
    pub fn outside(self, p: Vec3) -> Vec3 {
        self.at + self.turn * p
    }
}

/// A [`Plate`] where it is now, with the skin around it.
///
/// A plate is a sheet that curves around the limb, cut to an outline. A rod is a tube.
#[derive(Clone, Debug)]
pub struct PosedPlate {
    pub name: Arc<str>,
    /// A point that stays put in the plate, near its middle.
    pub origin: Vec3,
    /// From the plate's frame to the world. There, z is the way it goes when it is
    /// pulled out.
    pub turn: Quat,
    /// The outline in the plate's own frame, seen from outside, or a rod's path.
    pub path: Vec<Vec3>,
    /// Where each hole starts in the path.
    pub holes: Vec<usize>,
    pub is_rod: bool,
    /// How the sheet curves: its height is half of `x * x`, `x * y` and half of
    /// `y * y`, times these.
    pub dome: [f32; 3],
    /// The most that the distance to it changes per unit travelled.
    steepness: f32,
    /// A sphere around all of it.
    pub center: Vec3,
    pub radius: f32,
    pub thickness: f32,
    /// How far the skin stays away from it. Below zero it closes over it.
    pub peel: f32,
    /// How broadly the skin drapes over its edge.
    pub softness: f32,
    /// How far it lifts the skin off the body.
    height: f32,
    /// How ragged and raw the skin's edge is, from 0 to 1.
    pub torn: f32,
    /// Where it would be if it did not swing. Only for a loose one.
    pub(crate) home: Bed,
    /// How far the flesh under it has carried it along.
    ridden: Vec3,
    /// Whether it is a solid piece of a limb, by the name of its first joint, and not a
    /// plate that was drawn.
    pub is_limb: bool,
    /// See [`Form`].
    pub color: Vec3,
    pub shine: f32,
    pub tip_color: Vec3,
    pub fade: f32,
    pub mottle: f32,
    /// How thick a rod is at each point of its path. Empty if it is as thick everywhere.
    pub radii: Vec<f32>,
    /// How much narrower a rod is than deep.
    pub narrow: f32,
    /// How much shallower a rod is on the back than on the front.
    pub hollow: f32,
    /// How high the flesh swells up around it, and how far out from it.
    pub bulge: f32,
    pub collar: f32,
    /// How deep the rings around a solid limb are cut, for its radius there, and how many
    /// there are from one point of its path to the next.
    pub ridge: f32,
    pub rings: f32,
    /// The openings in it that limbs come out of, in its own frame.
    pub windows: Vec<Window>,
}

impl PosedPlate {
    /// Goes along with the flesh under its middle, or back to where the bones have it. What
    /// grows out of a bone stays there.
    pub(crate) fn ride(&mut self, drift: Option<&Drift>) {
        if self.is_limb {
            return;
        }
        let home = self.origin - self.ridden;
        let ridden = drift.map_or(Vec3::ZERO, |drift| drift.carried(home) - home);
        let step = ridden - self.ridden;
        self.origin = home + ridden;
        self.center += step;
        self.ridden = ridden;
    }

    /// A rod that is as thick at every point of its path as `radii` say.
    pub(crate) fn tapered(
        name: Arc<str>,
        origin: Vec3,
        turn: Quat,
        path: Vec<Vec3>,
        radii: Vec<f32>,
    ) -> Self {
        let low = path.iter().copied().fold(Vec3::INFINITY, Vec3::min);
        let high = path.iter().copied().fold(Vec3::NEG_INFINITY, Vec3::max);
        let bounds = (low + high) * 0.5;
        let thickness = radii.iter().copied().fold(1e-6, f32::max);
        let away = path.iter().zip(&radii);
        let away = away.map(|(p, r)| p.distance(bounds) + r);
        let radius = away.fold(0.0, f32::max) * 1.02;
        let steps = path.windows(2).zip(radii.windows(2));
        let taper = steps.map(|(p, r)| (r[1] - r[0]).abs() / p[0].distance(p[1]).max(1e-6));
        let taper = taper.fold(0.0, f32::max).min(2.0);
        Self {
            name,
            origin,
            turn,
            path,
            holes: Vec::new(),
            is_rod: true,
            dome: [0.0; 3],
            steepness: taper.hypot(1.0) * 1.05,
            center: origin + turn * bounds,
            radius,
            thickness,
            peel: thickness,
            softness: thickness,
            height: 0.0,
            torn: 0.0,
            home: Bed {
                middle: origin,
                frame: turn,
            },
            ridden: Vec3::ZERO,
            is_limb: true,
            color: Stuff::Plate.shown(),
            tip_color: Stuff::ClawTip.shown(),
            fade: 0.0,
            mottle: 0.0,
            shine: 0.0,
            radii,
            narrow: 1.0,
            hollow: 1.0,
            bulge: 0.0,
            collar: 0.0,
            ridge: 0.0,
            rings: 0.0,
            windows: Vec::new(),
        }
    }

    /// Lets the flesh swell up around it.
    pub(crate) fn collared(mut self, bulge: f32, collar: f32) -> Self {
        (self.bulge, self.collar) = (bulge, if bulge > 0.0 { collar } else { 0.0 });
        self
    }

    /// Cuts rings around it. Many are cut less deep, or the grooves would be too steep.
    pub(crate) fn ringed(mut self, ridge: f32, rings: f32) -> Self {
        let pieces = self.path.len() as f32 - 1.0;
        let long: f32 = self.path.windows(2).map(|p| p[0].distance(p[1])).sum();
        let steep = TAU * rings * self.thickness / long.max(1e-6);
        self.ridge = ridge.min(STEEPEST_RIDGE / steep);
        self.rings = rings / pieces;
        self.steepness += self.ridge * (steep + 1.0 / GROOVE_FADE);
        self
    }

    /// How deep a groove is cut into a solid limb, for its radius, at a point of its path
    /// and `t` of the way to the next.
    fn groove(&self, piece: usize, t: f32) -> f32 {
        let wave = (PI * self.rings * (piece as f32 + t)).sin().abs();
        self.ridge * (1.0 - wave) * (1.0 - wave)
    }

    pub(crate) fn squashed(mut self, narrow: f32, hollow: f32) -> Self {
        (self.narrow, self.hollow) = (narrow, hollow);
        let widest = (1.0 / narrow).max(1.0);
        self.radius += (widest - 1.0) * self.thickness;
        // Away from an ellipse the estimate is a little steeper than the distance.
        let most = narrow.max(1.0 / narrow).max(hollow);
        self.steepness *= 1.0 + 0.35 * (1.0 - 1.0 / most);
        self
    }

    pub(crate) fn skinned(mut self, peel: f32, softness: f32) -> Self {
        (self.peel, self.softness) = (peel, softness);
        self
    }

    pub(crate) fn painted(mut self, color: Vec3, shine: f32) -> Self {
        (self.color, self.shine) = (color, shine);
        self
    }

    pub(crate) fn shaded(mut self, tip_color: Vec3, fade: f32, mottle: f32) -> Self {
        (self.tip_color, self.fade, self.mottle) = (tip_color, fade, mottle);
        self
    }

    /// The light that its color stands for, rather than the numbers that a screen shows.
    /// It is that of the clay where nobody painted it.
    pub fn light(&self, clay: &Shades) -> Vec3 {
        let stuff = if self.is_limb {
            Stuff::Claw
        } else {
            Stuff::Plate
        };
        clay.worn(stuff, light(self.color))
    }

    /// The same for the color at its tip.
    pub fn tip_light(&self, clay: &Shades) -> Vec3 {
        clay.worn(Stuff::ClawTip, light(self.tip_color))
    }

    /// The light of a place on it, which can run into another color toward the tip and have
    /// blotches. Keep it the same as `plate_light` in `field.wgsl`.
    pub fn light_at(&self, p: Vec3, clay: &Shades) -> Vec3 {
        let q = self.turn.inverse() * (p - self.origin);
        let [first, .., last] = self.path[..] else {
            return self.light(clay);
        };
        let way = last - first;
        let along = ((q - first).dot(way) / way.length_squared().max(1e-12)).clamp(0.0, 1.0);
        let along = along * along * (3.0 - 2.0 * along);
        let plain = self
            .light(clay)
            .lerp(self.tip_light(clay), self.fade * along);
        // Blotches of two sizes, as wide as the limb is thick and a third of it.
        let q = q / self.thickness.max(1e-6);
        let spots = 0.65 * blotch(1.7 * q) + 0.35 * blotch(5.3 * q);
        plain * (1.0 + self.mottle * 1.6 * (spots - 0.5))
    }

    /// How thick a rod is at each point of its path.
    pub fn radius_at(&self, point: usize) -> f32 {
        self.radii.get(point).copied().unwrap_or(self.thickness)
    }

    /// A point on the curve through the points of a solid limb, in its own frame, with how
    /// thick it is there, which way it goes and how it bends: `t` of the way along the piece
    /// after a point of the path.
    fn curve(&self, piece: usize, t: f32) -> (Vec4, Vec4, Vec4) {
        let last = self.path.len() - 1;
        let at = |i: usize| self.path[i].extend(self.radius_at(i));
        // Counted by how long the pieces are, or a short one next to a long one swings out.
        let far = |i: usize| self.path[i].distance(self.path[i + 1]).max(1e-9);
        let long = far(piece);
        let slope = |i: usize| {
            let (before, after) = (i.saturating_sub(1), (i + 1).min(last));
            (at(after) - at(before)) * (long / (before..after).map(far).sum::<f32>())
        };
        let [a, b, from, to] = [at(piece), at(piece + 1), slope(piece), slope(piece + 1)];
        let s = 1.0 - t;
        let spot =
            a * (s * s * (1.0 + 2.0 * t)) + b * (t * t * (3.0 - 2.0 * t)) + from * (t * s * s)
                - to * (t * t * s);
        let way =
            (b - a) * (6.0 * t * s) + from * (s * (1.0 - 3.0 * t)) + to * (t * (3.0 * t - 2.0));
        let bend = (b - a) * (6.0 - 12.0 * t) + from * (6.0 * t - 4.0) + to * (6.0 * t - 2.0);
        (spot, way, bend)
    }

    /// The point of the surface of a solid limb that is `along` it, from 0 to 1, on the
    /// side that `out` points to from its middle, which has x to the side and y to the
    /// front. `beyond` goes on around an end, in radii.
    pub fn limb_spot(&self, along: f32, out: Vec2, beyond: f32) -> Vec3 {
        let last = self.path.len() - 1;
        let at = along.clamp(0.0, 1.0) * last as f32;
        let piece = (at as usize).min(last - 1);
        let (spot, way, _) = self.curve(piece, at - piece as f32);
        let way = way.truncate().normalize_or(Vec3::Y);
        let side = way.cross(Vec3::Z).normalize_or(Vec3::X);
        let front = side.cross(way);
        let deep = if out.y < 0.0 { self.hollow } else { 1.0 };
        let off = side * (out.x / self.narrow) + front * (out.y / deep) + way * beyond;
        self.outside(spot.truncate() + off * spot.w)
    }

    /// How a solid limb lies at a place of its curve: the middle, which ways are to the side,
    /// along it and to the front, and how much is one there.
    fn section(&self, along: f32) -> (Vec3, Mat3, Vec3) {
        let last = self.path.len() - 1;
        let at = along.clamp(0.0, 1.0) * last as f32;
        let piece = (at as usize).min(last - 1);
        let (spot, way, _) = self.curve(piece, at - piece as f32);
        let way = way.truncate().normalize_or(Vec3::Y);
        let side = way.cross(Vec3::Z).normalize_or(Vec3::X);
        let frame = Mat3::from_cols(side, way, side.cross(way));
        // A tip has no thickness to measure anything by.
        let thick = spot.w.max(LEAST_UNIT * self.thickness);
        let unit = Vec3::new(thick / self.narrow, thick, thick);
        (spot.truncate(), frame, unit)
    }

    /// How thick a solid limb is at a place of its curve, or not much thinner than elsewhere.
    pub(crate) fn thickness_at(&self, along: f32) -> f32 {
        self.section(along).2.y
    }

    /// What keeps hold of a point near it, given in its own frame. On a solid limb that is told
    /// by how far along it is and how thick the limb is there, so that what is carved into it
    /// goes along when it is made longer, thicker or more bent.
    pub fn hold(&self, q: Vec3) -> Coords {
        let from_middle = |t: f32, from: Vec3| Coords {
            t,
            direction: from.normalize_or(Vec3::Z),
            height: from.length(),
        };
        if !self.is_limb {
            return from_middle(0.0, q);
        }
        let last = self.path.len() - 1;
        let far = |along: f32| {
            let piece = ((along * last as f32) as usize).min(last - 1);
            let (spot, ..) = self.curve(piece, along * last as f32 - piece as f32);
            spot.truncate().distance_squared(q)
        };
        let count = 8 * last;
        let nearest = (0..=count).map(|i| i as f32 / count as f32);
        let mut along = nearest
            .min_by(|a, b| far(*a).total_cmp(&far(*b)))
            .unwrap_or_default();
        let mut step = 0.5 / count as f32;
        for _ in 0..12 {
            let tries = [along - step, along, along + step].map(|t| t.clamp(0.0, 1.0));
            along = tries
                .into_iter()
                .min_by(|a, b| far(*a).total_cmp(&far(*b)))
                .unwrap_or(along);
            step *= 0.6;
        }
        // As exact as it is written down.
        let along = ((along * 1e4).round() * 1e-4).max(FIRST);
        let (middle, frame, unit) = self.section(along);
        from_middle(along, frame.transpose() * (q - middle) / unit)
    }

    /// Where that is, in its own frame.
    pub fn held(&self, coords: Coords) -> Vec3 {
        let from = coords.direction * coords.height;
        // Holds from before solid limbs had their own way are told from the middle of the frame.
        if !self.is_limb || coords.t <= 0.0 {
            return from;
        }
        let (middle, frame, unit) = self.section(coords.t);
        middle + frame * (from * unit)
    }

    /// Distance to a solid limb, whose path is a curve through its points. The straight
    /// `piece` from one point to the next is closest, `t` of the way along.
    fn off_limb(&self, q: Vec3, mut piece: usize, mut t: f32) -> f32 {
        let mut last = f32::INFINITY;
        // Each step goes to where the limb is closest, counting how fast it gets thinner. If
        // that is not where every step ends up, the light shows a ring at each point. Only
        // the last one counts, because where the first ones are jumps from place to place.
        for _ in 0..LIMB_STEPS {
            let from = t.clamp(0.0, 1.0);
            let (spot, way, bend) = self.curve(piece, from);
            let away = q - spot.truncate();
            let plain = self.off_rod(away, spot.w);
            // It fades out, or the skin around the root would show the grooves too.
            let near = 1.0 - (plain / (GROOVE_FADE * spot.w)).clamp(0.0, 1.0);
            last = plain + spot.w * self.groove(piece, from) * near;
            let deep = if away.z < 0.0 { self.hollow } else { 1.0 };
            let squash = Vec3::new(self.narrow, 1.0, deep);
            let (round, pace) = (away * squash, way.truncate() * squash);
            // Outside of a tight bend a longer step would end up far past the place.
            let slow = (-round.dot(bend.truncate() * squash)).max(0.0);
            let pull = round.dot(pace) + round.length() * way.w;
            let step = pull / (pace.length_squared() + slow).max(1e-12);
            t = from + step.clamp(-LONGEST, LONGEST);
            if t > 1.0 && piece + 2 < self.path.len() {
                piece += 1;
                // Not further, because the next piece can have another length.
                t = 0.0;
            } else if t < 0.0 && piece > 0 {
                piece -= 1;
                t = 1.0;
            } else if (t.clamp(0.0, 1.0) - from).abs() < 1e-3 {
                break;
            }
        }
        last
    }

    /// Distance to a rod that is `radius` thick, from a point that is `away` from the
    /// line through its middle.
    fn off_rod(&self, away: Vec3, radius: f32) -> f32 {
        let deep = if away.z < 0.0 { self.hollow } else { 1.0 };
        let squash = Vec3::new(self.narrow, 1.0, deep);
        let round = away * squash;
        let length = round.length();
        // As far as the way there is steep, which makes up for being squashed.
        let near = (length - radius) * length.max(1e-9) / (round * squash).length().max(1e-9);
        // Far away that is too careful. It is no closer than the widest round rod.
        near.max(away.length() - radius * (1.0 / self.narrow).max(1.0))
    }

    /// Whether the skin around two of them is the same, give or take what rounding does.
    pub(crate) fn is_like(&self, other: &Self) -> bool {
        self.name == other.name
            && self.origin.distance_squared(other.origin) < 1e-11
            && self.turn.dot(other.turn).abs() > 1.0 - 1e-6
            && self.path == other.path
            && self.dome == other.dome
            && self.thickness == other.thickness
            && self.peel == other.peel
            && self.softness == other.softness
            && self.height == other.height
            && self.color == other.color
            && self.shine == other.shine
            && self.tip_color == other.tip_color
            && self.fade == other.fade
            && self.mottle == other.mottle
            && self.radii == other.radii
            && self.narrow == other.narrow
            && self.hollow == other.hollow
            && self.bulge == other.bulge
            && self.collar == other.collar
            && self.ridge == other.ridge
            && self.rings == other.rings
            && self.windows == other.windows
    }

    /// Whether it is cut and curved the same, wherever it is, give or take what a different
    /// pose does to it.
    pub(crate) fn has_shape_of(&self, other: &Self) -> bool {
        let is_near = |(i, (a, b)): (usize, (&Vec3, &Vec3))| {
            // Fine lines in a solid limb would no longer be on its surface. Only where it leads
            // out of the body does it change with the pose.
            let near = if self.is_limb && i > 0 { 0.002 } else { 0.02 };
            self.on_sheet(*a).distance(other.on_sheet(*b)) < near * self.radius
        };
        self.is_rod == other.is_rod
            && self.holes == other.holes
            && self.path.len() == other.path.len()
            && self.path.iter().zip(&other.path).enumerate().all(is_near)
            && (self.thickness - other.thickness).abs() < 0.1 * self.thickness
            && self.radii == other.radii
            && self.narrow == other.narrow
            && self.hollow == other.hollow
            && self.ridge == other.ridge
            && self.rings == other.rings
    }

    /// Which way is out of the body in the middle of the plate.
    pub fn out(&self) -> Vec3 {
        self.turn * Vec3::Z
    }

    /// Distance to the hard surface, without the skin.
    pub fn distance(&self, p: Vec3) -> f32 {
        let q = self.inside(p);
        let whole = self.whole(q);
        // The rim of one must not close another.
        let cuts = self.windows.iter().map(|window| window.cut(q, whole));
        let (raised, opened) = cuts.fold((whole, f32::NEG_INFINITY), |(raised, opened), cut| {
            (raised.min(cut.raised), opened.max(cut.hard))
        });
        raised.max(opened)
    }

    /// The same without any opening in it, for a place in its own frame.
    fn whole(&self, q: Vec3) -> f32 {
        let mut nearest = Vec3::INFINITY;
        let mut within = false;
        // The distance to a rod, and the piece of it that is closest.
        let mut least = (f32::INFINITY, 0, 0.0);
        for (i, next) in self.links() {
            let (a, b) = (self.path[i], self.path[next]);
            let (along, mut from) = (b - a, q - a);
            if !self.is_rod {
                from.z = 0.0;
                if (a.y > q.y) != (b.y > q.y) && from.x < along.x * from.y / along.y {
                    within = !within;
                }
            }
            let t = from.dot(along) / along.length_squared().max(1e-12);
            let t = t.clamp(0.0, 1.0);
            let from = from - along * t;
            if self.is_rod {
                let radius = self.radius_at(i);
                let radius = radius + (self.radius_at(next) - radius) * t;
                let away = self.off_rod(from, radius);
                if away < least.0 {
                    least = (away, i, t);
                }
            } else if from.length_squared() < nearest.length_squared() {
                nearest = from;
            }
        }
        if self.is_limb {
            let (straight, piece, t) = least;
            // The nearest place of a wide one is not always where its distance is least. Far
            // away the straight pieces tell that well enough.
            let straight = straight + STRAIGHT * self.thickness;
            return self.off_limb(q, piece, t).min(straight);
        }
        if self.is_rod {
            return least.0;
        }
        if within {
            nearest = Vec3::ZERO;
        }
        nearest.z = q.z - domed(self.dome, q - nearest);
        nearest.length() - self.thickness
    }

    /// The points of the [`path`](Self::path) that are joined, around the rim and every
    /// hole.
    pub fn links(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        let count = self.path.len();
        let ends = self.holes.iter().copied().chain([count]);
        let mut starts = [0].into_iter().chain(self.holes.iter().copied()).zip(ends);
        let (mut start, mut end) = starts.next().unwrap_or_default();
        (0..count - usize::from(self.is_rod)).map(move |i| {
            if i == end {
                (start, end) = starts.next().unwrap_or((i, count));
            }
            (i, if i + 1 == end { start } else { i + 1 })
        })
    }

    /// A lower bound on [`distance`](Self::distance) that costs next to nothing.
    pub(crate) fn at_least(&self, p: Vec3) -> f32 {
        p.distance(self.center) - self.radius
    }

    /// How far the skin's edge can stray.
    pub fn stray(&self) -> f32 {
        TATTER * self.torn * self.thickness
    }

    /// How far around its [`center`](Self::center) it can move the skin.
    pub fn reach(&self) -> f32 {
        let lifted = 0.25 * self.softness - self.peel + self.stray();
        self.radius + lifted.max(self.collar)
    }

    /// The skin over it is never further out than this, or further in.
    pub(crate) fn cover(&self) -> f32 {
        4.0 * self.thickness + self.height + 0.25 * self.softness - self.peel.min(0.0) + self.bulge
    }

    pub fn slope(&self) -> f32 {
        let ring = COLLAR_SLOPE * self.bulge / self.collar.max(1e-9);
        let [from, to] = Window::CALM;
        let thin = self.windows.iter().map(|window| window.thick);
        let calm = 1.5 * (self.bulge + 0.25 * self.softness)
            / ((to - from) * thin.fold(f32::INFINITY, f32::min));
        self.steepness * (1.0 + ring) + calm + TATTER * TATTER_SLOPE * self.torn
    }

    /// Whether it can change the skin at a point that is `skin` away from it.
    pub(crate) fn matters(&self, p: Vec3, skin: f32) -> bool {
        let mut margin = self.softness + self.stray() - self.peel;
        if !self.windows.is_empty() {
            margin = margin.max(0.0);
        }
        self.at_least(p) < (skin + margin).max(self.collar)
    }

    /// How far around its [`center`](Self::center) skin can lie that it changes.
    pub(crate) fn touches(&self) -> f32 {
        self.radius + (self.softness + self.stray() - self.peel).max(self.collar)
    }

    /// Lets the skin, `skin` away, swell up around the plate that is `hard` away. It is
    /// highest a little way out and rolls down to the plate, which leaves a seam.
    pub(crate) fn swollen(&self, p: Vec3, skin: f32, hard: f32) -> f32 {
        if hard >= self.collar {
            return skin;
        }
        let out = (hard / self.collar).max(0.0);
        let left = 1.0 - out * out;
        skin - self.bulge * self.beyond_windows(p) * left * left * (0.888 + 1.065 * out)
    }

    /// From 0 in its openings to 1 far away from them. Skin that swells up or melts into it
    /// there would creep out over their rims.
    fn beyond_windows(&self, p: Vec3) -> f32 {
        if self.windows.is_empty() {
            return 1.0;
        }
        let q = self.inside(p);
        let beyond = self.windows.iter().map(|window| window.beyond(q));
        beyond.fold(1.0, f32::min)
    }

    /// Closes the openings in it with soft skin, where there is none yet.
    pub(crate) fn closed(&self, p: Vec3, skin: f32) -> f32 {
        if self.windows.is_empty() {
            return skin;
        }
        let q = self.inside(p);
        let whole = self.whole(q);
        let soft = self.windows.iter().map(|window| window.cut(q, whole).soft);
        soft.fold(skin, f32::min)
    }

    /// A point of the soft skin in a window: `turn` is how far around the limb, in radians,
    /// and `out` goes from 0, inside the limb, to 1, under the rim.
    pub fn window_spot(&self, window: usize, turn: f32, out: f32) -> Vec3 {
        let window = &self.windows[window];
        self.outside(window.spot(turn, out, |q| self.whole(q)))
    }

    /// About where a point of the rim around a window is: `out` goes from 0, deep down in the
    /// opening, to 1, where the rim ends.
    pub fn rim_spot(&self, window: usize, turn: f32, out: f32) -> Vec3 {
        let window = &self.windows[window];
        self.outside(window.rim(turn, out, |q| self.whole(q)))
    }

    /// Moves a point of its surface out of sight if there is a window.
    pub fn under_windows(&self, p: Vec3) -> Vec3 {
        let q = self.inside(p);
        let moved = self.windows.iter().fold(q, |q, window| window.under(q));
        if moved == q { p } else { self.outside(moved) }
    }

    /// Whether soft skin at `p` would lie in one of its openings. It grew there, so it is not raw.
    pub fn is_in_window(&self, p: Vec3) -> bool {
        !self.windows.is_empty() && {
            let q = self.inside(p);
            self.windows.iter().any(|window| window.holds(q))
        }
    }

    /// How high the highest rim around an opening stands out.
    pub fn rim_height(&self) -> f32 {
        self.windows.iter().map(Window::rise).fold(0.0, f32::max)
    }

    /// How far under its surface the nearest thing in an opening is at most.
    pub fn window_depth(&self) -> f32 {
        self.windows.iter().map(Window::depth).fold(0.0, f32::max)
    }

    /// Cuts these openings into it. They are in the world, and it takes them into its frame.
    pub(crate) fn opened(&mut self, windows: impl Iterator<Item = Window>) {
        let back = self.turn.inverse();
        for window in windows {
            let window = Window {
                root: self.inside(window.root),
                axis: back * window.axis,
                lean: back * window.lean,
                ..window
            };
            self.windows.push(window);
        }
        if !self.windows.is_empty() {
            self.radius += self.rim_height();
            self.steepness *= Window::STEEPER;
        }
    }

    /// Drapes the skin, `skin` away from `p`, over the plate that is `hard` away.
    pub(crate) fn drape(&self, p: Vec3, skin: f32, hard: f32) -> f32 {
        let skin = self.closed(p, skin);
        let mut held = hard + self.peel;
        if self.torn > 0.0 {
            held += self.stray() * tatter(self.inside(p) / self.thickness);
        }
        let softness = (self.softness * self.beyond_windows(p)).max(1e-9);
        let near = (softness - (skin - held).abs()).max(0.0);
        let skin = skin.min(held) - near * near / (4.0 * softness);
        self.swollen(p, skin, hard)
    }

    /// The point of a sheet above or below `p`, in the plate's frame. A rod's points are
    /// on it already.
    pub fn on_sheet(&self, p: Vec3) -> Vec3 {
        p.with_z(p.z + domed(self.dome, p))
    }

    /// The points of the [`path`](Self::path) that are its corners, and those halfway
    /// from each to the next.
    pub fn corners(&self) -> [Vec<Vec3>; 2] {
        let at = |first: usize| {
            let points = self.path.iter().skip(first).step_by(ROUNDING);
            points.map(|p| self.outside(self.on_sheet(*p))).collect()
        };
        [at(0), at(ROUNDING / 2)]
    }

    /// Where a point is in the plate's own frame.
    pub fn inside(&self, p: Vec3) -> Vec3 {
        self.turn.inverse() * (p - self.origin)
    }

    pub fn outside(&self, p: Vec3) -> Vec3 {
        self.origin + self.turn * p
    }

    /// The closest point of its hard surface.
    pub(crate) fn settle(&self, p: Vec3) -> Vec3 {
        descend(p, |p| self.distance(p))
    }
}

/// Uneven waves from -1 to 1, fixed in the plate so that they never shimmer.
fn tatter(q: Vec3) -> f32 {
    0.6 * (0.5 * q.x + 1.7 * (0.34 * q.y + 1.1).sin() + 0.2 * q.z).sin()
        + 0.4 * (1.05 * q.y + 1.9 * (0.55 * q.x + 0.25 * q.z).sin()).sin()
}

/// Smooth random numbers from 0 to 1, one for each unit cube and mixed in between.
fn blotch(p: Vec3) -> f32 {
    let cell = p.floor();
    let t = p - cell;
    let t = t * t * (Vec3::splat(3.0) - 2.0 * t);
    let cell = cell.as_ivec3();
    let corner = |x, y, z| speck(cell + IVec3::new(x, y, z));
    let row = |y, z| corner(0, y, z) + (corner(1, y, z) - corner(0, y, z)) * t.x;
    let side = |z| row(0, z) + (row(1, z) - row(0, z)) * t.y;
    side(0) + (side(1) - side(0)) * t.z
}

/// A random number from 0 to 1 that always is the same for the same cube.
fn speck(cell: IVec3) -> f32 {
    let [x, y, z] = cell.to_array().map(|n| n as u32);
    let mut n =
        x.wrapping_mul(0x8da6_b343) ^ y.wrapping_mul(0xd816_3841) ^ z.wrapping_mul(0xcb1a_b31f);
    n = (n ^ (n >> 15)).wrapping_mul(0x2c1b_3c6d);
    n = (n ^ (n >> 12)).wrapping_mul(0x297a_2d39);
    ((n ^ (n >> 15)) & 0xffff) as f32 / 65535.0
}
