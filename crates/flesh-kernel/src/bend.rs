//! Bones that are not straight.
//!
//! A bone can leave the straight line between its two joints and come back to it. It is one
//! bone all the same: it turns as one, and is exported as one. A whole limb can also run
//! through its joints as one smooth curve.

use glam::{Quat, Vec2, Vec3};

use crate::{Armature, JointId, Pose, bones::limb_of, capsule::square_front};

/// The steepest that a bone leaves the straight line, per unit along it.
const STEEPEST: f32 = 1.0;
/// How much closer together two sections may get on the inside of a bend, relative to how far
/// apart they are on the bone. They would cross at 1.
const TIGHTEST: f32 = 0.75;
/// The pieces that a curve is measured in.
const PIECES: usize = 24;

/// How a bone from `start` to `end` leaves the straight line, if it goes these ways at its
/// ends. That is to the side and to the front, per unit along it.
pub fn bow_between(start: Vec3, end: Vec3, front: Vec3, ways: [Vec3; 2]) -> [Vec2; 2] {
    let axis = (end - start).normalize_or(Vec3::Y);
    let front = square_front(front, axis);
    let side = axis.cross(front);
    ways.map(|way| {
        let slope = Vec2::new(way.dot(side), way.dot(front)) / way.dot(axis).max(1e-3);
        slope.clamp_length_max(STEEPEST)
    })
}

/// How a bone leaves the straight line whose middle is this far off it, next to how long it is.
pub fn bow_through(middle: Vec2) -> [Vec2; 2] {
    let slope = (4.0 * middle).clamp_length_max(STEEPEST);
    [slope, -slope]
}

/// The other way around: how far off the straight line the middle is.
pub fn bow_middle([a, b]: [Vec2; 2]) -> Vec2 {
    0.125 * (a - b)
}

/// A bone along its curve, at rest or in a pose.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Curve {
    /// How it leaves the line at each end, for its whole length.
    ways: [Vec3; 2],
}

impl Curve {
    pub(crate) fn is_straight(&self) -> bool {
        self.ways == [Vec3::ZERO; 2]
    }

    /// The same bone turned some way.
    pub(crate) fn turned(&self, turn: Quat) -> Self {
        Self {
            ways: self.ways.map(|way| turn * way),
        }
    }

    /// How far off the straight line it is.
    pub(crate) fn offset(&self, t: f32) -> Vec3 {
        let [a, b] = self.ways;
        let s = 1.0 - t;
        a * (t * s * s) - b * (t * t * s)
    }

    /// Which way it goes there, on top of the straight line.
    pub(crate) fn slope(&self, t: f32) -> Vec3 {
        let [a, b] = self.ways;
        a * ((1.0 - t) * (1.0 - 3.0 * t)) - b * (t * (2.0 - 3.0 * t))
    }

    /// How long it is up to each of some places along a bone that goes this far.
    fn lengths(&self, bone: Vec3) -> [f32; PIECES + 1] {
        let mut lengths = [0.0; PIECES + 1];
        for i in 1..=PIECES {
            let middle = (i as f32 - 0.5) / PIECES as f32;
            lengths[i] = lengths[i - 1] + (bone + self.slope(middle)).length() / PIECES as f32;
        }
        lengths
    }

    pub(crate) fn length(&self, bone: Vec3) -> f32 {
        if self.is_straight() {
            return bone.length();
        }
        self.lengths(bone)[PIECES]
    }

    /// The place that is this share of its length along it.
    pub(crate) fn at_share(&self, bone: Vec3, share: f32) -> f32 {
        if self.is_straight() {
            return share;
        }
        let lengths = self.lengths(bone);
        let goal = share * lengths[PIECES];
        let next = lengths.iter().position(|long| *long >= goal);
        let next = next.unwrap_or(PIECES).max(1);
        let piece = (lengths[next] - lengths[next - 1]).max(1e-12);
        let within = ((goal - lengths[next - 1]) / piece).clamp(0.0, 1.0);
        ((next - 1) as f32 + within) / PIECES as f32
    }
}

impl Armature {
    /// The place `t` of the way along the bone that leads to a joint, at rest.
    ///
    /// # Panics
    ///
    /// If `end` belongs to another armature, or is the root.
    pub fn place_on(&self, end: JointId, t: f32) -> Vec3 {
        let start = self.anchor(end.0);
        let straight = start.lerp(self.joint(end.0).1.position, t);
        if !self.bends(end.0) {
            return straight;
        }
        straight + self.curve_at_rest(end.0).offset(t)
    }

    /// The place `t` of the way from one joint to another at rest: along the bone between
    /// them if there is one, with a muscle in its middle or without, and straight otherwise.
    pub fn place_between(&self, from: JointId, to: JointId, t: f32) -> Vec3 {
        if let Some(place) = self.place_out(from, to, t) {
            return place;
        }
        self.place_out(to, from, 1.0 - t).unwrap_or_else(|| {
            let [from, to] = [from, to].map(|joint| self.joint(joint.0).1.position);
            from.lerp(to, t)
        })
    }

    /// The same, if the bone goes that way.
    fn place_out(&self, from: JointId, to: JointId, t: f32) -> Option<Vec3> {
        let before = self.parent_of(to)?;
        if before == from {
            return Some(self.place_on(to, t));
        }
        if !self.is_belly(before) || self.parent_of(before) != Some(from) {
            return None;
        }
        let [start, end] = [self.anchor(before.0), self.joint(to.0).1.position];
        let bone = end - start;
        let way = self.joint(before.0).1.position - start;
        let split = way.dot(bone) / bone.length_squared().max(1e-12);
        Some(if t < split {
            self.place_on(before, t / split)
        } else {
            self.place_on(to, (t - split) / (1.0 - split).max(1e-6))
        })
    }

    /// Whether anyone gave this bone a curve.
    pub(crate) fn bends(&self, index: usize) -> bool {
        let bone = self.bone_at(index);
        bone.is_curved || bone.bow != [Vec2::ZERO; 2]
    }

    /// Which way the straight line of a bone goes.
    pub(crate) fn bone_way(&self, index: usize) -> Vec3 {
        (self.joint(index).1.position - self.anchor(index)).normalize_or_zero()
    }

    /// Which way a bone goes at its start or at its end. `next` is the bone that it goes over
    /// into there, if there is one: both go the same way at the joint between them, and the bow
    /// of either counts in full.
    pub(crate) fn leaving(&self, index: usize, end: usize, next: Option<usize>) -> Vec3 {
        let own = self.bone_way(index);
        let axis = next.map_or(own, |next| (own + self.bone_way(next)).normalize_or(own));
        let bows =
            self.leaning(index, end) + next.map_or(Vec3::ZERO, |next| self.leaning(next, 1 - end));
        if bows == Vec3::ZERO {
            return axis;
        }
        (axis + bows).normalize_or(axis)
    }

    /// What the bow of a bone adds to its way at one end.
    fn leaning(&self, index: usize, end: usize) -> Vec3 {
        let bone = self.bone_at(index);
        let bow = bone.bow[end];
        if bow == Vec2::ZERO {
            return Vec3::ZERO;
        }
        let axis = self.bone_way(index);
        let front = square_front(bone.front, axis);
        axis.cross(front) * bow.x + front * bow.y
    }

    /// The bones that a curved one goes over into at its start and at its end.
    fn beside(&self, index: usize) -> [Option<usize>; 2] {
        if !self.bone_at(index).is_curved {
            return [None; 2];
        }
        let limb = limb_of(self.name(JointId(index)));
        let is_same = |other: usize| {
            let runs_on = self.bone_at(other).is_curved && !self.is_sprout(JointId(other));
            runs_on && limb_of(self.name(JointId(other))) == limb
        };
        let before = self.parent(index).filter(|before| *before > 0);
        let before = before.filter(|before| is_same(*before));
        let count = self.joints_count();
        let mut after = index + 1..count;
        let after = after.find(|after| self.parent(*after) == Some(index) && is_same(*after));
        [before, after]
    }

    /// How a bone leaves the straight line at each end, once its limb runs smoothly and no
    /// part of it is bent more tightly than it is thick.
    pub(crate) fn curve(&self, index: usize) -> [Vec2; 2] {
        if !self.bends(index) || self.is_sprout(JointId(index)) {
            return [Vec2::ZERO; 2];
        }
        if self.bone_at(index).shaped.is_some() {
            return self.miter(index).slopes;
        }
        let beside = self.beside(index);
        let ways = [0, 1].map(|end| self.leaving(index, end, beside[end]));
        let start = self.anchor(index);
        let end = self.joint(index).1.position;
        let front = self.bone_at(index).front;
        let [a, b] = bow_between(start, end, front, ways);
        let before = self.parent(index).unwrap_or(0);
        let thick = [before, index].map(|joint| self.joint(joint).1.radius);
        let width = thick[0].max(thick[1]) / start.distance(end).max(1e-6);
        let share = (TIGHTEST / (width * a.distance(b)).max(1e-6)).min(1.0);
        [a * share, b * share]
    }

    /// The same in the directions of the world at rest.
    pub(crate) fn curve_at_rest(&self, index: usize) -> Curve {
        let slopes = self.curve(index);
        if slopes == [Vec2::ZERO; 2] {
            return Curve::default();
        }
        let axis = self.bone_way(index);
        let front = square_front(self.bone_at(index).front, axis);
        let side = axis.cross(front);
        let long = self.joint(index).1.position.distance(self.anchor(index));
        Curve {
            ways: slopes.map(|slope| (side * slope.x + front * slope.y) * long),
        }
    }
}

/// A bone in a pose, from the joint it starts at to the one it ends at. A muscle in its middle
/// makes no difference.
#[derive(Clone, Copy, Debug)]
pub struct BentBone {
    /// The middle of its curve.
    pub middle: Vec3,
    /// Halfway between its ends.
    pub straight: Vec3,
    /// To its side and to its front.
    pub ways: [Vec3; 2],
    pub length: f32,
}

impl BentBone {
    /// How far its middle is off the straight line, to the side and to the front, next to how
    /// long it is.
    pub fn bow(&self) -> Vec2 {
        let off = (self.middle - self.straight) / self.length.max(1e-6);
        Vec2::from(self.ways.map(|way| off.dot(way)))
    }
}

impl Armature {
    /// Bones by the joints they end at, in a pose. `None` for the root, for one that is solid,
    /// and for one that only ties its limb to the body.
    pub fn bent_bones(&self, ends: &[JointId], pose: &Pose) -> Vec<Option<BentBone>> {
        let frames = self.frames(pose);
        let wrings = self.wrings(pose);
        let bone = |end: JointId| {
            let start = self.parent_of(end)?;
            if self.is_sprout(end) || self.is_solid(end) {
                return None;
            }
            let belly = Some(start).filter(|start| self.is_belly(*start));
            let first = belly.unwrap_or(end);
            let from = self.anchor(first.0);
            let to = self.joint(end.0).1.position;
            let bone = to - from;
            let host = self.parent(first.0)?;
            let half = self.place_between(JointId(host), end, 0.5);
            let (at, turn) = frames[host];
            let turn = turn * self.wrung_under(first.0, &wrings);
            let posed = |p: Vec3| at + turn * (p - self.joint(host).1.position);
            let axis = bone.normalize_or(Vec3::Y);
            let front = square_front(self.bone_at(end.0).front, axis);
            Some(BentBone {
                middle: posed(half),
                straight: posed(from.midpoint(to)),
                ways: [axis.cross(front), front].map(|way| turn * way),
                length: bone.length(),
            })
        };
        ends.iter().map(|end| bone(*end)).collect()
    }

    /// Bends the bone that ends at a joint so that its middle is this far off the straight
    /// line, to the side and to the front, next to how long it is.
    ///
    /// # Panics
    ///
    /// If `joint` belongs to another armature, or is the root.
    pub fn set_bow(&mut self, joint: JointId, middle: Vec2) {
        self.limb_bone_mut(joint).bow = bow_through(middle);
    }
}
