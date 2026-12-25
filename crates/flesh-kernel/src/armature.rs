use std::{error::Error, fmt};

use glam::Vec3;

use crate::{CrossSection, Field, Part, TaperedCapsule};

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
}

impl Default for Bone {
    fn default() -> Self {
        Self {
            front: Vec3::Z,
            sections: [CrossSection::ROUND; 2],
        }
    }
}

/// Handle to a joint. Only meaningful for the armature that returned it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JointId(usize);

struct Limb {
    parent: usize,
    depth: usize,
    joint: Joint,
    bone: Bone,
}

/// A tree of joints. It starts as a single ball of clay at the root.
pub struct Armature {
    root: Joint,
    /// `limbs[i]` holds joint `i + 1`; joint 0 is the root.
    limbs: Vec<Limb>,
}

impl Armature {
    pub const ROOT: JointId = JointId(0);

    pub fn new(root: Joint) -> Self {
        Self {
            root,
            limbs: Vec::new(),
        }
    }

    /// Drags a new joint out of `parent`.
    ///
    /// # Panics
    ///
    /// If `parent` belongs to another armature and does not exist here.
    pub fn grow(&mut self, parent: JointId, joint: Joint, bone: Bone) -> JointId {
        let depth = match parent.0 {
            0 => 1,
            i => self.limbs[i - 1].depth + 1,
        };
        self.limbs.push(Limb {
            parent: parent.0,
            depth,
            joint,
            bone,
        });
        JointId(self.limbs.len())
    }

    fn joint(&self, index: usize) -> &Joint {
        match index {
            0 => &self.root,
            i => &self.limbs[i - 1].joint,
        }
    }

    /// Turns the armature into a distance field.
    ///
    /// Bones blend from the root outward, whatever order they were grown in, so
    /// a palm is whole before crisp fingers join it.
    pub fn compile(&self) -> Result<Field, ArmatureError> {
        for index in 0..=self.limbs.len() {
            let joint = self.joint(index);
            let fail = |problem| Err(ArmatureError { index, problem });
            if !joint.position.is_finite() {
                return fail("position must be finite");
            }
            if !(joint.radius.is_finite() && joint.radius > 0.0) {
                return fail("radius must be positive");
            }
            if !(joint.softness.is_finite() && joint.softness >= 0.0) {
                return fail("softness must be zero or more");
            }
            if index > 0 {
                let bone = &self.limbs[index - 1].bone;
                if !bone.front.is_finite() {
                    return fail("bone front must be finite");
                }
                if !bone.sections.iter().all(CrossSection::is_valid) {
                    return fail("aspect must be positive, pinch and flatten within 0 to 1");
                }
            }
        }

        if self.limbs.is_empty() {
            return Ok(Field::new(vec![Part {
                capsule: TaperedCapsule::sphere(self.root.position, self.root.radius),
                softness: 0.0,
            }]));
        }
        let mut limbs: Vec<&Limb> = self.limbs.iter().collect();
        limbs.sort_by_key(|limb| limb.depth);
        let parts = limbs
            .into_iter()
            .map(|limb| {
                let parent = self.joint(limb.parent);
                Part {
                    capsule: TaperedCapsule::new(
                        parent.position,
                        limb.joint.position,
                        parent.radius,
                        limb.joint.radius,
                        limb.bone.front,
                        limb.bone.sections,
                    ),
                    softness: parent.softness,
                }
            })
            .collect();
        Ok(Field::new(parts))
    }
}

/// An armature that cannot be turned into flesh.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArmatureError {
    index: usize,
    problem: &'static str,
}

impl fmt::Display for ArmatureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "joint {}: {}", self.index, self.problem)
    }
}

impl Error for ArmatureError {}
