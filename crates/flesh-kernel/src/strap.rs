use std::sync::Arc;

use glam::{Quat, Vec3};

use crate::{CrossSection, Field, TaperedCapsule, plate::Seat};

/// How far a strap lifts off the bone inside a bend, relative to how thick it is.
/// Further and there would be a gap.
const LIFT: f32 = 0.6;
/// How deep the ends sit in the skin, in thicknesses.
const ROOT: f32 = 0.6;
/// How far the middle of the flesh is above the skin, relative to how thick it is.
const RIDE: f32 = 0.1;
/// The steepest that a strap swells, per unit along it.
const STEEPEST: f32 = 0.9;
/// How much a strap can shorten and stretch before its thickness stops changing.
const STRETCH: [f32; 2] = [0.4, 2.5];
/// Bulges closer together than this, along the strap, become one.
const APART: f32 = 0.1;

/// How much harder than usual flesh of some tone bunches up.
pub(crate) fn bunching(tone: f32) -> f32 {
    // Half as much without tone, and half as much again with all of it.
    0.5 + tone
}

/// Where one end of a strap holds on.
#[derive(Clone, Debug, PartialEq)]
pub struct Root {
    /// The bone it moves with.
    pub home: Arc<str>,
    /// How far along that bone, from 0 to 1.
    pub along: f32,
    /// From there to the resting skin, in the bone's frame: side, along, front.
    pub offset: Vec3,
}

impl Root {
    /// The same place, counted from another point along its bone, which is `length`
    /// long.
    pub fn reseated(mut self, along: f32, length: f32) -> Self {
        self.offset.y += (self.along - along) * length;
        self.along = along;
        self
    }
}

/// How thick a strap is somewhere.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bulge {
    /// How far along the strap, from 0 to 1.
    pub at: f32,
    /// In meters, for the resting body.
    pub radius: f32,
}

/// A muscle strung between any two places on the body.
///
/// It lies on the skin and runs straight from one end to the other, around whatever
/// is in the way. It thickens when its ends come closer.
#[derive(Clone, Debug, PartialEq)]
pub struct Strap {
    /// Unique among everything in a creature that has a name.
    pub name: Arc<str>,
    pub ends: [Root; 2],
    /// How thick it is at the ends, in meters.
    pub thickness: f32,
    /// How thick it is in between, in order. Bulges, or pinches if they are thinner.
    pub bulges: Vec<Bulge>,
    /// 0 is a round cord and 1 a broad band.
    pub flat: f32,
    /// How hard it bunches up, from 0 to 1.
    pub tone: f32,
}

/// One end of a strap in a pose.
#[derive(Clone, Copy)]
pub(crate) struct RootSeat<'a> {
    pub seat: Seat,
    /// The flesh of its bone.
    pub flesh: &'a [&'a TaperedCapsule],
}

/// The bones that a strap lies on, from its first end to its last.
pub(crate) struct StrapBed<'a> {
    /// At rest and in the pose.
    pub ends: [[RootSeat<'a>; 2]; 2],
    /// All of the flesh at rest.
    pub flesh: &'a [&'a TaperedCapsule],
    pub bends: &'a [Bend<'a>],
}

/// A joint between two of those bones.
pub(crate) struct Bend<'a> {
    /// Where it is at rest and in the pose.
    pub joint: [Vec3; 2],
    pub radius: f32,
    /// From here along the bones on each side, at rest.
    pub ways: [Vec3; 2],
    /// How the bones on each side are turned by the pose.
    pub turns: [Quat; 2],
    /// Their flesh, at rest and in the pose.
    pub flesh: [[&'a [&'a TaperedCapsule]; 2]; 2],
}

impl Bend<'_> {
    /// How much a point on the resting body belongs to the bone after the joint. The
    /// rest of it belongs to the one before.
    fn share(&self, p: Vec3) -> f32 {
        let along = 0.5 * (p - self.joint[0]).dot(self.ways[1] - self.ways[0]);
        let t = (0.5 + along / (3.0 * self.radius)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }
}

impl Strap {
    /// The thinnest and thickest that one gets, in meters.
    pub const THICKNESS: [f32; 2] = [0.0005, 1.0];

    /// A slim strap between two points on the surface of `flesh`, in any pose. Returns
    /// `None` if they are too close together for one.
    pub fn between(name: impl Into<Arc<str>>, flesh: &Field, points: [Vec3; 2]) -> Option<Self> {
        let [(a, thick_a), (b, thick_b)] = [root(flesh, points[0])?, root(flesh, points[1])?];
        let limb = 0.5 * (thick_a + thick_b);
        let length = points[0].distance(points[1]);
        if length < 0.8 * limb {
            return None;
        }
        let thickness = (0.16 * limb).min(0.08 * length);
        Some(Self {
            name: name.into(),
            ends: [a, b],
            thickness,
            bulges: vec![Bulge {
                at: 0.5,
                radius: 1.6 * thickness,
            }],
            flat: 0.0,
            tone: 0.5,
        })
    }

    /// Moves one end to a point on the surface of `flesh`, in any pose. Returns false
    /// off the body.
    pub fn move_end(&mut self, end: usize, flesh: &Field, to: Vec3) -> bool {
        let found = root(flesh, to);
        if let Some((root, _)) = found.clone() {
            self.ends[end] = root;
        }
        found.is_some()
    }

    /// How thick it is at rest, `at` from 0 to 1 along it.
    pub fn profile(&self, at: f32) -> f32 {
        let end = |at| Bulge {
            at,
            radius: self.thickness,
        };
        let mut points = vec![end(0.0)];
        points.extend(&self.bulges);
        points.push(end(1.0));
        let next = points.iter().position(|p| p.at > at);
        let next = next.unwrap_or(points.len() - 1).max(1);
        let rise = |i: usize| {
            let (a, b) = (points[i - 1], points[i]);
            (b.radius - a.radius) / (b.at - a.at).max(1e-4)
        };
        // Level on every top and bottom, and never past the points on either side.
        let slope = |i: usize| {
            if i == 0 || i + 1 == points.len() {
                return 0.0;
            }
            let (before, after) = (rise(i), rise(i + 1));
            if before * after > 0.0 {
                2.0 * before * after / (before + after)
            } else {
                0.0
            }
        };
        let (a, b) = (points[next - 1], points[next]);
        let long = (b.at - a.at).max(1e-4);
        let t = ((at - a.at) / long).clamp(0.0, 1.0);
        let (from, to) = (slope(next - 1) * long, slope(next) * long);
        let (t2, t3) = (t * t, t * t * t);
        a.radius * (2.0 * t3 - 3.0 * t2 + 1.0)
            + from * (t3 - 2.0 * t2 + t)
            + b.radius * (3.0 * t2 - 2.0 * t3)
            + to * (t3 - t2)
    }

    /// Takes hold of the bulge that is here, or makes one. Returns its place in the
    /// list.
    pub fn bulge_at(&mut self, at: f32) -> usize {
        let at = at.clamp(APART, 1.0 - APART);
        let away = |bulge: &Bulge| (bulge.at - at).abs();
        let near = (0..self.bulges.len())
            .min_by(|a, b| away(&self.bulges[*a]).total_cmp(&away(&self.bulges[*b])));
        if let Some(near) = near.filter(|near| away(&self.bulges[*near]) < 1.8 * APART) {
            return near;
        }
        let radius = self.profile(at);
        let next = self.bulges.iter().position(|bulge| bulge.at > at);
        let next = next.unwrap_or(self.bulges.len());
        self.bulges.insert(next, Bulge { at, radius });
        next
    }

    /// Reshapes a bulge. It stops short of the ones on either side.
    pub fn set_bulge(&mut self, index: usize, to: Bulge) {
        let low = match index {
            0 => 0.0,
            _ => self.bulges[index - 1].at,
        };
        let high = self.bulges.get(index + 1).map_or(1.0, |next| next.at);
        let [thin, thick] = Self::THICKNESS;
        self.bulges[index] = Bulge {
            at: to.at.clamp(low + APART, (high - APART).max(low + APART)),
            radius: to.radius.clamp(thin, thick),
        };
    }

    pub(crate) fn problem(&self) -> Option<&'static str> {
        let finite = |end: &Root| end.along.is_finite() && end.offset.is_finite();
        let mut at = 0.0;
        let is_ordered = self.bulges.iter().all(|bulge| {
            let is_after = bulge.at > at && bulge.at < 1.0;
            at = bulge.at;
            is_after && bulge.radius.is_finite() && bulge.radius > 0.0
        });
        if !self.ends.iter().all(finite) {
            Some("ends must be finite")
        } else if !(self.thickness.is_finite() && self.thickness > 0.0) {
            Some("thickness must be positive")
        } else if !is_ordered {
            Some("bulges must be positive and in order")
        } else if !(0.0..=1.0).contains(&self.flat) || !(0.0..=1.0).contains(&self.tone) {
            Some("flat and tone must be within 0 to 1")
        } else {
            None
        }
    }

    /// Where one end is, and which way is out there.
    fn hold(&self, end: usize, on: RootSeat<'_>) -> (Vec3, Vec3) {
        let root = &self.ends[end];
        let across = Vec3::new(root.offset.x, 0.0, root.offset.z);
        let out = across.try_normalize();
        let out = out.or_else(|| root.offset.try_normalize());
        let out = on.seat.turn * out.unwrap_or(Vec3::Z);
        let mut at = on.seat.outside(root.offset);
        // The limb may have been made thicker or thinner since.
        for _ in 0..6 {
            at -= out * (gap(on.flesh, at) + ROOT * self.thickness);
        }
        (at, out)
    }

    /// The places that its pieces run between, and how thick it is there: its ends and
    /// bulges, and the joints that it passes.
    ///
    /// It is level at each of them. Pieces that met on a slope would show a ring.
    fn stations(&self, bed: &StrapBed<'_>) -> Vec<Bulge> {
        let [(from, _), (to, _)] = [0, 1].map(|end| self.hold(end, bed.ends[0][end]));
        let chord = to - from;
        let passed = bed.bends.iter().map(|bend| {
            let at = (bend.joint[0] - from).dot(chord) / chord.length_squared().max(1e-12);
            let radius = self.profile(at);
            Bulge { at, radius }
        });
        let mut stations = vec![Bulge {
            at: 0.0,
            radius: self.thickness,
        }];
        stations.extend(&self.bulges);
        stations.push(Bulge {
            at: 1.0,
            radius: self.thickness,
        });
        for joint in passed {
            let is_free = |other: &Bulge| (other.at - joint.at).abs() > APART;
            if (0.0..1.0).contains(&joint.at) && stations.iter().all(is_free) {
                stations.push(joint);
            }
        }
        stations.sort_by(|a, b| a.at.total_cmp(&b.at));
        stations
    }

    /// How far its middle is above the skin where it is this thick. A band lies flatter.
    fn ride(&self, radius: f32) -> f32 {
        RIDE * radius / self.section().aspect
    }

    fn section(&self) -> CrossSection {
        CrossSection::new(1.0 + 2.0 * self.flat, 0.0, 0.0)
    }

    /// Where it runs on the resting body, and which way is out there.
    fn laid(&self, stations: &[Bulge], bed: &StrapBed<'_>) -> Line {
        let [from, to] = [0, 1].map(|end| self.hold(end, bed.ends[0][end]));
        let ((from, out_from), (to, out_to)) = (from, to);
        let chord = to - from;
        let place = |s: f32| {
            // Square to the line, so that how far along it a point is stays the same.
            let out = out_from.lerp(out_to, s).try_normalize();
            (from + chord * s, square(out.unwrap_or(out_from), chord))
        };
        // How far the straight line passes under a joint that it should go around.
        let under = bed.bends.iter().map(|bend| {
            let [corner, _] = bend.joint;
            let s = (corner - from).dot(chord) / chord.length_squared().max(1e-12);
            let (at, out) = place(s.clamp(0.0, 1.0));
            (corner - at).dot(out)
        });
        let under = under.fold(0.0, f32::max);
        let thickest = bed.flesh.iter().flat_map(|bone| bone.radii());
        let thickest = thickest.fold(0.0, f32::max);
        let laid = stations.iter().map(|station| {
            let (at, out) = place(station.at);
            if station.at == 0.0 || station.at == 1.0 {
                return (at, out);
            }
            let clear = self.ride(station.radius);
            // From outside in, so that it lands on the near side of the limb.
            let mut height = under + thickest + clear;
            for _ in 0..48 {
                let gap = gap(bed.flesh, at + out * height) - clear;
                if gap < 1e-5 || height <= 0.0 {
                    break;
                }
                height -= gap;
            }
            (at + out * height.max(0.0), out)
        });
        laid.collect()
    }

    /// Where it runs in the pose, given where it does at rest, and how long it would be
    /// if it were pulled straight.
    ///
    /// It is carried by the bones, so it stays on its side of the limb and goes around
    /// the outside of a bend. Across the inside it lifts off a little.
    fn posed(&self, stations: &[Bulge], rest: &Line, bed: &StrapBed<'_>) -> (Line, f32) {
        let holds = [0, 1].map(|end| self.hold(end, bed.ends[1][end]));
        let [(from, _), (to, _)] = holds;
        let (rest_from, rest_to) = (rest[0].0, rest[rest.len() - 1].0);
        let mut straight = Vec::new();
        let mut line = Vec::new();
        for (station, (p, out)) in stations.iter().zip(rest) {
            let end = [0.0, 1.0].iter().position(|end| *end == station.at);
            if let Some(end) = end {
                straight.push(holds[end]);
                line.push(holds[end]);
                continue;
            }
            let (at, turn) = carried(*p, *out, bed);
            let out = turn * *out;
            let s = station.at;
            let taut = from.lerp(to, s) + turn * (*p - rest_from.lerp(rest_to, s));
            let lift = (taut - at).dot(out);
            let slack = bed
                .bends
                .iter()
                .map(|bend| bend.radius)
                .fold(1e-3, f32::max);
            let t = (lift / (0.5 * slack)).clamp(0.0, 1.0);
            straight.push((at.lerp(taut, t * t * (3.0 - 2.0 * t)), out));
            // Eases up to the most it can lift.
            let most = LIFT * station.radius;
            let lift = lift.max(0.0);
            line.push((at + out * (lift * most / (lift + most)), out));
        }
        (line, length(&straight))
    }

    /// Its pieces at rest and in the pose.
    pub(crate) fn shapes(&self, bed: &StrapBed<'_>) -> Vec<[TaperedCapsule; 2]> {
        let stations = self.stations(bed);
        let rest = self.laid(&stations, bed);
        let (posed, long) = self.posed(&stations, &rest, bed);
        let [least, most] = STRETCH;
        let stretch = (long / length(&rest).max(1e-6)).clamp(least, most);
        let swell = stretch.powf(-0.5 * bunching(self.tone));
        let pieces = [(rest, 1.0), (posed, swell)].map(|(mut line, swell)| {
            // Tendons keep their thickness.
            let fat = stations.iter().map(|Bulge { radius, .. }| {
                self.thickness.min(*radius) + (radius - self.thickness).max(0.0) * swell
            });
            let mut fat: Vec<f32> = fat.collect();
            // More of it stands out as it swells.
            for ((at, out), (now, station)) in line.iter_mut().zip(fat.iter().zip(&stations)) {
                *at += *out * (self.ride(*now) - self.ride(station.radius));
            }
            // A curve is half as steep again as a straight line between its ends.
            let step = |i: usize| STEEPEST / 1.5 * line[i].0.distance(line[i + 1].0);
            for i in 1..fat.len() {
                fat[i] = fat[i].min(fat[i - 1] + step(i - 1));
            }
            for i in (1..fat.len()).rev() {
                fat[i - 1] = fat[i - 1].min(fat[i] + step(i - 1));
            }
            let pairs = line.windows(2).zip(fat.windows(2));
            let pieces = pairs.map(|(line, fat)| {
                let [(a, out_a), (b, out_b)] = [line[0], line[1]];
                let section = [self.section(); 2];
                TaperedCapsule::curved(a, b, [fat[0], fat[1]], [0.0; 2], out_a + out_b, section)
            });
            pieces.collect::<Vec<_>>()
        });
        let [rest, posed] = pieces;
        rest.into_iter().zip(posed).map(|(a, b)| [a, b]).collect()
    }
}

/// Points along a strap, and which way is out at each.
type Line = Vec<(Vec3, Vec3)>;

fn length(line: &[(Vec3, Vec3)]) -> f32 {
    line.windows(2).map(|p| p[0].0.distance(p[1].0)).sum()
}

/// Where the bones of a strap take a point on the resting body, and how they turn it.
fn carried(p: Vec3, out: Vec3, bed: &StrapBed<'_>) -> (Vec3, Quat) {
    let nearest = bed.bends.iter().min_by(|a, b| {
        let away = |bend: &Bend<'_>| bend.joint[0].distance(p);
        away(a).total_cmp(&away(b))
    });
    let Some(bend) = nearest else {
        let [rest, posed] = bed.ends.map(|ends| ends[0]);
        let turn = posed.seat.turn * rest.seat.turn.inverse();
        let at = posed.seat.outside(rest.seat.inside(p));
        let rise = gap(rest.flesh, p) - gap(posed.flesh, at);
        return (at + turn * out * rise, turn);
    };
    let share = bend.share(p);
    let turn = bend.turns[0].slerp(bend.turns[1], share);
    let at = bend.joint[1] + turn * (p - bend.joint[0]);
    // Where flesh swells or thins, what lies on it comes along.
    let [before, after] = bend
        .flesh
        .map(|[rest, posed]| gap(rest, p) - gap(posed, at));
    let near = 2.0 * bend.radius;
    let rise = (before + (after - before) * share).clamp(-near, near);
    (at + turn * out * rise, turn)
}

/// How far a point is above some flesh.
fn gap(flesh: &[&TaperedCapsule], p: Vec3) -> f32 {
    let gaps = flesh.iter().map(|bone| {
        let distance = bone.distance(p);
        if distance.value > 0.0 {
            distance.step()
        } else {
            distance.value
        }
    });
    gaps.fold(f32::INFINITY, f32::min)
}

fn square(out: Vec3, chord: Vec3) -> Vec3 {
    let across = chord.cross(out).cross(chord).try_normalize();
    across.unwrap_or_else(|| chord.normalize_or(Vec3::X).any_orthonormal_vector())
}

/// Finds the bone under a point on the surface, and how thick it is there.
fn root(flesh: &Field, p: Vec3) -> Option<(Root, f32)> {
    let weights = flesh.weights(p, 0.0);
    let (home, _) = weights.into_iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
    let bone = home.posed;
    // Right at the start it would be hard to tell from the bone before.
    let along = match bone.coords(p).t {
        along if bone.length() > 0.0 => along.max(0.01),
        along => along,
    };
    let (seat, rest) = (Seat::on(&bone, along), Seat::on(&home.rest, along));
    let skin = flesh.settle_at_rest(rest.outside(seat.inside(p)));
    let root = Root {
        home: home.name.clone(),
        along,
        offset: rest.inside(skin),
    };
    let thick = root.offset.length();
    Some((root, thick))
}
