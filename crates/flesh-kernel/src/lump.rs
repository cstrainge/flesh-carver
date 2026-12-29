//! Where the flesh of a creature is soft and thick enough to be worth a bone of its own in a
//! game, which has no other way to show how it wobbles.

use glam::Vec3;

use crate::{Armature, JointId, Pose};

/// How thick a limb has to be next to the thickest. Half as thick flesh hangs a quarter as far.
const THICK: f32 = 0.5;
/// How far a lump reaches at least, relative to how thick it is.
const REACH: f32 = 1.5;

/// The flesh around the middle of a bone, which moves as one.
#[derive(Clone, Debug, PartialEq)]
pub struct Lump {
    /// The joint that its bone leads to.
    pub joint: JointId,
    /// Where its middle is at rest.
    pub at: Vec3,
    /// How far from there it goes. Nothing moves with it further out.
    pub reach: f32,
}

impl Armature {
    /// The lumps on this creature, whether it is set to jiggle or not. There is at most one to
    /// a bone. For variants of one creature, ask the original and look its joints up in them,
    /// or some would have lumps that others lack.
    pub fn lumps(&self) -> Vec<Lump> {
        let places = self.joints(&Pose::default());
        let radius = |joint: JointId| self.joint_at_rest(joint).radius;
        let bones = places.iter().filter_map(|(joint, at)| {
            if self.is_belly(*joint) || self.is_secondary(*joint) || self.is_solid(*joint) {
                return None;
            }
            let from = self.bone_start(*joint)?;
            let ends = [places[from.0].1, *at];
            // A thin limb that starts in a thick body is not thick.
            let thick = radius(from).min(radius(*joint));
            Some((*joint, ends, thick))
        });
        let bones: Vec<_> = bones.collect();
        let thickest = bones.iter().map(|(.., thick)| *thick).fold(0.0, f32::max);
        let soft = bones
            .into_iter()
            .filter(|(.., thick)| *thick >= THICK * thickest);
        soft.map(|(joint, [from, to], thick)| Lump {
            joint,
            at: 0.5 * (from + to),
            reach: (REACH * thick).max(0.5 * from.distance(to)),
        })
        .collect()
    }

    /// Where the bone to a joint starts. A muscle on it divides it only in the list.
    pub(crate) fn bone_start(&self, joint: JointId) -> Option<JointId> {
        let mut from = self.parent_of(joint)?;
        while self.is_belly(from) {
            from = self.parent_of(from)?;
        }
        Some(from)
    }
}
