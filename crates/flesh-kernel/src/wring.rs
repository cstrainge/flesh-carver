//! How flesh wrings when what is beyond it is twisted.
//!
//! A hand turns over because the whole forearm does. So the twist of a joint is spread along
//! the bone before it: the flesh at the near end stays, that at the joint goes all the way
//! along, and in between it turns in proportion.
//!
//! An elbow is the other way around. What turns there is the limb beyond it, but where that
//! starts it cannot turn over against the upper arm. So the flesh at its near end stays
//! behind, and catches up along the limb.

use std::f32::consts::PI;

use glam::{Quat, Vec3};

use crate::{Armature, JointId, Pose, Turning};

/// Where a joint is bent double, nothing says how much of that is a twist. Between these
/// cosines of half the bend, it fades.
const DOUBLED: [f32; 2] = [0.1, 0.35];
/// Two bones with a locked joint between them wring as one if they point the same way, with
/// at least this cosine between them.
const STRAIGHT: f32 = 0.85;

/// How much of a turn is about an axis, from half a circle back to half a circle ahead.
pub(crate) fn twist_about(turn: Quat, axis: Vec3) -> f32 {
    let along = turn.xyz().dot(axis);
    // Of a turn by almost half a circle to the side, nothing says how much is about it.
    match along.hypot(turn.w) {
        size if size > 1e-3 => {
            let half = along.atan2(turn.w);
            2.0 * (half - PI * (half / PI).round())
        }
        _ => 0.0,
    }
}

impl Armature {
    /// Changes how much of a joint's twist wrings the limb before it. See
    /// [`Joint::wring`](crate::Joint::wring).
    ///
    /// # Panics
    ///
    /// If `joint` belongs to another armature and does not exist here.
    pub fn set_wring(&mut self, joint: JointId, wring: f32) {
        self.joint_mut(joint).wring = wring;
    }

    /// Whether there is flesh before a joint that its twist can wring.
    pub fn can_wring(&self, joint: JointId) -> bool {
        // An elbow does not turn over. What is twisted there is the limb beyond it.
        let stays = match self.turning(joint) {
            Turning::Hinge { twist, follows, .. } => twist == [0.0; 2] || !follows,
            Turning::Cone { twist, .. } => twist == [0.0; 2],
            Turning::Free | Turning::Locked => false,
        };
        joint.0 > 0 && !stays && !self.is_belly(joint) && self.is_soft(joint.0)
    }

    /// Whether a joint's twist wrings the limb beyond it and not the one before, like that of
    /// an elbow.
    pub fn wrings_beyond(&self, joint: JointId) -> bool {
        let turns_beyond = matches!(
            self.turning(joint),
            Turning::Hinge { twist, follows: false, .. } if twist != [0.0; 2]
        );
        turns_beyond && self.is_soft(joint.0) && self.soft_after(joint.0).next().is_some()
    }

    /// The bones of flesh that go on from a joint.
    fn soft_after(&self, joint: usize) -> impl Iterator<Item = usize> + '_ {
        let after =
            (joint + 1..self.joints_count()).filter(move |b| self.parent(*b) == Some(joint));
        after.filter(|bone| self.is_soft(*bone))
    }

    /// The pieces that wring as one bone from the start of one to its far end.
    fn bones_after(&self, first: usize) -> Vec<usize> {
        let mut bones = vec![first];
        while let Some(&bone) = bones.last()
            && let Some(next) = self.soft_after(bone).next()
            && self.go_as_one(bone, next)
        {
            bones.push(next);
        }
        bones
    }

    /// Whether a bone and one that goes on from it wring as one.
    fn go_as_one(&self, before: usize, bone: usize) -> bool {
        // The belly of a muscle divides a bone only in the list.
        self.is_belly(JointId(before))
            || self.turning(JointId(before)) == Turning::Locked
                && self.is_soft(before)
                && self.children(before) == 1
                && self.way_of(before).dot(self.way_of(bone)) > STRAIGHT
    }

    /// Leaves the flesh behind where a limb starts whose joint twists all of it, and lets it
    /// catch up along the limb.
    fn wring_beyond(&self, pose: &Pose, joint: usize, wrings: &mut [[f32; 2]]) {
        let bend = pose.rotation(JointId(joint));
        let share = self.joint_at_rest(JointId(joint)).wring;
        if bend == Quat::IDENTITY || share == 0.0 || !self.wrings_beyond(JointId(joint)) {
            return;
        }
        let Some(([along, _], _)) = self.hinge_plane(JointId(joint)) else {
            return;
        };
        let bend = self.held_in(pose, joint, bend);
        let turn = Quat::from_axis_angle(along, self.twist(JointId(joint), bend));
        for first in self.soft_after(joint) {
            let all = share * twist_about(turn, self.way_of(first));
            let bones = self.bones_after(first);
            let whole: f32 = bones.iter().map(|bone| self.length_of(*bone)).sum();
            let mut done = 0.0;
            for bone in bones {
                let behind = |at: f32| all * (at / whole.max(1e-6) - 1.0).clamp(-1.0, 0.0);
                wrings[bone][0] += behind(done);
                done += self.length_of(bone);
                wrings[bone][1] += behind(done);
            }
        }
    }

    /// How long a bone is at rest.
    fn length_of(&self, bone: usize) -> f32 {
        let end = self.joint_at_rest(JointId(bone)).position;
        end.distance(self.anchor(bone))
    }

    /// The bones that a twist of this joint wrings, from the joint back, and where they
    /// start. None if nothing wrings them.
    pub fn wrung_before(&self, joint: JointId) -> Option<(Vec<JointId>, Vec3)> {
        if self.joint_at_rest(joint).wring == 0.0 || !self.can_wring(joint) {
            return None;
        }
        let bones = self.bones_before(joint.0);
        let start = self.anchor(*bones.last()?);
        Some((bones.into_iter().map(JointId).collect(), start))
    }

    /// Whether a bone is flesh with a length, and not a solid piece, a head or the stub that
    /// a limb starts with.
    fn is_soft(&self, bone: usize) -> bool {
        let name = self.name(JointId(bone));
        self.sprout_at(bone).is_none()
            && !self.is_solid(JointId(bone))
            && !self.heads().iter().any(|head| *head.home == *name)
    }

    /// How far a joint twists the end of the bone before it in a pose.
    fn wrung_by(&self, pose: &Pose, joint: usize) -> f32 {
        let bend = pose.rotation(JointId(joint));
        let share = self.joint_at_rest(JointId(joint)).wring;
        if bend == Quat::IDENTITY || share == 0.0 || !self.can_wring(JointId(joint)) {
            return 0.0;
        }
        let bend = self.held_in(pose, joint, bend);
        let axis = self.way_of(self.bones_before(joint)[0]);
        if let Some(([along, _], _)) = self.hinge_plane(JointId(joint)) {
            let turn = Quat::from_axis_angle(along, self.twist(JointId(joint), bend));
            return share * twist_about(turn, axis);
        }
        let [none, all] = DOUBLED;
        let sure = bend.xyz().dot(axis).hypot(bend.w);
        let sure = ((sure - none) / (all - none)).clamp(0.0, 1.0);
        share * twist_about(bend, axis) * sure * sure * (3.0 - 2.0 * sure)
    }

    /// Which way a bone points at rest.
    fn way_of(&self, bone: usize) -> Vec3 {
        let end = self.joint_at_rest(JointId(bone)).position;
        (end - self.anchor(bone)).normalize_or(Vec3::Y)
    }

    /// The pieces that wring as one bone up to a joint, from there back.
    fn bones_before(&self, joint: usize) -> Vec<usize> {
        let mut bones = vec![joint];
        while let Some(&bone) = bones.last()
            && let Some(before) = self.parent(bone).filter(|before| *before > 0)
        {
            if !self.go_as_one(before, bone) {
                break;
            }
            bones.push(before);
        }
        bones
    }

    /// How far the flesh of each bone is turned about it by the twists of a pose, at its
    /// start and at its end.
    pub(crate) fn wrings(&self, pose: &Pose) -> Vec<[f32; 2]> {
        let mut wrings = vec![[0.0; 2]; self.joints_count()];
        for joint in 1..self.joints_count() {
            self.wring_beyond(pose, joint, &mut wrings);
            let all = self.wrung_by(pose, joint);
            if all == 0.0 {
                continue;
            }
            let bones = self.bones_before(joint);
            let whole: f32 = bones.iter().map(|bone| self.length_of(*bone)).sum();
            let mut left = whole;
            for bone in bones {
                let end = left;
                left -= self.length_of(bone);
                let there = |at: f32| all * (at / whole.max(1e-6)).clamp(0.0, 1.0);
                let [from, to] = &mut wrings[bone];
                *from += there(left);
                *to += there(end);
            }
        }
        wrings
    }

    /// The turn that wringing adds, in the frame of the bone, `t` from 0 to 1 along it.
    pub(crate) fn wrung_at(&self, bone: usize, [from, to]: [f32; 2], t: f32) -> Quat {
        let angle = from + (to - from) * t.clamp(0.0, 1.0);
        if angle == 0.0 {
            return Quat::IDENTITY;
        }
        Quat::from_axis_angle(self.way_of(bone), angle)
    }

    /// The same as [`wrings`](Self::wrings) if any limb sits on a bone, or else nothing.
    pub(crate) fn wrings_under(&self, pose: &Pose) -> Vec<[f32; 2]> {
        let mut limbs = 1..self.joints_count();
        match limbs.any(|limb| self.sprout_at(limb).is_some_and(|s| s.next.is_some())) {
            true => self.wrings(pose),
            false => Vec::new(),
        }
    }

    /// What a limb that sprouts from the side of a bone is turned by, because the bone is
    /// wrung there.
    pub(crate) fn wrung_under(&self, limb: usize, wrings: &[[f32; 2]]) -> Quat {
        let host = self.sprout_at(limb).and_then(|s| Some((s.next?, s.t)));
        host.map_or(Quat::IDENTITY, |(host, t)| {
            let wring = wrings.get(host).copied().unwrap_or_default();
            self.wrung_at(host, wring, t)
        })
    }
}
