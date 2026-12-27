use glam::{Mat3, Quat, Vec3};

use crate::{Armature, JointId, Pose};

/// A joint that bends one way, like an elbow.
#[derive(Clone, Copy, Debug)]
pub struct Hinge {
    pub joint: JointId,
    /// Unit axis at rest. Positive angles close the joint.
    pub axis: Vec3,
    /// How far it opens and closes from rest, in radians.
    pub range: [f32; 2],
}

impl Hinge {
    /// The angle of a rotation about the hinge's axis.
    pub fn angle(&self, rotation: Quat) -> f32 {
        let half = rotation.xyz().dot(self.axis).atan2(rotation.w);
        // The same rotation can be written with either sign.
        let angle = 2.0 * half;
        angle - std::f32::consts::TAU * (angle / std::f32::consts::TAU).round()
    }
}

/// How the joints of a body turn. A joint that is not mentioned turns freely.
#[derive(Clone, Debug, Default)]
pub struct Joints {
    pub hinges: Vec<Hinge>,
}

/// A joint on the way to the one being pulled.
struct Pivot {
    index: usize,
    hinge: Option<Hinge>,
}

impl Armature {
    /// Turns the limb that `joint` is on so that it gets to `to`, or as close as
    /// the limb can reach. Bones keep their length.
    ///
    /// The limb starts at the last fork before the joint, so a fingertip curls its
    /// finger, a knuckle turns the hand, and a wrist swings the arm.
    ///
    /// `facing` is the way the artist looks. A limb that is perfectly straight
    /// folds in the plane they see.
    ///
    /// # Panics
    ///
    /// If `joint` belongs to another armature and does not exist here.
    pub fn reach(
        &self,
        pose: &Pose,
        joint: JointId,
        to: Vec3,
        joints: &Joints,
        facing: Vec3,
    ) -> Pose {
        let pivots = self.pivots(joint, joints);
        let Some(base) = pivots.last() else {
            return pose.clone();
        };
        // From where the joints are, not from where firm flesh kept them from going.
        let (pose, missed) = self.turn(self.settled(pose), &pivots, joint, to);

        let at = self.joints(&pose);
        let reach = at[joint.0].1.distance(at[base.index].1);
        let wanted = to.distance(at[base.index].1);
        if missed < 1e-3 * reach || wanted >= reach {
            return pose;
        }
        // Pushing on the end of a straight limb gives no hint which way to fold.
        // Fold it both ways a little and keep what works best.
        let mut best = (pose.clone(), missed);
        for side in [1.0, -1.0] {
            let mut folded = pose.clone();
            for (i, pivot) in pivots.iter().enumerate() {
                let way = if i % 2 == 0 { side } else { -side };
                self.nudge(&mut folded, pivot, facing * way * 0.15);
            }
            let folded = self.turn(folded, &pivots, joint, to);
            if folded.1 < best.1 {
                best = folded;
            }
        }
        best.0
    }

    /// The joints that turn when `joint` is pulled, nearest first.
    fn pivots(&self, joint: JointId, joints: &Joints) -> Vec<Pivot> {
        let mut pivots = Vec::new();
        let mut at = joint.0;
        while let Some(parent) = self.parent(at) {
            // A muscle never turns. What sprouts from one does not make it a fork.
            if self.is_belly(JointId(parent)) || self.give_in(parent) == 0.0 {
                at = parent;
                continue;
            }
            if self.children(parent) > 1 && !pivots.is_empty() {
                break;
            }
            pivots.push(Pivot {
                index: parent,
                hinge: joints.hinges.iter().copied().find(|h| h.joint.0 == parent),
            });
            // A limb on the side of the body swings from where it starts.
            if self.children(parent) > 1 || self.is_sprout(JointId(parent)) {
                break;
            }
            at = parent;
        }
        pivots
    }

    /// Damped least squares: every step makes the smallest turns that bring the
    /// joint closer. Returns how far off it ends up.
    fn turn(&self, mut pose: Pose, pivots: &[Pivot], joint: JointId, to: Vec3) -> (Pose, f32) {
        const STEPS: usize = 60;
        let mut best = (pose.clone(), f32::INFINITY);
        for _ in 0..=STEPS {
            let frames = self.frames(&pose);
            let (at, _) = self.flex(&frames)[joint.0];
            let missed = at.distance(to);
            if missed < best.1 {
                best = (pose.clone(), missed);
            }
            let longest = pivots
                .iter()
                .map(|pivot| frames[pivot.index].0.distance(at))
                .fold(0.0, f32::max);
            if missed <= 1e-4 * longest {
                break;
            }
            // Turning is only straight for short steps.
            let step = (to - at).clamp_length_max(0.25 * longest);

            // How the joint moves per turn of each axis, and that times its own
            // transpose.
            let mut axes: Vec<(usize, Vec3, Vec3)> = Vec::new();
            for (i, pivot) in pivots.iter().enumerate() {
                let arm = at - frames[pivot.index].0;
                let mut add = |axis: Vec3| axes.push((i, axis, axis.cross(arm)));
                match pivot.hinge {
                    Some(hinge) => {
                        let axis = self.outer_turn(&frames, pivot.index) * hinge.axis;
                        // A hinge at its stop cannot help push further.
                        let angle = hinge.angle(pose.rotation(hinge.joint));
                        let push = axis.cross(arm).dot(step);
                        let [open, closed] = hinge.range;
                        if (push < 0.0 && angle > open + 1e-4)
                            || (push > 0.0 && angle < closed - 1e-4)
                        {
                            add(axis);
                        }
                    }
                    None => Vec3::AXES.into_iter().for_each(add),
                }
            }
            let mut square = Mat3::from_diagonal(Vec3::splat(1e-4 * longest * longest));
            for (_, _, slide) in &axes {
                square += Mat3::from_cols(*slide * slide.x, *slide * slide.y, *slide * slide.z);
            }
            let force = square.inverse() * step;
            let mut turns = vec![Vec3::ZERO; pivots.len()];
            for (i, axis, slide) in axes {
                turns[i] += axis * slide.dot(force);
            }
            for (pivot, turn) in pivots.iter().zip(turns) {
                self.nudge(&mut pose, pivot, turn.clamp_length_max(0.5));
            }
        }
        best
    }

    /// Turns a pivot about an axis in the world, by the axis's length.
    fn nudge(&self, pose: &mut Pose, pivot: &Pivot, turn: Vec3) {
        let outer = self.outer_turn(&self.frames(pose), pivot.index);
        let turn = outer.inverse() * turn;
        let joint = JointId(pivot.index);
        let now = pose.rotation(joint);
        let next = match pivot.hinge {
            Some(hinge) => {
                let [open, closed] = hinge.range;
                let angle = hinge.angle(now) + turn.dot(hinge.axis);
                Quat::from_axis_angle(hinge.axis, angle.clamp(open, closed))
            }
            None => (Quat::from_scaled_axis(turn) * now).normalize(),
        };
        pose.bend(joint, self.held(pivot.index, next));
    }

    /// How a joint is turned before its own bend.
    fn outer_turn(&self, frames: &[(Vec3, Quat)], index: usize) -> Quat {
        self.parent(index)
            .map_or(Quat::IDENTITY, |parent| frames[parent].1)
    }
}
