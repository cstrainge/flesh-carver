//! Poses that a body does not take by itself: joints forced past their limits, and bones
//! pulled longer.

use glam::{Quat, Vec3};

use crate::{Armature, JointId, Pose};

/// How short and how long a pose can make a bone.
const STRETCH: [f32; 2] = [0.25, 4.0];

impl Armature {
    /// Turns only the joint before this one, whatever its limits are, so that `joint` goes
    /// toward `to`. If that takes it past them, it is [broken](Pose::is_broken) in the
    /// pose, and its limits wait until it heals.
    ///
    /// # Panics
    ///
    /// If `joint` belongs to another armature and does not exist here.
    pub fn crack(&self, pose: &Pose, joint: JointId, to: Vec3) -> Pose {
        let pose = self.settled(pose);
        let mut before = std::iter::successors(self.parent(joint.0), |at| self.parent(*at));
        let Some(turned) = before.find(|at| self.turn_pivot(&pose, *at).is_some()) else {
            return pose;
        };
        let frames = self.frames(&pose);
        let from = frames[turned].0;
        let ways = [frames[joint.0].0, to].map(|at| (at - from).try_normalize());
        let [Some(now), Some(wanted)] = ways else {
            return pose;
        };
        let outer = self.outer_turn(&pose, &frames, turned);
        let turn = outer.inverse() * Quat::from_rotation_arc(now, wanted) * outer;
        let turned = JointId(turned);
        let bend = (turn * pose.rotation(turned)).normalize();
        let is_past = self.held(turned.0, bend).angle_between(bend) > 1e-3;
        let mut cracked = pose.clone();
        cracked.bend(turned, bend).set_broken(turned, is_past);
        self.keep_pins(cracked, &pose, turned, false)
    }

    /// Makes the limb longer or shorter, all of it alike, so that `joint` gets to `to`. The
    /// limb starts where it does for [`reach`](Self::reach).
    ///
    /// # Panics
    ///
    /// If `joint` belongs to another armature and does not exist here.
    pub fn stretch_to(&self, pose: &Pose, joint: JointId, to: Vec3) -> Pose {
        let pose = self.settled(pose);
        let pivots = self.pivots(&pose, joint);
        let turning = pivots.iter().rfind(|pivot| pivot.ground.is_none());
        let Some(base) = turning.map(|pivot| JointId(pivot.index)) else {
            return pose;
        };
        let frames = self.frames(&pose);
        let from = frames[base.0].0;
        let [now, wanted] = [frames[joint.0].0, to].map(|at| at - from);
        if now.length() < 1e-6 {
            return pose;
        }
        let way_in = std::iter::successors(Some(joint.0), |at| self.parent(*at));
        let bones: Vec<JointId> = way_in
            .take_while(|at| *at != base.0)
            .map(JointId)
            // The way from the middle of the body to its skin is no bone, and horn stays as
            // long as it is.
            .filter(|bone| !self.is_sprout(*bone) && !self.is_solid(*bone))
            .collect();
        let mut stretched = pose.clone();
        // At once if all of them stretch, and otherwise the rest have to make up for it.
        for _ in 0..20 {
            let long = self.frames(&stretched)[joint.0].0.distance(from);
            let factor = wanted.length() / long;
            if !factor.is_finite() || (factor - 1.0).abs() < 1e-5 {
                break;
            }
            // All of them alike, so the first to give out stops the others.
            let factor = bones.iter().fold(factor, |factor, bone| {
                let long = stretched.stretched(*bone);
                factor.clamp(STRETCH[0] / long, STRETCH[1] / long)
            });
            for bone in &bones {
                stretched.stretch(*bone, stretched.stretched(*bone) * factor);
            }
        }
        let now = self.frames(&stretched)[joint.0].0 - from;
        if let (Some(now), Some(wanted)) = (now.try_normalize(), wanted.try_normalize()) {
            let outer = self.outer_turn(&pose, &frames, base.0);
            let turn = outer.inverse() * Quat::from_rotation_arc(now, wanted) * outer;
            let bend = (turn * pose.rotation(base)).normalize();
            stretched.bend(base, self.held_in(&pose, base.0, bend));
        }
        self.keep_pins(stretched, &pose, base, false)
    }
}
