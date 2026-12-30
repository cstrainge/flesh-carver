//! The hard bones inside of the flesh.
//!
//! Every limb has them without anyone asking: poles that are some share as thick as the flesh
//! around them. They follow the same joints in the same pose, so what is done to one moves the
//! other. A limb can also be divided into [segments](Armature::set_segments), like a backbone,
//! which are one bone as far as its length goes.

use std::sync::Arc;

use glam::{Quat, Vec3};

use crate::bend::Curve;
use crate::{Armature, CrossSection, Field, JointId, Part, Pose, Rooting, TaperedCapsule};

/// How thick a bone is next to its flesh, if nobody says.
const CORE: f32 = 0.4;
/// How thick a bone is halfway along a muscle, next to its ends.
const SHAFT: f32 = 0.8;
/// The gap between two segments, next to how long one is.
const GAP: f32 = 0.1;

/// Joints of a limb in a row, and how far from the first each is along the bones.
struct Row {
    places: Vec<Stop>,
}

struct Stop {
    /// How far along the limb, at rest.
    along: f32,
    rest: Vec3,
    posed: Vec3,
    /// How the bone that leads here is turned, and what comes after it.
    turns: [Quat; 2],
    radius: f32,
    aspect: f32,
    /// How the bone that leads here leaves the straight line, at rest.
    curve: Curve,
}

/// A place on a limb.
struct Spot {
    rest: Vec3,
    way: Vec3,
    posed: Vec3,
    turn: Quat,
    radius: f32,
    aspect: f32,
}

impl Armature {
    /// How thick a bone is as a share of the flesh around it, if nobody says.
    pub const CORE: f32 = CORE;

    /// How thick the bone at a joint is, as a share of the flesh there.
    pub fn core(&self, joint: JointId) -> f32 {
        self.joint_at_rest(joint).core.unwrap_or(CORE)
    }

    /// How thick the bone at a joint is, in meters. Where a muscle bulges the bone does not.
    fn bone_radius(&self, joint: usize) -> f32 {
        let own = |joint: usize| {
            let joint = JointId(joint);
            self.core(joint) * self.joint_at_rest(joint).radius
        };
        match self.after_belly(JointId(joint)) {
            Some(next) => SHAFT * 0.5 * (own(self.parent(joint).unwrap_or(0)) + own(next.0)),
            None => own(joint),
        }
    }

    /// Makes the bone at a joint thicker or thinner, or as thick as usual with `None`.
    ///
    /// # Panics
    ///
    /// If `joint` belongs to another armature and does not exist here.
    pub fn set_core(&mut self, joint: JointId, core: Option<f32>) {
        self.joint_mut(joint).core = core;
    }

    /// Makes the bone at a joint wide and flat above 1, or deep and narrow below.
    ///
    /// # Panics
    ///
    /// If `joint` belongs to another armature and does not exist here.
    pub fn set_core_aspect(&mut self, joint: JointId, aspect: f32) {
        self.joint_mut(joint).core_aspect = aspect;
    }

    /// Divides the bones of a limb into segments, with how long each is next to the others, or
    /// makes them whole again if there are fewer than two. Together they are always as long as
    /// the limb, so when one grows the others make room.
    pub fn set_segments(&mut self, limb: &str, lengths: &[f32]) {
        self.segments.retain(|(other, _)| **other != *limb);
        if lengths.len() > 1 {
            self.segments.push((limb.into(), lengths.to_vec()));
        }
    }

    /// How long the segments of a limb are next to each other. Empty if it has none.
    pub fn segments(&self, limb: &str) -> &[f32] {
        let mut all = self.segments.iter();
        all.find(|(other, _)| **other == *limb)
            .map_or(&[], |(_, lengths)| lengths)
    }

    /// Where the joints of the hard bones are.
    fn bone_places(&self, frames: &[(Vec3, Quat)]) -> Vec<Vec3> {
        // The bone goes straight on where a muscle is, whatever that does.
        let place = |joint: usize| match self.after_belly(JointId(joint)) {
            // One that bends has the muscle on its curve.
            Some(next) if !self.bends(next.0) => {
                let before = self.parent(joint).unwrap_or(0);
                let [from, at, to] =
                    [before, joint, next.0].map(|i| self.joint_at_rest(JointId(i)).position);
                let t = from.distance(at) / (from.distance(at) + at.distance(to)).max(1e-9);
                frames[before].0.lerp(frames[next.0].0, t)
            }
            _ => frames[joint].0,
        };
        (0..self.joints_count()).map(place).collect()
    }

    /// Where each segment of a limb starts and ends along it, in a pose. The shape of one can
    /// lie across that.
    pub fn segment_ends(&self, limb: &str, pose: &Pose) -> Vec<[Vec3; 2]> {
        let rest = self.bone_places(&self.frames(&Pose::default()));
        let frames = self.frames(pose);
        let posed = self.bone_places(&frames);
        let Some(row) = self.row_of(limb, [&rest, &posed], &frames) else {
            return Vec::new();
        };
        let spans = spans(self.segments(limb)).into_iter();
        let whole = row.length();
        spans
            .map(|span| span.map(|at| row.at(at * whole).posed))
            .collect()
    }

    /// How big each segment of a limb is at rest, and which way it lies.
    pub fn segment_boxes(&self, limb: &str) -> Vec<SegmentBox> {
        let frames = self.frames(&Pose::default());
        let rest = self.bone_places(&frames);
        let Some(row) = self.row_of(limb, [&rest, &rest], &frames) else {
            return Vec::new();
        };
        let front = self.front_of(limb);
        let whole = row.length();
        let boxes = spans(self.segments(limb)).into_iter().map(|[from, to]| {
            let spot = row.at(0.5 * (from + to) * whole);
            let front = crate::capsule::square_front(front, spot.way);
            let w = spot.aspect.max(0.01).sqrt();
            SegmentBox {
                middle: spot.rest,
                axes: [spot.way.cross(front), front, spot.way],
                half: [spot.radius * w, spot.radius / w, 0.5 * (to - from) * whole]
                    .map(|half| half.max(1e-6)),
            }
        });
        boxes.collect()
    }

    /// Only the hard bones, in a pose. `flesh` is the same creature in the same pose, whose
    /// plates and solid limbs are in it too.
    ///
    /// Bones go by the names of the parts of the flesh. The segments of a limb go by its name
    /// and their number, like `spine/3`.
    pub fn compile_bones(&self, pose: &Pose, flesh: &Field) -> Field {
        let rest = self.frames(&Pose::default());
        let frames = self.frames(pose);
        let wrings = self.wrings(pose);
        let (rest, posed) = (self.bone_places(&rest), self.bone_places(&frames));
        let radius = |joint: usize| self.bone_radius(joint);
        let section = |joint: usize| {
            CrossSection::new(self.joint_at_rest(JointId(joint)).core_aspect, 0.0, 0.0)
        };
        let part = |name, rest, posed, is_secondary| Part {
            along: [0.0, 1.0],
            name,
            rest,
            posed,
            softness: 0.0,
            detail: None,
            is_muscle: false,
            continues: false,
            is_secondary,
            rooting: Rooting::GoesOn,
        };

        // What only ties a limb to the middle of its host has no bone. It would cross the inside
        // of a chest from each rib.
        let is_tie = |part: &&Part| part.rooting == Rooting::Hidden;
        let ties: Vec<&str> = flesh
            .parts()
            .iter()
            .filter(is_tie)
            .map(|part| &*part.name)
            .collect();

        let mut parts = Vec::new();
        if self.is_ball() {
            let ball = TaperedCapsule::sphere(rest[0], radius(0));
            let moved = ball.carried(rest[0], frames[0].1, posed[0]);
            parts.push(part(self.name(JointId(0)).into(), ball, moved, false));
        }
        for index in 1..self.joints_count() {
            let joint = JointId(index);
            let before = self.parent(index).unwrap_or(0);
            let is_sprout = self.is_sprout(joint);
            let limb = limb_of(self.name(joint));
            let is_divided = !self.segments(limb).is_empty()
                && !is_sprout
                && limb_of(self.name(JointId(before))) == limb;
            if self.is_solid(joint) || is_divided || ties.contains(&self.name(joint)) {
                continue;
            }
            let start = self.anchor(index);
            let turn = frames[before].1 * self.wrung_under(index, &wrings);
            let from = if is_sprout {
                self.posed_start(index, pose, &frames, &wrings)
            } else {
                posed[before]
            };
            let first = if is_sprout { index } else { before };
            let bone = self.bone(joint).unwrap_or_default();
            let sections = [first, index].map(section);
            let radii = [first, index].map(radius);
            let curve = self.curve(index);
            let shape = |from, to, front| {
                TaperedCapsule::curved(from, to, radii, [0.0; 2], front, sections).along(curve)
            };
            let whole = shape(start, rest[index], bone.front);
            let [_, _, front] = whole.frame();
            let moved = shape(from, posed[index], turn * front).wrung(wrings[index]);
            parts.push(part(
                self.name(joint).into(),
                whole,
                moved,
                bone.is_secondary,
            ));
        }
        for (limb, lengths) in &self.segments {
            let Some(row) = self.row_of(limb, [&rest, &posed], &frames) else {
                continue;
            };
            let front = self.front_of(limb);
            let is_secondary = self
                .joint_ids()
                .any(|joint| limb_of(self.name(joint)) == &**limb && self.is_secondary(joint));
            for (number, [from, to]) in spans(lengths).into_iter().enumerate() {
                let whole = row.length();
                let spot = row.at(0.5 * (from + to) * whole);
                let shape = segment(&spot, (to - from) * whole, front);
                let moved = shape.carried(spot.rest, spot.turn, spot.posed);
                parts.push(part(
                    format!("{limb}/{number}").into(),
                    shape,
                    moved,
                    is_secondary,
                ));
            }
        }
        if parts.is_empty() {
            // All of it is solid. Something has to be there.
            let speck = TaperedCapsule::sphere(rest[0], 1e-4);
            let moved = speck.carried(rest[0], frames[0].1, posed[0]);
            parts.push(part(self.name(JointId(0)).into(), speck, moved, false));
        }
        let mut field = Field::new(parts);
        field.set_is_bones();
        if !flesh.plates().is_empty() {
            field.set_plates(flesh.plates().to_vec());
        }
        field
    }

    /// The first joint of a limb with this name.
    pub(crate) fn first_of(&self, limb: &str) -> Option<JointId> {
        let mut joints = self.joint_ids();
        joints.find(|joint| limb_of(self.name(*joint)) == limb)
    }

    pub(crate) fn joint_ids(&self) -> impl Iterator<Item = JointId> {
        (0..self.joints_count()).map(JointId)
    }

    /// Which way the front of a limb faces.
    fn front_of(&self, limb: &str) -> Vec3 {
        let mut joints = self.joint_ids().skip(1);
        let bone = joints.find(|joint| limb_of(self.name(*joint)) == limb);
        let bone = bone.and_then(|joint| self.bone(joint));
        bone.unwrap_or_default().front
    }

    /// The joints of a limb from its first to its last. `None` if it has no length.
    fn row_of(
        &self,
        limb: &str,
        [rest, posed]: [&[Vec3]; 2],
        frames: &[(Vec3, Quat)],
    ) -> Option<Row> {
        let mut places: Vec<Stop> = Vec::new();
        for joint in self.joint_ids() {
            if limb_of(self.name(joint)) != limb {
                continue;
            }
            // Solid ones have a shape of their own.
            if !places.is_empty() && self.is_solid(joint) {
                break;
            }
            let at = rest[joint.0];
            let before = places.last();
            let curve = match before {
                Some(_) => self.curve_at_rest(joint.0),
                None => Curve::default(),
            };
            let along = before.map_or(0.0, |stop| stop.along + curve.length(at - stop.rest));
            let turn = frames[joint.0].1;
            let from = before.map_or(turn, |stop| stop.turns[1]);
            let known = self.joint_at_rest(joint);
            places.push(Stop {
                along,
                rest: at,
                posed: posed[joint.0],
                // The last one has nothing beyond it that could turn a segment.
                turns: [from, turn],
                radius: self.bone_radius(joint.0),
                aspect: known.core_aspect,
                curve,
            });
        }
        if let Some(last) = places.last_mut() {
            last.turns[1] = last.turns[0];
        }
        let row = Row { places };
        (row.places.len() > 1 && row.length() > 1e-6).then_some(row)
    }
}

/// The room that a segment of a bone takes: across, from front to back, and along the limb.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SegmentBox {
    pub middle: Vec3,
    pub axes: [Vec3; 3],
    /// Half as long as it is along each of those.
    pub half: [f32; 3],
}

impl SegmentBox {
    /// The same place in another one.
    pub fn across(&self, other: &Self, p: Vec3) -> Vec3 {
        let way = p - self.middle;
        let parts = (0..3).map(|i| {
            let share = way.dot(self.axes[i]) / self.half[i];
            other.axes[i] * (share * other.half[i])
        });
        other.middle + parts.sum::<Vec3>()
    }

    /// How big it is, whatever its shape.
    pub fn size(&self) -> f32 {
        self.half.iter().product::<f32>().cbrt()
    }
}

impl Row {
    fn length(&self) -> f32 {
        self.places.last().map_or(0.0, |stop| stop.along)
    }

    /// The place this far along the limb.
    fn at(&self, along: f32) -> Spot {
        let last = self.places.len() - 1;
        let to = self.places.iter().position(|stop| stop.along >= along);
        let to = to.unwrap_or(last).max(1);
        let [a, b] = [&self.places[to - 1], &self.places[to]];
        let long = (b.along - a.along).max(1e-9);
        let t = ((along - a.along) / long).clamp(0.0, 1.0);
        let way = |i: usize| (self.places[i].rest - self.places[i - 1].rest).normalize_or(Vec3::Y);
        // Halfway between the bones at a joint, so that a row of them bends evenly.
        let own = b.turns[0];
        let (turn, along_it) = if t < 0.5 {
            let there = (way(to) + way((to - 1).max(1))).normalize_or(way(to));
            let turned = a.turns[0].slerp(a.turns[1], 0.5);
            (turned.slerp(own, 2.0 * t), there.lerp(way(to), 2.0 * t))
        } else {
            let there = (way(to) + way((to + 1).min(last))).normalize_or(way(to));
            let turned = b.turns[0].slerp(b.turns[1], 0.5);
            let t = 2.0 * t - 1.0;
            (own.slerp(turned, t), way(to).lerp(there, t))
        };
        let bone = b.rest - a.rest;
        let (t, way) = if b.curve.is_straight() {
            (t, along_it.normalize_or(way(to)))
        } else {
            let t = b.curve.at_share(bone, t);
            (t, (bone + b.curve.slope(t)).normalize_or(way(to)))
        };
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Spot {
            rest: a.rest.lerp(b.rest, t) + b.curve.offset(t),
            way,
            posed: a.posed.lerp(b.posed, t) + b.curve.turned(own).offset(t),
            turn,
            radius: mix(a.radius, b.radius),
            aspect: mix(a.aspect, b.aspect),
        }
    }
}

/// One segment at rest, with its share of the gaps left out.
fn segment(spot: &Spot, long: f32, front: Vec3) -> TaperedCapsule {
    let half = 0.5 * long * (1.0 - GAP);
    let w = spot.aspect.max(0.01).sqrt();
    let (wide, deep) = (spot.radius * w, spot.radius / w);
    if half >= wide.max(deep) {
        // Its round ends reach as far as it is thick.
        let way = spot.way * (half - spot.radius);
        let section = CrossSection::new(spot.aspect, 0.0, 0.0);
        let [from, to] = [spot.rest - way, spot.rest + way];
        let radii = [spot.radius; 2];
        return TaperedCapsule::curved(from, to, radii, [0.0; 2], front, [section; 2]);
    }
    // Wider than it is long, like a vertebra. It lies across the limb.
    let front = crate::capsule::square_front(front, spot.way);
    let across = spot.way.cross(front);
    let radius = (half * deep).sqrt();
    // Never nothing, or it would forget which way it lies.
    let reach = (wide - radius).max(0.01 * radius);
    let section = CrossSection::new(half / deep, 0.0, 0.0);
    let [from, to] = [spot.rest - across * reach, spot.rest + across * reach];
    TaperedCapsule::curved(from, to, [radius; 2], [0.0; 2], front, [section; 2])
}

/// Where each segment starts and ends, from 0 to 1.
fn spans(lengths: &[f32]) -> Vec<[f32; 2]> {
    let whole: f32 = lengths.iter().map(|long| long.max(0.0)).sum();
    let mut at = 0.0;
    let spans = lengths.iter().map(|long| {
        let from = at;
        at += long.max(0.0) / whole.max(1e-9);
        [from, at]
    });
    spans.collect()
}

/// Makes one segment `to` times as long, and takes that from the others. The next ones on both
/// sides give the most. None gets shorter than `least` of what it was, and the whole stays as
/// long as it is.
pub fn resized(lengths: &[f32], which: usize, to: f32, least: f32) -> Vec<f32> {
    let mut now = lengths.to_vec();
    let Some(old) = lengths.get(which).copied() else {
        return now;
    };
    // How much each gives for how far away it is.
    let share = |i: usize| lengths[i] * 0.5_f32.powi(i.abs_diff(which) as i32 - 1);
    let mut need = old * to - old;
    let room = |i: usize| lengths[i] * (1.0 - least);
    let most: f32 = (0..now.len()).filter(|i| *i != which).map(room).sum();
    need = need.clamp(old * (least - 1.0), most);
    now[which] = old + need;
    // Those that have nothing left to give leave it to the rest.
    let mut open: Vec<usize> = (0..now.len()).filter(|i| *i != which).collect();
    while need.abs() > 1e-7 * old && !open.is_empty() {
        let all: f32 = open.iter().map(|i| share(*i)).sum();
        let mut left = 0.0;
        let asked = need / all.max(1e-12);
        open.retain(|i| {
            let wanted = now[*i] - share(*i) * asked;
            let lowest = lengths[*i] * least;
            now[*i] = wanted.max(lowest);
            left += now[*i] - wanted;
            wanted > lowest
        });
        need = left;
    }
    now
}

/// The limb that a joint is on, by its name.
pub(crate) fn limb_of(joint: &str) -> &str {
    joint.split_once('.').map_or(joint, |(limb, _)| limb)
}

/// The names of the segments of a limb, in order.
pub fn segment_name(limb: &str, number: usize) -> Arc<str> {
    format!("{limb}/{number}").into()
}
