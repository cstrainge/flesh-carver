use glam::{Mat3, Quat, Vec2, Vec3};

use crate::{Armature, Hinge, JointId, Pose, Turning, glide::Ground};

/// A joint on the way to the one being pulled.
pub(crate) struct Pivot {
    pub index: usize,
    pub hinge: Option<Hinge>,
    /// What the limb glides over, if this is about that and not about how the joint turns.
    /// Its turns then count along the bone beneath, relative to how thick the body is, and
    /// around it.
    pub ground: Option<Ground>,
}

/// How readily a limb glides, compared with how readily its joints turn.
pub(crate) const GLIDES: f32 = 0.6;

impl Armature {
    /// Turns the limb that `joint` is on so that it gets to `to`, or as close as
    /// the limb can reach. Bones keep their length.
    ///
    /// The limb starts at the last fork before the joint, so a fingertip curls its
    /// finger, a knuckle turns the hand, and a wrist swings the arm. A joint that is
    /// [locked](crate::Turning::Locked) passes the pull on to the one before it.
    ///
    /// [Pinned](Pose::set_pin) joints stay where they are. What is between them and the
    /// limb bends to make up for it, and if the limb is too short, the whole body follows.
    ///
    /// `facing` is the way the artist looks. A limb that is perfectly straight
    /// folds in the plane they see.
    ///
    /// # Panics
    ///
    /// If `joint` belongs to another armature and does not exist here.
    pub fn reach(&self, pose: &Pose, joint: JointId, to: Vec3, facing: Vec3) -> Pose {
        if pose.pins().iter().any(|pin| *pin != joint) || !self.bonds().is_empty() {
            return self.reach_pinned(pose, &[(joint, to)], facing);
        }
        self.reach_alone(pose, joint, to, facing)
    }

    /// The same, where no pin is in the way.
    pub(crate) fn reach_alone(&self, pose: &Pose, joint: JointId, to: Vec3, facing: Vec3) -> Pose {
        self.reach_with(pose, &self.pivots(pose, joint), joint, to, facing)
    }

    fn reach_with(
        &self,
        pose: &Pose,
        pivots: &[Pivot],
        joint: JointId,
        to: Vec3,
        facing: Vec3,
    ) -> Pose {
        let Some(base) = pivots.last() else {
            return pose.clone();
        };
        // From where the joints are, not from where firm flesh kept them from going.
        let (pose, missed) = self.turn(self.settled(pose), pivots, joint, to);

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
            let turning = pivots.iter().filter(|pivot| pivot.ground.is_none());
            for (i, pivot) in turning.enumerate() {
                let way = if i % 2 == 0 { side } else { -side };
                self.nudge(&mut folded, pivot, facing * way * 0.15);
            }
            let folded = self.turn(folded, pivots, joint, to);
            if folded.1 < best.1 {
                best = folded;
            }
        }
        best.0
    }

    /// How a joint is turned in a pose before its own bend.
    pub fn turn_before(&self, pose: &Pose, joint: JointId) -> Quat {
        self.outer_turn(pose, &self.frames(pose), joint.0)
    }

    /// Whether pulling on a joint can turn anything. Not if all before it is locked.
    pub fn can_reach(&self, joint: JointId) -> bool {
        !self.pivots(&Pose::default(), joint).is_empty()
    }

    /// The joint that `joint` swings around, the nearest one before it that turns. `None`
    /// if there is none, and for the start of a limb that glides.
    pub fn swings_from(&self, pose: &Pose, joint: JointId) -> Option<JointId> {
        let pivots = self.pivots(pose, joint);
        let first = pivots.first().filter(|pivot| pivot.ground.is_none())?;
        Some(JointId(first.index))
    }

    /// Like [`reach`](Self::reach), but turns only the joint that `joint`
    /// [swings from](Self::swings_from). So a hand turns and its arm stays. Pins don't matter.
    pub fn swing(&self, pose: &Pose, joint: JointId, to: Vec3, facing: Vec3) -> Pose {
        let mut pivots = self.pivots(pose, joint);
        pivots.truncate(1);
        self.reach_with(pose, &pivots, joint, to, facing)
    }

    /// The joints that turn when `joint` is pulled, nearest first, and the limb that glides.
    pub(crate) fn pivots(&self, pose: &Pose, joint: JointId) -> Vec<Pivot> {
        let glide = |index: usize| self.glide_pivot(index);
        // The start of a limb that glides only does that.
        if let Some(glide) = glide(joint.0) {
            return vec![glide];
        }
        let mut pivots = Vec::new();
        let mut at = joint.0;
        while let Some(parent) = self.parent(at) {
            if pose.is_pinned(JointId(parent)) {
                pivots.extend(self.turn_pivot(pose, parent));
                break;
            }
            // A muscle never turns, and neither does what is locked or solid. What sprouts
            // from one does not make it a fork.
            if self.turn_pivot(pose, parent).is_none() {
                // The limb still ends where it leaves the body.
                let is_end = self.children(parent) > 1 || self.is_sprout(JointId(parent));
                if is_end && !pivots.is_empty() {
                    break;
                }
                at = parent;
                continue;
            }
            if self.children(parent) > 1 && !pivots.is_empty() {
                break;
            }
            pivots.extend(self.turn_pivot(pose, parent));
            pivots.extend(glide(parent));
            // A limb on the side of the body swings from where it starts.
            if self.children(parent) > 1 || self.is_sprout(JointId(parent)) {
                break;
            }
            at = parent;
        }
        pivots
    }

    /// A joint that turns. `None` for a muscle and for what is locked or solid.
    pub(crate) fn turn_pivot(&self, pose: &Pose, index: usize) -> Option<Pivot> {
        let joint = JointId(index);
        let is_stiff = self.is_locked(joint) || self.give_in(index) == 0.0;
        if self.is_belly(joint) || is_stiff {
            return None;
        }
        let hinge = self.strict_hinge(joint);
        Some(Pivot {
            index,
            hinge: hinge.filter(|_| !pose.is_broken(joint)),
            ground: None,
        })
    }

    /// The start of a limb that glides.
    pub(crate) fn glide_pivot(&self, index: usize) -> Option<Pivot> {
        let ground = self.glides(JointId(index)).then(|| self.ground(index))?;
        Some(Pivot {
            index,
            hinge: None,
            ground: Some(ground?),
        })
    }

    /// Damped least squares: every step makes the smallest turns that bring the
    /// joint closer. Returns how far off it ends up.
    fn turn(&self, mut pose: Pose, pivots: &[Pivot], joint: JointId, to: Vec3) -> (Pose, f32) {
        const STEPS: usize = 60;
        const ROUNDS: usize = 4;
        const PROBE: f32 = 0.02;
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
                .map(|pivot| match &pivot.ground {
                    Some(ground) => ground.radius,
                    None => frames[pivot.index].0.distance(at),
                })
                .fold(0.0, f32::max);
            if missed <= 1e-4 * longest {
                break;
            }
            // Turning is only straight for short steps.
            let step = (to - at).clamp_length_max(0.25 * longest);

            // What one joint may not do, the others have to make up for. So see which way
            // each is blocked, and ask again without that.
            let mut blocked: Vec<Vec<Vec3>> = vec![Vec::new(); pivots.len()];
            let mut turns;
            let mut round = 0;
            loop {
                turns = self.turns_toward(&pose, &frames, pivots, &blocked, [at, step], longest);
                let mut is_blocked = false;
                for ((pivot, turn), blocked) in pivots.iter().zip(&turns).zip(&mut blocked) {
                    // Only the start of it, because an edge that curves away blocks nothing.
                    let turn = turn.clamp_length_max(PROBE);
                    let lost = self.lost(&pose, &frames, pivot, turn);
                    let lost = blocked
                        .iter()
                        .fold(lost, |lost, way| lost.reject_from(*way));
                    if lost.length() > 0.05 * turn.length() + 1e-5 {
                        blocked.push(lost.normalize());
                        is_blocked = true;
                    }
                }
                round += 1;
                if !is_blocked || round > ROUNDS {
                    break;
                }
            }
            for (pivot, turn) in pivots.iter().zip(turns) {
                self.nudge(&mut pose, pivot, turn);
            }
        }
        self.settle_at_limits(best, pivots, joint, to)
    }

    /// Small steps can get stuck in the corner of two limits. So let every joint in turn aim
    /// straight for the goal, and keep what its limits leave of that if it gets closer.
    fn settle_at_limits(
        &self,
        (mut pose, mut missed): (Pose, f32),
        pivots: &[Pivot],
        joint: JointId,
        to: Vec3,
    ) -> (Pose, f32) {
        const PASSES: usize = 8;
        let is_limited = |pivot: &Pivot| {
            pivot.ground.is_some()
                || pivot.hinge.is_none() && self.turning(JointId(pivot.index)) != Turning::Free
        };
        if !pivots.iter().any(is_limited) {
            return (pose, missed);
        }
        for _ in 0..PASSES {
            let before = missed;
            for pivot in pivots.iter().filter(|pivot| pivot.ground.is_none()) {
                let frames = self.frames(&pose);
                let from = frames[pivot.index].0;
                let now = (self.flex(&frames)[joint.0].0 - from).try_normalize();
                let Some((now, goal)) = now.zip((to - from).try_normalize()) else {
                    continue;
                };
                let mut aimed = pose.clone();
                let turn = Quat::from_rotation_arc(now, goal).to_scaled_axis();
                self.nudge(&mut aimed, pivot, turn);
                let off = self.flex(&self.frames(&aimed))[joint.0].0.distance(to);
                if off < missed {
                    (pose, missed) = (aimed, off);
                }
            }
            if missed > 0.999 * before {
                break;
            }
        }
        (pose, missed)
    }

    /// The smallest turns that take the joint at `at` one step further, in the world. No
    /// pivot turns in the ways that it is `blocked`.
    fn turns_toward(
        &self,
        pose: &Pose,
        frames: &[(Vec3, Quat)],
        pivots: &[Pivot],
        blocked: &[Vec<Vec3>],
        [at, step]: [Vec3; 2],
        longest: f32,
    ) -> Vec<Vec3> {
        // How the joint moves per turn of each axis, and that times its own transpose.
        let mut axes: Vec<(usize, Vec3, Vec3)> = Vec::new();
        for (i, (pivot, blocked)) in pivots.iter().zip(blocked).enumerate() {
            let arm = at - frames[pivot.index].0;
            if let Some(ground) = &pivot.ground {
                for way in [Vec3::X, Vec3::Y] {
                    let way = blocked
                        .iter()
                        .fold(way, |way, block| way.reject_from(*block));
                    let slide = self.slide(pose, frames, (pivot.index, ground), way, at);
                    axes.push((i, way * GLIDES, slide * GLIDES));
                }
                continue;
            }
            let mut add = |axis: Vec3| axes.push((i, axis, axis.cross(arm)));
            match pivot.hinge {
                Some(hinge) => {
                    let axis = self.outer_turn(pose, frames, pivot.index) * hinge.axis;
                    // A hinge at its stop cannot help push further.
                    let angle = hinge.angle(pose.rotation(hinge.joint));
                    let push = axis.cross(arm).dot(step);
                    let [open, closed] = hinge.range;
                    if (push < 0.0 && angle > open + 1e-4) || (push > 0.0 && angle < closed - 1e-4)
                    {
                        add(axis);
                    }
                }
                None => {
                    for axis in Vec3::AXES {
                        add(blocked
                            .iter()
                            .fold(axis, |axis, way| axis.reject_from(*way)));
                    }
                }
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
        turns
            .iter()
            .map(|turn| turn.clamp_length_max(0.5))
            .collect()
    }

    /// How a place on a limb moves as the limb glides one way.
    pub(crate) fn slide(
        &self,
        pose: &Pose,
        frames: &[(Vec3, Quat)],
        (limb, ground): (usize, &Ground),
        way: Vec3,
        at: Vec3,
    ) -> Vec3 {
        // Only limbs that sprout from something glide.
        let parent = self.parent(limb).unwrap_or(0);
        let (from, turn) = frames[parent];
        let turn = turn * self.wrung_under(limb, &self.wrings_under(pose));
        let middle = ground.middle(pose.glided(JointId(limb)));
        let middle = from + turn * (middle - self.joint_at_rest(JointId(parent)).position);
        let along = turn * ground.axis;
        along * way.x * ground.radius + along.cross(at - middle) * way.y
    }

    /// How much of a turn in the world the limits of a pivot take away.
    pub(crate) fn lost(
        &self,
        pose: &Pose,
        frames: &[(Vec3, Quat)],
        pivot: &Pivot,
        turn: Vec3,
    ) -> Vec3 {
        let joint = JointId(pivot.index);
        if let Some(ground) = &pivot.ground {
            let asked = pose.glided(joint) + turn.truncate() * ground.radius;
            let lost = asked - self.glide_held(pivot.index, asked);
            return (lost / ground.radius).extend(0.0);
        }
        let is_free = self.turning(joint) == Turning::Free || pose.is_broken(joint);
        if pivot.hinge.is_some() || is_free {
            return Vec3::ZERO;
        }
        let outer = self.outer_turn(pose, frames, pivot.index);
        let now = pose.rotation(joint);
        let asked = Quat::from_scaled_axis(outer.inverse() * turn) * now;
        let given = self.limited(joint, asked.normalize());
        let lost = (asked * given.inverse()).normalize();
        // Not the long way around.
        let lost = if lost.w < 0.0 { -lost } else { lost };
        outer * lost.to_scaled_axis()
    }

    /// Turns a pivot about an axis in the world, by the axis's length.
    pub(crate) fn nudge(&self, pose: &mut Pose, pivot: &Pivot, turn: Vec3) {
        if let Some(ground) = &pivot.ground {
            let joint = JointId(pivot.index);
            let by: Vec2 = pose.glided(joint) + turn.truncate() * ground.radius;
            pose.glide(joint, self.glide_held(pivot.index, by));
            return;
        }
        let outer = self.outer_turn(pose, &self.frames(pose), pivot.index);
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
        let next = self.held_in(pose, pivot.index, next);
        pose.bend(joint, next);
    }

    /// How a joint is turned before its own bend.
    pub(crate) fn outer_turn(&self, pose: &Pose, frames: &[(Vec3, Quat)], index: usize) -> Quat {
        let parent = self.parent(index);
        let turn = parent.map_or(Quat::IDENTITY, |parent| frames[parent].1);
        let turn = match self.sprout_at(index) {
            Some(_) => turn * self.wrung_under(index, &self.wrings_under(pose)),
            None => turn,
        };
        // A limb leans with the skin that it glides over.
        let glided = self.glided(index, pose);
        glided.map_or(turn, |glided| turn * glided.tilt)
    }
}
