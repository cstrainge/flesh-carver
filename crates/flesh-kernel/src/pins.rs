//! Pulls joints while others stay where they are pinned.

use glam::{Quat, Vec3};

use crate::{Armature, JointId, Pose, reach::GLIDES, reach::Pivot};

/// How much more a pin matters than a pull. Only if both cannot be had at once.
pub(crate) const PINNED: f64 = 30.0;
/// How readily the whole body moves, compared with how readily joints turn.
const SHIFTS: f32 = 0.5;

/// What can move so that joints get where they should be.
pub(crate) struct Rig {
    pub pivots: Vec<Pivot>,
    /// Whether the whole body can move too.
    pub floats: bool,
}

/// Where something that moves with a joint should get to, and how much that matters.
#[derive(Clone, Copy)]
pub(crate) struct Goal {
    pub joint: usize,
    /// From the joint, at rest. Nothing for the joint itself.
    pub off: Vec3,
    pub to: Target,
    pub weight: f64,
}

#[derive(Clone, Copy)]
pub(crate) enum Target {
    Place(Vec3),
    /// Where another joint takes a spot. The offset is from that joint, at rest.
    Spot(usize, Vec3),
}

impl Goal {
    pub fn joint(joint: usize, to: Vec3, weight: f64) -> Self {
        Self {
            joint,
            off: Vec3::ZERO,
            to: Target::Place(to),
            weight,
        }
    }

    fn at(&self, frames: &[(Vec3, Quat)]) -> Vec3 {
        spot(frames, self.joint, self.off)
    }

    /// How far it still has to go.
    pub fn missing(&self, frames: &[(Vec3, Quat)]) -> Vec3 {
        let to = match self.to {
            Target::Place(to) => to,
            Target::Spot(joint, off) => spot(frames, joint, off),
        };
        to - self.at(frames)
    }

    fn missed(&self, frames: &[(Vec3, Quat)]) -> f64 {
        let missed = f64::from(self.missing(frames).length()) * self.weight;
        missed * missed
    }
}

fn spot(frames: &[(Vec3, Quat)], joint: usize, off: Vec3) -> Vec3 {
    let (at, turn) = frames[joint];
    at + turn * off
}

/// A move of one pivot, and how far each goal's joint moves along with it.
struct Way {
    /// `None` for the whole body.
    pivot: Option<usize>,
    axis: Vec3,
    slides: Vec<Vec3>,
}

impl Armature {
    /// Pulls several joints at once and keeps the pinned ones where they are, like
    /// [`reach`](Self::reach).
    ///
    /// # Panics
    ///
    /// If a joint belongs to another armature and does not exist here.
    pub fn reach_pinned(&self, pose: &Pose, pulls: &[(JointId, Vec3)], facing: Vec3) -> Pose {
        let mut pose = self.settled(pose);
        let frames = self.frames(&pose);
        let is_pulled = |joint: JointId| pulls.iter().any(|(pulled, _)| *pulled == joint);
        let pins = pose.pins().iter().filter(|pin| !is_pulled(**pin));
        let pins: Vec<Goal> = pins
            .map(|pin| Goal::joint(pin.0, frames[pin.0].0, PINNED))
            .collect();
        let bonds = self.bond_goals();
        let longest = self.longest(&frames);
        let mut follows = false;
        for (joint, to) in pulls {
            if *joint == Self::ROOT {
                follows = true;
                continue;
            }
            let mut pivots = self.pivots(&pose, *joint);
            let moved: Vec<usize> = pivots.iter().map(|pivot| pivot.index).collect();
            let is_moved = |pin: &&Goal| moved.iter().any(|at| self.is_beyond(*at, pin.joint));
            let disturbed: Vec<Goal> = pins.iter().filter(is_moved).copied().collect();
            let is_one_side = |bond: &Goal| {
                let Target::Spot(other, _) = bond.to else {
                    return false;
                };
                let moves = |joint| moved.iter().any(|at| self.is_beyond(*at, joint));
                moves(bond.joint) != moves(other)
            };
            if bonds.iter().any(is_one_side) {
                // Whatever the tied ends take along can hang on more of them.
                for goal in pins.iter().chain(&bonds) {
                    self.add_way_in(&pose, &mut pivots, goal.joint, None);
                    if let Target::Spot(other, _) = goal.to {
                        self.add_way_in(&pose, &mut pivots, other, None);
                    }
                }
                self.leave_trunk(&mut pivots, &bonds, *joint);
                let mut goals = [&pins[..], &bonds].concat();
                goals.push(Goal::joint(joint.0, *to, 1.0));
                let rig = Rig {
                    pivots,
                    floats: false,
                };
                pose = self.meet(pose, &rig, &goals, facing);
            } else if disturbed.is_empty() {
                pose = self.reach_alone(&pose, *joint, *to, facing);
            } else {
                for pin in &disturbed {
                    self.add_way_in(&pose, &mut pivots, pin.joint, None);
                }
                let mut goals = disturbed;
                goals.push(Goal::joint(joint.0, *to, 1.0));
                let rig = Rig {
                    pivots,
                    floats: false,
                };
                pose = self.meet(pose, &rig, &goals, facing);
            }
            let missed = self.frames(&pose)[joint.0].0.distance(*to);
            // A pin on the way in holds the rest of the body.
            let is_held = std::iter::successors(self.parent(joint.0), |at| self.parent(*at))
                .any(|at| pose.is_pinned(JointId(at)));
            follows |= missed > 1e-3 * longest && !is_held;
        }
        if !follows || pins.is_empty() {
            return pose;
        }
        let mut goals = [pins, bonds].concat();
        let mut rig = Rig {
            pivots: Vec::new(),
            floats: true,
        };
        for (joint, to) in pulls {
            goals.push(Goal::joint(joint.0, *to, 1.0));
        }
        for goal in &goals {
            self.add_way_in(&pose, &mut rig.pivots, goal.joint, None);
            if let Target::Spot(other, _) = goal.to {
                self.add_way_in(&pose, &mut rig.pivots, other, None);
            }
        }
        // The body moves as it is, unless that is not enough.
        if pulls.iter().all(|(joint, _)| *joint == Self::ROOT) {
            rig.pivots.retain(|pivot| pivot.index != 0);
        }
        self.meet(pose, &rig, &goals, facing)
    }

    /// Brings joints to where they should be by moving their own limbs only, from where they
    /// branch off. For what stays planted while the body moves.
    ///
    /// # Panics
    ///
    /// If a joint belongs to another armature and does not exist here.
    pub fn plant(&self, pose: &Pose, joints: &[(JointId, Vec3)], facing: Vec3) -> Pose {
        let mut rig = Rig {
            pivots: Vec::new(),
            floats: false,
        };
        let free = self.settled(pose);
        for (joint, _) in joints {
            for pivot in self.pivots(&free, *joint) {
                add(&mut rig.pivots, pivot);
            }
        }
        let goals = joints
            .iter()
            .map(|(joint, to)| Goal::joint(joint.0, *to, PINNED));
        self.meet(free, &rig, &goals.collect::<Vec<_>>(), facing)
    }

    /// Puts the pins beyond a joint back where they were in the pose `before`, after the limb
    /// there was moved. `turns` is whether the joint itself may turn for that.
    pub(crate) fn keep_pins(&self, pose: Pose, before: &Pose, from: JointId, turns: bool) -> Pose {
        let at = self.frames(before);
        let pins = pose.pins().iter().copied();
        let pins: Vec<_> = pins
            .filter(|pin| self.is_beyond(from.0, pin.0))
            .map(|pin| Goal::joint(pin.0, at[pin.0].0, PINNED))
            .collect();
        if pins.is_empty() {
            return pose;
        }
        let mut rig = Rig {
            pivots: Vec::new(),
            floats: false,
        };
        for pin in &pins {
            self.add_way_in(&pose, &mut rig.pivots, pin.joint, Some(from.0));
        }
        rig.pivots.retain(|pivot| turns || pivot.index != from.0);
        self.meet(pose, &rig, &pins, Vec3::Z)
    }

    /// Whether `joint` moves when the one at `at` turns.
    pub(crate) fn is_beyond(&self, at: usize, joint: usize) -> bool {
        std::iter::successors(self.parent(joint), |before| self.parent(*before))
            .any(|before| before == at)
    }

    /// Adds everything that can turn between a joint and the body, up to `last`.
    pub(crate) fn add_way_in(
        &self,
        pose: &Pose,
        pivots: &mut Vec<Pivot>,
        joint: usize,
        last: Option<usize>,
    ) {
        let mut at = joint;
        if let Some(glide) = self.glide_pivot(at) {
            add(pivots, glide);
        }
        while let Some(parent) = self.parent(at).filter(|_| Some(at) != last) {
            for pivot in [self.turn_pivot(pose, parent), self.glide_pivot(parent)] {
                pivot.into_iter().for_each(|pivot| add(pivots, pivot));
            }
            at = parent;
        }
    }

    /// How big the body is, for telling what is a small step.
    pub(crate) fn longest(&self, frames: &[(Vec3, Quat)]) -> f32 {
        let away = frames.iter().map(|(at, _)| at.distance(frames[0].0));
        away.fold(1e-3, f32::max)
    }

    /// Finds a pose that brings every goal's joint where it should be, or as close as it
    /// gets. A straight limb gives no hint which way to fold, so that is tried out.
    pub(crate) fn meet(&self, pose: Pose, rig: &Rig, goals: &[Goal], facing: Vec3) -> Pose {
        let close = 1e-3 * self.longest(&self.frames(&pose));
        let close = f64::from(close * close);
        if let Some(ready) = self.unlocked(&pose, rig) {
            let (pose, cost) = self.approach(ready, rig, goals);
            if cost <= close {
                return pose;
            }
        }
        let (pose, cost) = self.approach(pose, rig, goals);
        if cost <= close {
            return pose;
        }
        let mut best = (pose.clone(), cost);
        for (goes_front, side) in [(true, 1.0), (true, -1.0), (false, 1.0), (false, -1.0)] {
            let mut folded = pose.clone();
            // Each limb folds the other way at every second joint.
            for (i, pivot) in rig.pivots.iter().enumerate() {
                if pivot.ground.is_some() {
                    continue;
                }
                let joint = JointId(pivot.index);
                let axis = if goes_front {
                    let [along, front] = self.limb_beyond(joint);
                    self.frames(&folded)[pivot.index].1 * along.cross(front)
                } else {
                    facing
                };
                let way = if i % 2 == 0 { side } else { -side };
                self.nudge(&mut folded, pivot, axis * way * 0.15);
            }
            let folded = self.approach(folded, rig, goals);
            // Rather the first than one that is no better to speak of.
            if folded.1 < 0.9 * best.1 {
                best = folded;
            }
        }
        best.0
    }

    /// The pose with straight limbs bent a little the way that a knee goes, or the way that
    /// their hinges do, so that they do not give to the side. `None` if none is straight.
    fn unlocked(&self, pose: &Pose, rig: &Rig) -> Option<Pose> {
        const STRAIGHT: f32 = 0.1;
        const BEND: f32 = 0.15;
        if !rig.floats {
            return None;
        }
        let frames = self.frames(pose);
        let mut unlocked = None;
        for pivot in rig.pivots.iter().filter(|pivot| pivot.ground.is_none()) {
            let joint = JointId(pivot.index);
            let before = self.parent(pivot.index).and_then(|before| {
                let mut pivots = rig.pivots.iter();
                pivots.find(|pivot| pivot.index == before && pivot.ground.is_none())
            });
            let (Some(before), true) = (before, self.folds(joint)) else {
                continue;
            };
            let turn = frames[pivot.index].1;
            let [along, front] = self.limb_beyond(joint).map(|way| turn * way);
            let into = (frames[pivot.index].0 - frames[before.index].0).normalize_or_zero();
            if into.angle_between(along) > STRAIGHT {
                continue;
            }
            let axis = match pivot.hinge {
                Some(hinge) => {
                    let closes = hinge.range[1] >= -hinge.range[0];
                    turn * hinge.axis * if closes { 1.0 } else { -1.0 }
                }
                None => front.cross(along),
            };
            let pose = unlocked.get_or_insert_with(|| pose.clone());
            self.nudge(pose, before, -axis * BEND);
            self.nudge(pose, pivot, axis * 2.0 * BEND);
        }
        unlocked
    }

    /// Damped least squares, as for a single joint, but for all goals at once.
    fn approach(&self, mut pose: Pose, rig: &Rig, goals: &[Goal]) -> (Pose, f64) {
        const STEPS: usize = 60;
        const ENOUGH: f64 = 1e-10;
        let cost = |pose: &Pose, goals: &[Goal]| -> f64 {
            let frames = self.frames(pose);
            goals.iter().map(|goal| goal.missed(&frames)).sum()
        };
        let mut best = (pose.clone(), cost(&pose, goals));
        let mut stale = 0;
        for _ in 0..STEPS {
            if best.1 < ENOUGH || stale > 8 {
                break;
            }
            self.step(&mut pose, rig, goals);
            let now = cost(&pose, goals);
            stale = if now < 0.99 * best.1 { 0 } else { stale + 1 };
            if now < best.1 {
                best = (pose.clone(), now);
            }
        }
        // Pins hold exactly, and the pull takes what is left.
        let pins: Vec<Goal> = goals.iter().filter(|g| g.weight > 1.0).copied().collect();
        if pins.len() < goals.len() && !pins.is_empty() {
            let mut pose = best.0.clone();
            let mut least = cost(&pose, &pins);
            for _ in 0..6 {
                if least < ENOUGH {
                    break;
                }
                self.step(&mut pose, rig, &pins);
                let now = cost(&pose, &pins);
                if now < least {
                    least = now;
                    best = (pose.clone(), cost(&pose, goals));
                }
            }
        }
        best
    }

    /// Makes the smallest moves that bring every joint one step closer to its goal.
    fn step(&self, pose: &mut Pose, rig: &Rig, goals: &[Goal]) {
        const ROUNDS: usize = 4;
        const PROBE: f32 = 0.02;
        let frames = self.frames(pose);
        let longest = self.longest(&frames);
        let mut blocked: Vec<Vec<Vec3>> = vec![Vec::new(); rig.pivots.len()];
        let mut turns = Vec::new();
        let mut shift = Vec3::ZERO;
        for _ in 0..=ROUNDS {
            let ways = self.ways(pose, &frames, rig, goals, &blocked, longest);
            let amounts = least_moves(&ways, goals, &frames, longest);
            turns = vec![Vec3::ZERO; rig.pivots.len()];
            shift = Vec3::ZERO;
            for (way, amount) in ways.iter().zip(amounts) {
                match way.pivot {
                    Some(pivot) => turns[pivot] += way.axis * amount,
                    None => shift += way.axis * amount,
                }
            }
            let mut is_blocked = false;
            for ((pivot, turn), blocked) in rig.pivots.iter().zip(&mut turns).zip(&mut blocked) {
                *turn = turn.clamp_length_max(0.5);
                let probe = turn.clamp_length_max(PROBE);
                let lost = match pivot.hinge {
                    Some(hinge) => {
                        let axis = self.outer_turn(pose, &frames, pivot.index) * hinge.axis;
                        let now = hinge.angle(pose.rotation(hinge.joint));
                        let asked = now + probe.dot(axis);
                        axis * (asked - asked.clamp(hinge.range[0], hinge.range[1]))
                    }
                    None => self.lost(pose, &frames, pivot, probe),
                };
                let lost = blocked
                    .iter()
                    .fold(lost, |lost, way| lost.reject_from(*way));
                if lost.length() > 0.05 * probe.length() + 1e-5 {
                    blocked.push(lost.normalize());
                    is_blocked = true;
                }
            }
            if !is_blocked {
                break;
            }
        }
        for (pivot, turn) in rig.pivots.iter().zip(turns) {
            self.nudge(pose, pivot, turn);
        }
        pose.shift(pose.shifted() + shift.clamp_length_max(0.25 * longest));
    }

    /// Every way that the rig can move, except those that are blocked.
    fn ways(
        &self,
        pose: &Pose,
        frames: &[(Vec3, Quat)],
        rig: &Rig,
        goals: &[Goal],
        blocked: &[Vec<Vec3>],
        longest: f32,
    ) -> Vec<Way> {
        let mut ways = Vec::new();
        for (i, (pivot, blocked)) in rig.pivots.iter().zip(blocked).enumerate() {
            let free = |axis: Vec3| {
                blocked
                    .iter()
                    .fold(axis, |axis, way| axis.reject_from(*way))
            };
            let moves = |joint: usize| {
                let is_glide = pivot.ground.is_some() && joint == pivot.index;
                is_glide || self.is_beyond(pivot.index, joint)
            };
            let axes: Vec<Vec3> = match (&pivot.ground, pivot.hinge) {
                (Some(_), _) => vec![Vec3::X, Vec3::Y],
                (None, Some(hinge)) => {
                    vec![self.outer_turn(pose, frames, pivot.index) * hinge.axis]
                }
                (None, None) => Vec3::AXES.to_vec(),
            };
            for axis in axes.into_iter().map(free) {
                if axis.length_squared() < 1e-6 {
                    continue;
                }
                let slide_of = |joint: usize, off: Vec3| {
                    let at = spot(frames, joint, off);
                    match &pivot.ground {
                        _ if !moves(joint) => Vec3::ZERO,
                        Some(ground) => {
                            self.slide(pose, frames, (pivot.index, ground), axis, at) * GLIDES
                        }
                        None => axis.cross(at - frames[pivot.index].0),
                    }
                };
                let slide = |goal: &Goal| {
                    let own = slide_of(goal.joint, goal.off);
                    match goal.to {
                        Target::Place(_) => own,
                        Target::Spot(other, off) => own - slide_of(other, off),
                    }
                };
                ways.push(Way {
                    pivot: Some(i),
                    axis: if pivot.ground.is_some() {
                        axis * GLIDES
                    } else {
                        axis
                    },
                    slides: goals.iter().map(slide).collect(),
                });
            }
        }
        if rig.floats {
            for axis in Vec3::AXES {
                let axis = axis * SHIFTS * longest;
                ways.push(Way {
                    pivot: None,
                    axis,
                    slides: goals
                        .iter()
                        .map(|goal| match goal.to {
                            Target::Place(_) => axis,
                            // Both sides move.
                            Target::Spot(..) => Vec3::ZERO,
                        })
                        .collect(),
                });
            }
        }
        ways
    }
}

/// Adds a pivot, unless it is there already.
fn add(pivots: &mut Vec<Pivot>, pivot: Pivot) {
    let is_same = |other: &Pivot| {
        other.index == pivot.index && other.ground.is_some() == pivot.ground.is_some()
    };
    if !pivots.iter().any(is_same) {
        pivots.push(pivot);
    }
}

/// How much of each way it takes to bring all goals one step closer.
fn least_moves(ways: &[Way], goals: &[Goal], frames: &[(Vec3, Quat)], longest: f32) -> Vec<f32> {
    let count = 3 * goals.len();
    let part = |v: Vec3, i: usize| f64::from(v[i % 3]);
    let row = |way: &Way| -> Vec<f64> {
        let row = (0..count).map(|i| part(way.slides[i / 3], i) * goals[i / 3].weight);
        row.collect()
    };
    let rows: Vec<Vec<f64>> = ways.iter().map(row).collect();
    let mut square = vec![vec![0.0; count]; count];
    for row in &rows {
        for i in (0..count).filter(|i| row[*i] != 0.0) {
            for j in 0..=i {
                square[i][j] += row[i] * row[j];
            }
        }
    }
    let damping = 1e-4 * f64::from(longest * longest);
    for (i, row) in square.iter_mut().enumerate() {
        row[i] += damping;
    }
    let step = |i: usize| {
        let goal = goals[i / 3];
        let step = goal.missing(frames);
        part(step.clamp_length_max(0.25 * longest), i) * goal.weight
    };
    let force = solve(square, (0..count).map(step).collect());
    let amount = |row: &Vec<f64>| row.iter().zip(&force).map(|(a, b)| a * b).sum::<f64>() as f32;
    rows.iter().map(amount).collect()
}

/// Solves a positive definite system, given the lower half of its matrix.
fn solve(mut lower: Vec<Vec<f64>>, mut right: Vec<f64>) -> Vec<f64> {
    let count = right.len();
    for i in 0..count {
        for j in 0..=i {
            let known: f64 = (0..j).map(|k| lower[i][k] * lower[j][k]).sum();
            let rest = lower[i][j] - known;
            lower[i][j] = if i == j {
                rest.max(1e-18).sqrt()
            } else {
                rest / lower[j][j]
            };
        }
    }
    for i in 0..count {
        let known: f64 = (0..i).map(|k| lower[i][k] * right[k]).sum();
        right[i] = (right[i] - known) / lower[i][i];
    }
    for i in (0..count).rev() {
        let known: f64 = (i + 1..count).map(|k| lower[k][i] * right[k]).sum();
        right[i] = (right[i] - known) / lower[i][i];
    }
    right
}
