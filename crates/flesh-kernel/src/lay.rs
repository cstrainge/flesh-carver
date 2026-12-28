//! Lays a limb along a line that was drawn for it.

use glam::{Quat, Vec3};

use crate::{Armature, JointId, Pose, Turning};

impl Armature {
    /// The joints of a limb from this one to its end, or to the first pin, without what cannot
    /// turn in between. If several limbs start here, it is the one that points `toward`
    /// somewhere. Where the limb forks further out, it goes on along the longest way.
    pub fn limb_from(&self, pose: &Pose, joint: JointId, toward: Vec3) -> Vec<JointId> {
        let frames = self.frames(pose);
        let count = self.joints_count();
        // How long the body goes on beyond each joint.
        let mut beyond = vec![0.0f32; count];
        for i in (1..count).rev().filter(|i| !self.is_sprout(JointId(*i))) {
            let parent = self.parent(i).unwrap_or(0);
            let bone = frames[i].0.distance(frames[parent].0);
            beyond[parent] = beyond[parent].max(beyond[i] + bone);
        }
        let mut limb = vec![joint];
        let mut at = joint.0;
        loop {
            let next = (at + 1..count)
                .filter(|i| self.parent(*i) == Some(at) && !self.is_sprout(JointId(*i)));
            let next = if at == joint.0 && toward != Vec3::ZERO {
                let way = |i: &usize| {
                    let way = (frames[*i].0 - frames[at].0).normalize_or_zero();
                    way.dot(toward)
                };
                next.max_by(|a, b| way(a).total_cmp(&way(b)))
            } else {
                next.max_by(|a, b| beyond[*a].total_cmp(&beyond[*b]))
            };
            let Some(next) = next else {
                break;
            };
            at = next;
            let joint = JointId(at);
            if self.turn_pivot(pose, at).is_some() || beyond[at] == 0.0 {
                limb.push(joint);
            }
            if pose.is_pinned(joint) {
                break;
            }
        }
        limb
    }

    /// Bends a limb, from its first joint in `limb` on, so that it lies along `line`, which
    /// starts there. What the line is too short for stays bent the way it was. See
    /// [`limb_from`](Self::limb_from).
    ///
    /// # Panics
    ///
    /// If a joint belongs to another armature and does not exist here.
    pub fn lay(&self, pose: &Pose, limb: &[JointId], line: &[Vec3]) -> Pose {
        let before = self.settled(pose);
        let mut pose = before.clone();
        let Some(first) = limb.first() else {
            return pose;
        };
        let frames = self.frames(&pose);
        let spans = limb.windows(2);
        let spans = spans.map(|pair| frames[pair[0].0].0.distance(frames[pair[1].0].0));
        let spots = spots(frames[first.0].0, spans, line);
        for (i, (spot, share)) in spots.iter().enumerate() {
            let [joint, next] = [limb[i], limb[i + 1]];
            if self.turn_pivot(&pose, joint.0).is_none() {
                continue;
            }
            let frames = self.frames(&pose);
            let (from, to) = (frames[joint.0].0, frames[next.0].0);
            let ways = [to, *spot].map(|at| (at - from).try_normalize());
            let [Some(now), Some(wanted)] = ways else {
                continue;
            };
            let turn = Quat::from_rotation_arc(now, wanted);
            // The end of the line only starts to turn a bone that is longer.
            let turn = Quat::IDENTITY.slerp(turn, *share);
            let roll = match spots.get(i + 1) {
                Some((after, _)) if *share >= 1.0 => {
                    self.roll_for(next, turn * frames[next.0].1, wanted, *after - *spot)
                }
                _ => 0.0,
            };
            let turn = Quat::from_axis_angle(wanted, roll) * turn;
            let outer = self.outer_turn(&pose, &frames, joint.0);
            let bend = outer.inverse() * turn * outer * pose.rotation(joint);
            let bend = self.held_in(&pose, joint.0, bend.normalize());
            pose.bend(joint, bend);
        }
        self.keep_pins(pose, &before, *first, true)
    }

    /// How far the bone before a joint has to turn about itself so that the joint can bend
    /// `toward` there. `turn` is how the joint is turned.
    fn roll_for(&self, joint: JointId, turn: Quat, along: Vec3, toward: Vec3) -> f32 {
        let Turning::Hinge { way, range, .. } = self.turning(joint) else {
            return 0.0;
        };
        let side = if range[1] >= -range[0] { 1.0 } else { -1.0 };
        let bends = turn * self.toward(joint, way) * side;
        let [now, wanted] = [bends, toward].map(|way| way.reject_from_normalized(along));
        // Nearly straight on, it does not matter.
        if wanted.length() < 0.05 * toward.length() || now.length() < 1e-3 {
            return 0.0;
        }
        along.dot(now.cross(wanted)).atan2(now.dot(wanted))
    }
}

/// Where the joints of a chain go on a line, each as far from the last as its bone is long.
/// The last one may be past the end of the line, and comes with how much of the bone there
/// was line for.
fn spots(start: Vec3, spans: impl Iterator<Item = f32>, line: &[Vec3]) -> Vec<(Vec3, f32)> {
    let mut spots = Vec::new();
    let mut from = start;
    let mut at = 0;
    let mut last = start;
    'bones: for span in spans {
        while let Some(next) = line.get(at) {
            if next.distance(from) >= span {
                // Between these two it gets far enough away.
                let [mut near, mut far] = [0.0, 1.0];
                for _ in 0..20 {
                    let middle = 0.5 * (near + far);
                    if last.lerp(*next, middle).distance(from) < span {
                        near = middle;
                    } else {
                        far = middle;
                    }
                }
                last = last.lerp(*next, far);
                from = last;
                spots.push((last, 1.0));
                continue 'bones;
            }
            last = *next;
            at += 1;
        }
        let share = last.distance(from) / span;
        if share > 0.05 {
            spots.push((last, share.min(1.0)));
        }
        break;
    }
    spots
}
