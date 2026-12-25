use std::{collections::HashSet, error::Error, fmt, sync::Arc};

use glam::{Quat, Vec3};

use crate::{CrossSection, Field, Part, TaperedCapsule, capsule::square_front};

/// A control point: a ball of clay that bones grow out of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Joint {
    pub position: Vec3,
    pub radius: f32,
    /// How broadly the bones that leave this joint melt into the body. Zero is a
    /// hard crease.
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

#[derive(Clone)]
struct Limb {
    name: Arc<str>,
    parent: usize,
    depth: usize,
    joint: Joint,
    bone: Bone,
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
        });
        JointId(self.limbs.len())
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
            .zip(self.frames(pose).into_iter().map(|(position, _)| position))
            .collect()
    }

    /// Reshapes the body at rest so that `joint` ends up at `to` in the given
    /// pose.
    ///
    /// Bones that change direction carry their sections along by the shortest
    /// turn. A long drag should therefore start over from the same armature each
    /// time, or a joint led around in a circle comes back twisted.
    ///
    /// # Panics
    ///
    /// If `joint` belongs to another armature and does not exist here.
    pub fn move_joint(&mut self, pose: &Pose, joint: JointId, to: Vec3, follow: Follow) {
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
        let after: Vec<Vec3> = before
            .iter()
            .zip(shifts)
            .map(|(position, shift)| position + shift.unwrap_or(Vec3::ZERO))
            .collect();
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
            }]));
        }

        let frames = self.frames(pose);
        let mut parts = Vec::with_capacity(self.limbs.len());
        for (index, limb) in (1..).zip(&self.limbs) {
            let (_, stretch) = pose.at(index);
            let (_, parent) = self.joint(limb.parent);
            let (from, turn) = frames[limb.parent];
            let (to, _) = frames[index];

            let thickness = stretch.powf(-0.5 * limb.bone.elasticity);
            let capsule = |from, to, thickness, front| {
                TaperedCapsule::new(
                    from,
                    to,
                    parent.radius * thickness,
                    limb.joint.radius * thickness,
                    front,
                    limb.bone.sections,
                )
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
            let part = Part {
                name: limb.name.clone(),
                rest,
                posed,
                softness: parent.softness,
                detail: None,
            };
            parts.push((limb.depth, part));
        }
        parts.sort_by_key(|(depth, _)| *depth);
        Ok(Field::new(
            parts.into_iter().map(|(_, part)| part).collect(),
        ))
    }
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
