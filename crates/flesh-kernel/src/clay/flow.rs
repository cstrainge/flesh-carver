//! Pulling, twisting and swelling a lump of flesh so that the flesh around it gives way.
//!
//! The flesh flows for a moment, and the flow keeps its volume: what is pulled out gets
//! thinner, and what is pushed together bulges. Such a flow is the curl of another field, the
//! way Wolfram von Funck, Holger Theisel and Hans-Peter Seidel did it in "Vector field based
//! shape deformations" (2006). That field fades out at the rim of the brush, and also towards
//! the bones, like at the walls in Robert Bridson's "Curl-noise for procedural fluid flow"
//! (2007). So flesh slides past a bone and never through it.

use super::{Clay, Dab, NODES, PAGE, TaperedCapsule, Vec3, radius};
use crate::Brush;

/// How much of a bone's thickness does not give way.
const CORE: f32 = 0.45;
/// How far out flesh moves freely, the same way. That is just under the skin of a bony limb.
const FREE: f32 = 0.9;
/// Next to a bone the flow changes too fast to work it out in a few places only. That is where
/// flesh moves less freely than this.
const HELD: f32 = 0.97;
/// How many bones can be in the way at once.
const MOST: usize = 4;
/// How far a twist turns, in radians, for each width that the second point is away.
pub(super) const TURN: f32 = 3.0;
/// The most that it gets to, in radians, however far away that is. The bone below stays where it
/// is, and flesh that is wound up more than that turns into thin sheets around it.
const TURNED: f32 = 1.6;
/// The same for how much a lump grows: by e to the power of this.
pub(super) const GROWTH: f32 = 1.5;
/// How much further out than the brush is wide something still moves. That is only what gives
/// way, because the middle of the flow is narrow.
const AROUND: f32 = 1.4;
/// How many voxels the brush has to be wide, so that it is enough to know where some of the
/// nodes come from.
const ROUGH: f32 = 12.0;
/// Those are this far apart.
const LEAP: usize = 2;
const KNOTS: usize = (NODES - 1) / LEAP + 1;
/// How far flesh goes in one step: in widths, in radians and in powers of e.
const STEP: f32 = 0.5;
/// The furthest that any of this goes in one stroke.
const FURTHEST: f32 = 8.0;

/// How flesh flows while a brush drags it along.
#[derive(Clone, Copy, Debug)]
pub(super) struct Flow {
    kind: Kind,
    /// Where it starts.
    at: Vec3,
    /// How far the brush goes, or what it turns around and how far, all in all.
    way: Vec3,
    width: f32,
    pub steps: usize,
    bones: [Option<Shaft>; MOST],
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Tug,
    Twist,
    /// How much, all in all.
    Swell(f32),
}

#[derive(Clone, Copy, Debug)]
struct Shaft {
    start: Vec3,
    /// To the end of it.
    way: Vec3,
    radii: [f32; 2],
}

impl Shaft {
    /// How freely flesh moves at a place, from 0 inside the bone to 1 where the limb ends, and
    /// how that changes.
    fn gives(&self, q: Vec3) -> (f32, Vec3) {
        let from = q - self.start;
        let along = self.way / self.way.length_squared().max(1e-12);
        let t = from.dot(along);
        let (t, along) = match t {
            0.0..=1.0 => (t, along),
            _ => (t.clamp(0.0, 1.0), Vec3::ZERO),
        };
        let off = from - self.way * t;
        let away = off.length();
        let widens = self.radii[1] - self.radii[0];
        let radius = self.radii[0] + widens * t;
        let x = (away / radius - CORE) / (FREE - CORE);
        if x <= 0.0 {
            (0.0, Vec3::ZERO)
        } else if x >= 1.0 {
            (1.0, Vec3::ZERO)
        } else {
            let slope = 30.0 * (x * (1.0 - x)).powi(2) / ((FREE - CORE) * radius);
            let way = off / away - along * (widens * away / radius);
            (x * x * x * (10.0 - 15.0 * x + 6.0 * x * x), way * slope)
        }
    }
}

/// What the values at the start, the middle and the end of four nodes count for each of them, on
/// a curve through all three.
fn weights(node: usize) -> (usize, [f32; 3]) {
    let span = 2 * LEAP;
    let first = (node / span).min((NODES - 1) / span - 1);
    let t = (node - first * span) as f32 / span as f32;
    let weights = [
        (1.0 - t) * (1.0 - 2.0 * t),
        4.0 * t * (1.0 - t),
        t * (2.0 * t - 1.0),
    ];
    (2 * first, weights)
}

impl Flow {
    /// Where what ends up at the nodes of a page comes from, as a way from each of them. Next to
    /// bones that is only right to about a voxel, unless it has to be `exact`. `even` works out
    /// every one: where a page like that meets one of the others, the difference shows as a line.
    pub fn sources(&self, corner: Vec3, voxel: f32, exact: bool, even: bool) -> Box<[Vec3; PAGE]> {
        let mut ways = Box::new([Vec3::ZERO; PAGE]);
        let place = |node: [usize; 3]| corner + Vec3::from_array(node.map(|i| i as f32)) * voxel;
        let way = |node: [usize; 3]| {
            let q = place(node);
            self.source(q) - q
        };
        let mut knots = [Vec3::ZERO; KNOTS * KNOTS * KNOTS];
        let mut is_rough = even || self.width < ROUGH * voxel;
        for (i, to) in knots.iter_mut().enumerate() {
            let knot = [i % KNOTS, i / KNOTS % KNOTS, i / KNOTS / KNOTS].map(|i| i * LEAP);
            if is_rough {
                break;
            }
            *to = way(knot);
            is_rough = exact
                && *to != Vec3::ZERO
                && [0.0, 0.5, 1.0]
                    .into_iter()
                    .any(|part| self.is_held(place(knot) + *to * part));
        }
        if is_rough {
            for (i, to) in ways.iter_mut().enumerate() {
                *to = way([i % NODES, i / NODES % NODES, i / NODES / NODES]);
            }
            return ways;
        }
        // One axis after the other.
        let along: [_; NODES] = std::array::from_fn(weights);
        let mut lines = [Vec3::ZERO; NODES * KNOTS * KNOTS];
        for (i, to) in lines.iter_mut().enumerate() {
            let (first, by) = along[i % NODES];
            let row = &knots[i / NODES * KNOTS + first..];
            *to = row[0] * by[0] + row[1] * by[1] + row[2] * by[2];
        }
        let mut sheets = [Vec3::ZERO; NODES * NODES * KNOTS];
        for (i, to) in sheets.iter_mut().enumerate() {
            let (first, by) = along[i / NODES % NODES];
            let at = i / (NODES * NODES) * NODES * KNOTS + first * NODES + i % NODES;
            *to = lines[at] * by[0] + lines[at + NODES] * by[1] + lines[at + 2 * NODES] * by[2];
        }
        for (i, to) in ways.iter_mut().enumerate() {
            let layer = NODES * NODES;
            let (first, by) = along[i / layer];
            let at = first * layer + i % layer;
            *to = sheets[at] * by[0] + sheets[at + layer] * by[1] + sheets[at + 2 * layer] * by[2];
        }
        ways
    }

    /// Where what ends up at a place comes from.
    pub fn source(&self, q: Vec3) -> Vec3 {
        // The classic way of Runge and Kutta, which gets by with few steps.
        let step = 1.0 / self.steps as f32;
        (0..self.steps).rev().fold(q, |q, i| {
            let end = (i + 1) as f32 * step;
            let halfway = end - 0.5 * step;
            let a = self.speed(q, end);
            let b = self.speed(q - a * (0.5 * step), halfway);
            let c = self.speed(q - b * (0.5 * step), halfway);
            let d = self.speed(q - c * step, end - step);
            q - (a + (b + c) * 2.0 + d) * (step / 6.0)
        })
    }

    /// Whether a bone slows flesh down at a place.
    fn is_held(&self, q: Vec3) -> bool {
        self.bones
            .iter()
            .flatten()
            .any(|bone| bone.gives(q).0 < HELD)
    }

    /// Where the middle of it is at a time from 0 to 1.
    fn middle(&self, time: f32) -> Vec3 {
        match self.kind {
            Kind::Tug => self.at + self.way * time,
            Kind::Twist | Kind::Swell(_) => self.at,
        }
    }

    fn speed(&self, q: Vec3, time: f32) -> Vec3 {
        let from = q - self.middle(time);
        let away = from.length_squared() / (self.width * self.width);
        if away >= 1.0 {
            return Vec3::ZERO;
        }
        let left = 1.0 - away;
        let fades = left * left * left;
        // The field that this is the curl of, and the curl.
        let (field, flow) = match self.kind {
            Kind::Tug => {
                let field = 0.5 * fades * self.way.cross(from);
                // Half of how fast it fades, for each unit further out.
                let falls = -3.0 * left * left / (self.width * self.width);
                let flow = self.way * (fades + falls * from.length_squared())
                    - from * (falls * from.dot(self.way));
                (field, flow)
            }
            Kind::Twist => {
                let field = self.way * (fades * left * self.width * self.width / 8.0);
                (field, self.way.cross(from) * fades)
            }
            // What grows cannot keep its volume.
            Kind::Swell(much) => (Vec3::ZERO, from * (much * fades)),
        };
        let mut gives = 1.0;
        let mut slope = Vec3::ZERO;
        for bone in self.bones.iter().flatten() {
            let (one, its_slope) = bone.gives(q);
            slope = slope * one + its_slope * gives;
            gives *= one;
        }
        flow * gives + slope.cross(field)
    }
}

impl Clay {
    /// How far a twist with a brush of this width gets when the hand goes this far: the further,
    /// the more the flesh resists. The stroke keeps what comes out of this, so it is up to the
    /// tool to ask.
    #[must_use]
    pub fn resisted_twist(by: f32, width: f32) -> f32 {
        let most = TURNED / TURN * width;
        most * (by / most).tanh()
    }

    /// Drags flesh along with a brush that took hold at one place and let go at another.
    pub(super) fn drag(&mut self, brush: Brush, width: f32, strength: f32, [from, to]: [Vec3; 2]) {
        let way = (to - from) / width;
        let hand = width;
        let width = AROUND * width;
        self.look(from, to, width);
        let mut middle = from;
        let (kind, way, far) = match brush {
            Brush::Twist => {
                let turn = (way * TURN * strength.signum()).clamp_length_max(FURTHEST);
                (Kind::Twist, turn, turn.length())
            }
            Brush::Swell => {
                let much = (way.length() * GROWTH).min(GROWTH) * strength.signum();
                // From the middle of the lump, or what is right under the hand would stay there.
                let out = self.land(from, width.max(self.voxel)).1;
                middle = from - out * (0.5 * hand).min(self.limb_depth(from));
                (Kind::Swell(much), Vec3::ZERO, much.abs())
            }
            _ => {
                let way = way.clamp_length_max(FURTHEST);
                (Kind::Tug, way * hand, way.length())
            }
        };
        if far < 1e-4 {
            return;
        }
        let flow = Flow {
            kind,
            at: middle,
            way,
            width,
            steps: (far / STEP).ceil() as usize,
            bones: self.shafts_near(
                from,
                from + if brush == Brush::Tug { way } else { Vec3::ZERO },
                width,
            ),
        };
        let mut dab = Dab::still(brush, width);
        dab.spot.at = middle;
        dab.flow = Some(flow);
        if brush == Brush::Tug {
            dab.steps = flow.steps + 1;
            dab.pull = way / flow.steps as f32;
        }
        self.dab(dab);
    }

    /// How far a place is from the middle of the nearest limb.
    fn limb_depth(&self, at: Vec3) -> f32 {
        let parts = self.mold.body().map_or(&[][..], |body| body.parts());
        let parts = parts.iter().filter(|part| !part.is_muscle);
        let away = parts.map(|part| super::axis(&part.rest, at).1);
        away.fold(f32::INFINITY, f32::min)
    }

    /// The bones that are most in the way between two places.
    fn shafts_near(&self, from: Vec3, to: Vec3, width: f32) -> [Option<Shaft>; MOST] {
        let parts = self.mold.body().map_or(&[][..], |body| body.parts());
        let parts = parts.iter().filter(|part| !part.is_muscle);
        let mut near: Vec<_> = parts
            .filter_map(|part| {
                let bone: &TaperedCapsule = &part.rest;
                let gap = (0..=4).map(|i| {
                    let p = from.lerp(to, i as f32 / 4.0);
                    let (t, away) = super::axis(bone, p);
                    away - radius(bone, t)
                });
                let gap = gap.fold(f32::INFINITY, f32::min);
                let shaft = Shaft {
                    start: bone.start(),
                    way: bone.end() - bone.start(),
                    radii: bone.radii().map(|radius| radius.max(1e-6)),
                };
                (gap < width).then_some((gap, shaft))
            })
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        std::array::from_fn(|i| near.get(i).map(|(_, shaft)| *shaft))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_few_places_tell_where_the_others_come_from() {
        let voxel = 1.0 / 25.0;
        for flow in [
            flow(Kind::Tug, Vec3::new(0.3, 0.7, 0.2), 2),
            flow(Kind::Twist, Vec3::new(0.4, 1.6, -0.5), 4),
        ] {
            let mut worst = 0.0f32;
            for corner in [
                [-0.6, -0.2, 0.1],
                [0.0, 0.1, -0.2],
                [-0.4, 0.3, 0.2],
                [0.1, 0.5, 0.0],
            ] {
                let corner = Vec3::from_array(corner);
                let ways = flow.sources(corner, voxel, true, false);
                for (i, way) in ways.iter().enumerate() {
                    let node = [i % NODES, i / NODES % NODES, i / NODES / NODES];
                    let q = corner + Vec3::from_array(node.map(|i| i as f32)) * voxel;
                    worst = worst.max((q + *way).distance(flow.source(q)) / voxel);
                }
            }
            assert!(worst < 0.1, "{:?}: {worst} voxels", flow.kind);
        }
    }

    fn flow(kind: Kind, way: Vec3, steps: usize) -> Flow {
        let bone = Shaft {
            start: Vec3::new(-2.0, -0.6, 0.1),
            way: Vec3::X * 4.0,
            radii: [0.5, 0.7],
        };
        Flow {
            kind,
            at: Vec3::ZERO,
            way,
            width: 1.0,
            steps,
            bones: [Some(bone), None, None, None],
        }
    }

    /// How much bigger a bit of flesh was at some places before it flowed there.
    fn stretch(flow: Flow) -> Vec<f32> {
        let places =
            (0..343).map(|i| Vec3::new((i % 7) as f32, (i / 7 % 7) as f32, (i / 49) as f32));
        let places = places.map(|p| (p - 3.0) * 0.27 + Vec3::new(0.013, 0.007, 0.003));
        let h = 2e-3;
        places
            .map(|p| {
                let along = |e: Vec3| (flow.source(p + e * h) - flow.source(p - e * h)) / (2.0 * h);
                along(Vec3::X).dot(along(Vec3::Y).cross(along(Vec3::Z)))
            })
            .collect()
    }

    #[test]
    fn flesh_keeps_its_volume() {
        for (kind, way, steps, most) in [
            (Kind::Tug, Vec3::new(0.3, 0.7, 0.2), 2, 0.05),
            (Kind::Twist, Vec3::new(0.4, 1.2, -0.5), 3, 0.05),
            (Kind::Tug, Vec3::new(0.3, 0.7, 0.2), 100, 0.005),
        ] {
            let stretch = stretch(flow(kind, way, steps));
            let worst = stretch.iter().map(|s| (s - 1.0).abs()).fold(0.0, f32::max);
            assert!(worst < most, "{kind:?} {steps} {worst}");
        }
    }

    #[test]
    fn bones_stay_where_they_are() {
        let tug = flow(Kind::Tug, Vec3::new(0.0, -0.8, 0.0), 8);
        for x in [-0.3, 0.0, 0.4] {
            let inside = Vec3::new(x, -0.6, 0.15);
            assert_eq!(tug.source(inside), inside);
        }
    }

    #[test]
    fn a_tug_and_the_way_back_cancel_out() {
        let way = Vec3::new(0.2, 0.6, 0.0);
        let there = flow(Kind::Tug, way, 10);
        let back = Flow {
            at: way,
            way: -way,
            ..there
        };
        let p = Vec3::new(0.2, 0.5, -0.1);
        assert!(there.source(back.source(p)).distance(p) < 0.01);
        assert!(there.source(p).distance(p) > 0.3);
    }
}
