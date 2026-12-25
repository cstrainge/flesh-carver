use std::{collections::HashSet, error::Error, fmt, sync::Arc};

use glam::{Quat, Vec3};

use crate::{CrossSection, Field, Part, TaperedCapsule, capsule::square_front};

/// A control point: a ball of clay that bones grow out of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Joint {
    pub position: Vec3,
    pub radius: f32,
    /// How broadly the bones that leave this joint melt into the body. Zero is a
    /// hard crease. The more a joint folds, the less of it applies.
    pub softness: f32,
}

impl Joint {
    pub const fn new(position: Vec3, radius: f32, softness: f32) -> Self {
        Self {
            position,
            radius,
            softness,
        }
    }
}

/// The flesh between a joint and its parent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bone {
    /// Which way the section's front faces.
    pub front: Vec3,
    /// Sections at the parent's end and at the joint's own end.
    pub sections: [CrossSection; 2],
    /// How much the flesh thins when the bone is stretched and thickens when it
    /// is squashed. 0 is rigid, 1 keeps its volume, more exaggerates.
    pub elasticity: f32,
}

impl Default for Bone {
    fn default() -> Self {
        Self {
            front: Vec3::Z,
            sections: [CrossSection::ROUND; 2],
            elasticity: 0.0,
        }
    }
}

/// Handle to a joint. Only meaningful for the armature that returned it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JointId(pub(crate) usize);

/// The bulk of a muscled limb is a muscle on each side of a thinner core. All of
/// these are relative to the limb's radius.
const CORE: f32 = 0.55;
/// How thick the muscle and the one behind it are, and how far from the bone.
const FRONT: [f32; 2] = [0.75, 0.42];
const BACK: [f32; 2] = [0.66, 0.38];
/// How far a muscle rises as it doubles in thickness.
const MUSCLE_RISE: f32 = 0.35;
/// How broadly a muscle melts into its limb, relative to the limb's radius. Low
/// enough to leave a groove around it.
const MUSCLE_SOFTNESS: f32 = 0.15;
/// Softness left in a joint that is folded flat, as a fraction.
const FOLDED_SOFTNESS: f32 = 0.1;

/// Turns a joint partway along a limb into the belly of a muscle.
#[derive(Clone, Copy)]
struct Muscle {
    /// The joint after the belly. The belly rides the line from its parent to here.
    next: usize,
    /// Where the muscle pulls: `next`, or a joint beyond it.
    insertion: usize,
    bulge: f32,
}

#[derive(Clone)]
struct Limb {
    name: Arc<str>,
    parent: usize,
    depth: usize,
    joint: Joint,
    bone: Bone,
    muscle: Option<Muscle>,
}

/// A tree of named joints. It starts as a single ball of clay at the root.
///
/// A bone goes by the name of the joint it leads to.
#[derive(Clone)]
pub struct Armature {
    root_name: Arc<str>,
    root: Joint,
    /// `limbs[i]` holds joint `i + 1`; joint 0 is the root.
    limbs: Vec<Limb>,
}

/// What happens to the joints beyond one that moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Follow {
    /// They come along, so moving a wrist brings the hand.
    Limb,
    /// They stay put, and only the bones that touch the joint change.
    Nothing,
}

/// How an armature's joints are turned and its bones stretched. Starts at rest.
#[derive(Clone, Debug, Default)]
pub struct Pose {
    /// Indexed by joint. Joints past the end are at rest.
    joints: Vec<(Quat, f32)>,
}

impl Pose {
    /// Turns everything beyond `joint` about it. The rotation is relative to rest
    /// and rides along with the joints before it.
    pub fn bend(&mut self, joint: JointId, rotation: Quat) -> &mut Self {
        self.slot(joint).0 = rotation;
        self
    }

    /// Sets the length of the bone leading to `joint`, relative to rest.
    pub fn stretch(&mut self, joint: JointId, factor: f32) -> &mut Self {
        self.slot(joint).1 = factor;
        self
    }

    fn slot(&mut self, joint: JointId) -> &mut (Quat, f32) {
        if self.joints.len() <= joint.0 {
            self.joints.resize(joint.0 + 1, (Quat::IDENTITY, 1.0));
        }
        &mut self.joints[joint.0]
    }

    /// How a joint is turned, relative to rest.
    pub fn rotation(&self, joint: JointId) -> Quat {
        self.at(joint.0).0
    }

    fn at(&self, index: usize) -> (Quat, f32) {
        self.joints
            .get(index)
            .copied()
            .unwrap_or((Quat::IDENTITY, 1.0))
    }
}

impl Armature {
    pub const ROOT: JointId = JointId(0);

    pub fn new(name: impl Into<Arc<str>>, root: Joint) -> Self {
        Self {
            root_name: name.into(),
            root,
            limbs: Vec::new(),
        }
    }

    /// Drags a new joint out of `parent`.
    ///
    /// # Panics
    ///
    /// If `parent` belongs to another armature and does not exist here.
    pub fn grow(
        &mut self,
        parent: JointId,
        name: impl Into<Arc<str>>,
        joint: Joint,
        bone: Bone,
    ) -> JointId {
        let depth = match parent.0 {
            0 => 1,
            i => self.limbs[i - 1].depth + 1,
        };
        self.limbs.push(Limb {
            name: name.into(),
            parent: parent.0,
            depth,
            joint,
            bone,
            muscle: None,
        });
        JointId(self.limbs.len())
    }

    /// Makes `belly` the middle of a muscle that runs from its parent to
    /// `insertion`.
    ///
    /// The belly keeps its place between the joints on either side when one of
    /// them moves. When a pose brings the ends of the muscle closer, the belly
    /// slides toward its parent, thickens, and rises off the bone. The muscle lies
    /// on the side of the limb that the insertion bends toward.
    ///
    /// `bulge` sets how much it thickens: 0 is not at all, 1 keeps its volume,
    /// more exaggerates.
    ///
    /// A pose cannot turn the belly itself, or stretch the bones on either side.
    ///
    /// # Panics
    ///
    /// If `insertion` is not beyond `belly`.
    pub fn add_muscle(&mut self, belly: JointId, insertion: JointId, bulge: f32) {
        let mut next = insertion.0;
        while next > belly.0 && self.limbs[next - 1].parent != belly.0 {
            next = self.limbs[next - 1].parent;
        }
        assert!(
            belly.0 > 0 && next > belly.0,
            "a muscle must end beyond its belly"
        );
        self.limbs[belly.0 - 1].muscle = Some(Muscle {
            next,
            insertion: insertion.0,
            bulge,
        });
    }

    /// Whether a joint is the belly of a muscle, which goes where the muscle pulls
    /// it and never bends.
    pub fn is_belly(&self, joint: JointId) -> bool {
        joint.0 > 0 && self.limbs[joint.0 - 1].muscle.is_some()
    }

    pub fn find(&self, name: &str) -> Option<JointId> {
        if *self.root_name == *name {
            return Some(Self::ROOT);
        }
        let index = self.limbs.iter().position(|limb| *limb.name == *name)?;
        Some(JointId(index + 1))
    }

    /// # Panics
    ///
    /// If `joint` belongs to another armature and does not exist here.
    pub fn name(&self, joint: JointId) -> &str {
        self.joint(joint.0).0
    }

    /// Every joint and where it ends up in a pose. Parents come before the joints
    /// grown from them.
    pub fn joints(&self, pose: &Pose) -> Vec<(JointId, Vec3)> {
        (0..)
            .map(JointId)
            .zip(self.flex(&self.frames(pose)).into_iter().map(|(at, _)| at))
            .collect()
    }

    /// Reshapes the body at rest so that `joint` ends up at `to` in the given
    /// pose.
    ///
    /// The bellies of muscles on either side come along partway.
    ///
    /// Bones that change direction carry their sections along by the shortest
    /// turn. A long drag should therefore start over from the same armature each
    /// time, or a joint led around in a circle comes back twisted.
    ///
    /// # Panics
    ///
    /// If `joint` belongs to another armature and does not exist here.
    pub fn move_joint(&mut self, pose: &Pose, joint: JointId, to: Vec3, follow: Follow) {
        let start = self.clone();
        let frames = self.frames(pose);
        let mut goal = to + frames[joint.0].0 - self.flex(&frames)[joint.0].0;
        // A flexed belly does not travel as far as its place at rest does. See
        // where it lands, and correct. Every other joint lands the first time.
        for _ in 0..24 {
            *self = start.clone();
            self.shift_joint(pose, joint, goal, follow);
            if joint.0 == 0 || self.limbs[joint.0 - 1].muscle.is_none() {
                break;
            }
            let missed = to - self.flex(&self.frames(pose))[joint.0].0;
            if missed.length() < 1e-6 {
                break;
            }
            goal += missed;
        }
    }

    fn shift_joint(&mut self, pose: &Pose, joint: JointId, to: Vec3, follow: Follow) {
        let frames = self.frames(pose);
        let (from, turn) = frames[joint.0];
        let to_rest = |turn: Quat, index: usize| turn.inverse() * (to - from) / pose.at(index).1;
        // How far each joint moves at rest, for those that hang off this one.
        let mut shifts: Vec<Option<Vec3>> = vec![None; frames.len()];
        let shift = self.rest_position(pose, joint, to) - self.joint(joint.0).1.position;
        shifts[joint.0] = Some(shift);
        for (index, limb) in (1..).zip(&self.limbs) {
            if let Some(parent) = shifts[limb.parent] {
                shifts[index] = Some(match follow {
                    // Staying put in a pose can take a move at rest.
                    Follow::Nothing if limb.parent == joint.0 => shift - to_rest(turn, index),
                    _ => parent,
                });
            }
        }

        let before: Vec<Vec3> = (0..frames.len())
            .map(|i| self.joint(i).1.position)
            .collect();
        let mut after: Vec<Vec3> = before
            .iter()
            .zip(shifts)
            .map(|(position, shift)| position + shift.unwrap_or(Vec3::ZERO))
            .collect();
        for (index, limb) in (1..).zip(&self.limbs) {
            if let Some(muscle) = limb.muscle
                && index != joint.0
            {
                let ends = |at: &[Vec3]| [at[limb.parent], at[muscle.next]];
                after[index] = carry(before[index], ends(&before), ends(&after));
            }
        }
        self.root.position = after[0];
        for (index, limb) in (1..).zip(&mut self.limbs) {
            limb.joint.position = after[index];
            let old = before[index] - before[limb.parent];
            let new = after[index] - after[limb.parent];
            if old != new
                && let (Some(old), Some(new)) = (old.try_normalize(), new.try_normalize())
            {
                let front = square_front(limb.bone.front, old);
                limb.bone.front = Quat::from_rotation_arc(old, new) * front;
            }
        }
    }

    /// Where `joint` has to be at rest to end up at `to` in the given pose.
    ///
    /// # Panics
    ///
    /// If `joint` belongs to another armature and does not exist here.
    pub fn rest_position(&self, pose: &Pose, joint: JointId, to: Vec3) -> Vec3 {
        let frames = self.frames(pose);
        let turn = self.parent(joint.0).map_or(Quat::IDENTITY, |i| frames[i].1);
        let stretch = if joint.0 == 0 {
            1.0
        } else {
            pose.at(joint.0).1
        };
        let shift = turn.inverse() * (to - frames[joint.0].0) / stretch;
        self.joint(joint.0).1.position + shift
    }

    pub(crate) fn parent(&self, index: usize) -> Option<usize> {
        Some(self.limbs[index.checked_sub(1)?].parent)
    }

    /// How many bones grow from a joint.
    pub(crate) fn children(&self, index: usize) -> usize {
        self.limbs
            .iter()
            .filter(|limb| limb.parent == index)
            .count()
    }

    /// Where each joint ends up, and how everything beyond it is turned.
    pub(crate) fn frames(&self, pose: &Pose) -> Vec<(Vec3, Quat)> {
        // A parent always comes before the joints grown from it.
        let mut frames = vec![(self.root.position, pose.at(0).0)];
        for (index, limb) in (1..).zip(&self.limbs) {
            let (bend, stretch) = pose.at(index);
            let (_, parent) = self.joint(limb.parent);
            let (from, turn) = frames[limb.parent];
            let bone = limb.joint.position - parent.position;
            frames.push((from + turn * bone * stretch, turn * bend));
        }
        frames
    }

    /// Where each joint ends up once the muscles have pulled, and how much thicker
    /// that makes each muscle.
    pub(crate) fn flex(&self, frames: &[(Vec3, Quat)]) -> Vec<(Vec3, f32)> {
        let mut flexed: Vec<_> = frames.iter().map(|(at, _)| (*at, 1.0)).collect();
        for (index, limb) in (1..).zip(&self.limbs) {
            let Some(muscle) = limb.muscle else {
                continue;
            };
            let at_rest = |i| self.joint(i).1.position;
            let rest = at_rest(muscle.insertion).distance(at_rest(limb.parent));
            let (origin, turn) = frames[limb.parent];
            let [belly, next, insertion] =
                [index, muscle.next, muscle.insertion].map(|i| frames[i].0);
            let bone = next - origin;
            if bone.length_squared() == 0.0 || rest == 0.0 {
                continue;
            }
            let length = (insertion.distance(origin) / rest).clamp(0.5, 2.0);
            let swell = length.powf(-0.5 * muscle.bulge);
            let t = (belly - origin).dot(bone) / bone.length_squared();
            let slide = (t * length).min(t.max(0.9)) - t;
            let lift = turn * self.muscle_side(index, muscle) * limb.joint.radius;
            flexed[index] = (
                belly + bone * slide + lift * MUSCLE_RISE * (swell - 1.0),
                swell,
            );
        }
        flexed
    }

    /// Radii and slopes of the bones that a muscle covers, by joint.
    fn cores(&self) -> Vec<Option<([f32; 2], [f32; 2])>> {
        let mut cores = vec![None; self.limbs.len() + 1];
        for (index, limb) in (1..).zip(&self.limbs) {
            let Some(muscle) = limb.muscle else {
                continue;
            };
            let [from, at, to] = [limb.parent, index, muscle.next].map(|i| self.joint(i).1);
            let thin = at.radius * CORE;
            let slope =
                |a: f32, b: f32, length: f32| if length > 0.0 { (b - a) / length } else { 0.0 };
            let before = slope(from.radius, thin, from.position.distance(at.position));
            let after = slope(thin, to.radius, at.position.distance(to.position));
            // Level at the far ends, to meet the round caps. Level too where the core is thinnest or thickest. Otherwise the harmonic
            // mean, which never overshoots.
            let middle = if before * after > 0.0 {
                2.0 * before * after / (before + after)
            } else {
                0.0
            };
            cores[index] = Some(([from.radius, thin], [0.0, middle]));
            cores[muscle.next] = Some(([thin, to.radius], [middle, 0.0]));
        }
        cores
    }

    /// Which side of the limb a muscle lies on, at rest: the one its insertion
    /// bends toward, or the front of a straight limb.
    fn muscle_side(&self, belly: usize, muscle: Muscle) -> Vec3 {
        let limb = &self.limbs[belly - 1];
        let at = |i| self.joint(i).1.position;
        let origin = at(limb.parent);
        let axis = (at(muscle.next) - origin).normalize_or(Vec3::Y);
        let front = square_front(limb.bone.front, axis);
        let lever = at(muscle.insertion) - at(muscle.next);
        let side = lever.normalize_or_zero().reject_from_normalized(axis);
        // Ease over to the front, so nothing jumps as a limb is pulled straight.
        (side + front * (0.2 - side.length()).max(0.0)).normalize_or(front)
    }

    /// The flesh of a muscle and of the one behind it that works against it, each
    /// from its origin to its belly and on to its far end. They taper into tendons.
    fn muscle_shapes(
        &self,
        belly: usize,
        muscle: Muscle,
        frames: &[(Vec3, Quat)],
        (at, swell): (Vec3, f32),
    ) -> [TaperedCapsule; 4] {
        let limb = &self.limbs[belly - 1];
        let (_, turn) = frames[limb.parent];
        let front = turn * self.muscle_side(belly, muscle);
        let lobe = |side: Vec3, middle: Vec3, radius: f32| {
            let tendon = |joint: usize| {
                let radius = self.joint(joint).1.radius;
                (frames[joint].0 + side * radius * 0.45, radius * 0.4)
            };
            let (from, from_radius) = tendon(limb.parent);
            let (to, to_radius) = tendon(muscle.next);
            let round = [CrossSection::ROUND; 2];
            let half = |a, b, radii| TaperedCapsule::curved(a, b, radii, [0.0; 2], side, round);
            [
                half(from, middle, [from_radius, radius]),
                half(middle, to, [radius, to_radius]),
            ]
        };
        let r = limb.joint.radius;
        let [size, depth] = FRONT;
        let [a, b] = lobe(front, at + front * r * depth, r * size * swell);
        // The one behind stays on the bone, and is long when the other is short.
        let [size, depth] = BACK;
        let [c, d] = lobe(
            -front,
            frames[belly].0 - front * r * depth,
            r * size / swell.sqrt(),
        );
        [a, b, c, d]
    }

    fn joint(&self, index: usize) -> (&Arc<str>, &Joint) {
        match index {
            0 => (&self.root_name, &self.root),
            i => (&self.limbs[i - 1].name, &self.limbs[i - 1].joint),
        }
    }

    fn check(&self, pose: &Pose) -> Result<(), ArmatureError> {
        let mut names = HashSet::new();
        for index in 0..=self.limbs.len() {
            let (name, joint) = self.joint(index);
            let fail = |problem| {
                Err(ArmatureError {
                    joint: name.to_string(),
                    problem,
                })
            };
            if !names.insert(name) {
                return fail("name is used twice");
            }
            if !joint.position.is_finite() {
                return fail("position must be finite");
            }
            if !(joint.radius.is_finite() && joint.radius > 0.0) {
                return fail("radius must be positive");
            }
            if !(joint.softness.is_finite() && joint.softness >= 0.0) {
                return fail("softness must be zero or more");
            }
            let (rotation, stretch) = pose.at(index);
            if !(rotation.is_finite() && rotation.is_normalized()) {
                return fail("pose rotation must have unit length");
            }
            if !(stretch.is_finite() && stretch > 0.0) {
                return fail("pose stretch must be positive");
            }
            if index > 0 {
                let bone = &self.limbs[index - 1].bone;
                if !bone.front.is_finite() {
                    return fail("bone front must be finite");
                }
                if !bone.sections.iter().all(CrossSection::is_valid) {
                    return fail("aspect must be positive, pinch and flatten within 0 to 1");
                }
                if !(bone.elasticity.is_finite() && bone.elasticity >= 0.0) {
                    return fail("elasticity must be zero or more");
                }
            }
            if index > 0
                && let Some(muscle) = self.limbs[index - 1].muscle
            {
                if !(muscle.bulge.is_finite() && muscle.bulge >= 0.0) {
                    return fail("bulge must be zero or more");
                }
                if pose.at(index) != (Quat::IDENTITY, 1.0) || pose.at(muscle.next).1 != 1.0 {
                    return fail("a pose cannot turn a muscle's belly or stretch its bones");
                }
            }
        }
        Ok(())
    }

    /// Turns the armature into a distance field, at rest.
    pub fn compile(&self) -> Result<Field, ArmatureError> {
        self.compile_posed(&Pose::default())
    }

    /// Turns the armature into a distance field in the given pose.
    ///
    /// Bones blend from the root outward, whatever order they were grown in, so
    /// a palm is whole before crisp fingers join it. The order never depends on
    /// the pose.
    pub fn compile_posed(&self, pose: &Pose) -> Result<Field, ArmatureError> {
        self.check(pose)?;
        if self.limbs.is_empty() {
            let ball = TaperedCapsule::sphere(self.root.position, self.root.radius);
            return Ok(Field::new(vec![Part {
                name: self.root_name.clone(),
                rest: ball,
                posed: ball,
                softness: 0.0,
                detail: None,
                is_muscle: false,
            }]));
        }

        let frames = self.frames(pose);
        let cores = self.cores();
        let mut parts = Vec::with_capacity(self.limbs.len());
        for (index, limb) in (1..).zip(&self.limbs) {
            let (_, stretch) = pose.at(index);
            let (_, parent) = self.joint(limb.parent);
            let (from, turn) = frames[limb.parent];
            let (to, _) = frames[index];

            let thickness = stretch.powf(-0.5 * limb.bone.elasticity);
            let sections = limb.bone.sections;
            let capsule = |from: Vec3, to, thickness: f32, front| match cores[index] {
                Some((radii, slopes)) => TaperedCapsule::curved(
                    from,
                    to,
                    radii.map(|r| r * thickness),
                    slopes.map(|m| m * thickness),
                    front,
                    sections,
                ),
                None => TaperedCapsule::new(
                    from,
                    to,
                    parent.radius * thickness,
                    limb.joint.radius * thickness,
                    front,
                    sections,
                ),
            };
            // Settled at rest: a front that runs along the bone picks an arbitrary
            // side, and the pose has to turn that same choice.
            let rest = capsule(parent.position, limb.joint.position, 1.0, limb.bone.front);
            let [_, _, front] = rest.frame();
            let posed = if stretch == 1.0 {
                rest.carried(parent.position, turn, from)
            } else {
                capsule(from, to, thickness, turn * front)
            };
            // Flesh that is folded together creases instead of melting.
            let fold = self.parent(limb.parent).map_or(1.0, |before| {
                let into = (from - frames[before].0).normalize_or_zero();
                let out = (to - from).normalize_or_zero();
                (0.5 + 0.5 * into.dot(out)).clamp(0.0, 1.0)
            });
            let crease = FOLDED_SOFTNESS + (1.0 - FOLDED_SOFTNESS) * fold.powf(1.5);
            let part = Part {
                name: limb.name.clone(),
                rest,
                posed,
                softness: parent.softness * crease,
                detail: None,
                is_muscle: false,
            };
            parts.push((limb.depth, part));
        }
        let at_rest = self.frames(&Pose::default());
        let (relaxed, flexed) = (self.flex(&at_rest), self.flex(&frames));
        for (index, limb) in (1..).zip(&self.limbs) {
            let Some(muscle) = limb.muscle else {
                continue;
            };
            let rest = self.muscle_shapes(index, muscle, &at_rest, relaxed[index]);
            let posed = self.muscle_shapes(index, muscle, &frames, flexed[index]);
            let halves = ["front/origin", "front/end", "back/origin", "back/end"];
            for (half, (rest, posed)) in halves.into_iter().zip(rest.into_iter().zip(posed)) {
                let part = Part {
                    name: format!("{}/{half}", limb.name).into(),
                    rest,
                    posed,
                    softness: limb.joint.radius * MUSCLE_SOFTNESS,
                    detail: None,
                    is_muscle: true,
                };
                // After the limb it lies on, and before whatever comes next.
                parts.push((limb.depth + 1, part));
            }
        }
        parts.sort_by_key(|(depth, _)| *depth);
        Ok(Field::new(
            parts.into_iter().map(|(_, part)| part).collect(),
        ))
    }
}

/// Keeps a point's place beside the line between two ends when the ends move.
fn carry(p: Vec3, [a, b]: [Vec3; 2], [to_a, to_b]: [Vec3; 2]) -> Vec3 {
    let (old, new) = (b - a, to_b - to_a);
    if old == new {
        return p + (to_a - a);
    }
    let (Some(from), Some(to)) = (old.try_normalize(), new.try_normalize()) else {
        return p + (to_a - a).lerp(to_b - b, 0.5);
    };
    let t = (p - a).dot(old) / old.length_squared();
    to_a + new * t + Quat::from_rotation_arc(from, to) * (p - a - old * t)
}

/// An armature that cannot be turned into flesh.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArmatureError {
    joint: String,
    problem: &'static str,
}

impl fmt::Display for ArmatureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "joint {:?}: {}", self.joint, self.problem)
    }
}

impl Error for ArmatureError {}
