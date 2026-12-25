//! FleshCarver's geometry kernel.
//!
//! An [`Armature`] (joints and the bones between them) compiles into a
//! [`Field`]: a flat list of shaped tapered capsules folded together with a
//! polynomial smooth minimum. The kernel knows nothing about the GPU. The
//! viewport mirrors [`Field`] into a shader, and its tests check that both
//! sides agree.

mod armature;
mod blend;
mod capsule;
mod field;
mod section;

pub use armature::{Armature, ArmatureError, Bone, Joint, JointId};
pub use blend::smooth_min;
pub use capsule::TaperedCapsule;
pub use field::{Field, Part};
pub use glam::Vec3;
pub use section::CrossSection;
