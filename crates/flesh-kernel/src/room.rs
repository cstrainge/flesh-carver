//! How far a joint can turn before its flesh has no more room, from the shape of the limb.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

use crate::{Armature, JointId, Turning};

/// How much of the shorter bone the flesh in the crook of a joint may take up, as a share
/// of its length. With more than that the joint would swallow the next one.
const CROOK: f32 = 1.0;
/// No joint of flesh folds further than this. An elbow stops here too.
const FOLDED: f32 = 140.0 / 180.0 * std::f32::consts::PI;
/// How deep a limb may press into the body that it grows out of, in its own thickness.
const PRESS: f32 = 0.5;
/// How far a joint twists. Less than this would keep a twist from winding up the limb.
const TWIST: f32 = FRAC_PI_4;

impl Armature {
    /// Limits for a joint that come from the shape of its limb: a short and thick piece
    /// hardly bends, a long and thin one bends far, and a limb on the side of the body does
    /// not go down into it. `None` where nothing turns.
    ///
    /// The cone is around the way in which the limb would go on straight, so one that is
    /// bent at rest has more room back than further in.
    pub fn roomy(&self, joint: JointId) -> Option<Turning> {
        if joint == Self::ROOT || !self.turns(joint) {
            return None;
        }
        let at = |i: usize| self.joint_at_rest(JointId(i)).position;
        let here = at(joint.0);
        let radius = self.joint_at_rest(joint).radius.max(1e-6);
        // The bones that turn. What only grows on the side of the joint comes along anyway.
        let beyond = self.ends_beyond(joint.0).map(|end| at(end).distance(here));
        let beyond = beyond.reduce(f32::min)?;
        let before = self.start_of_bone(joint);
        let straight = here - before;
        let is_sprout = self.is_sprout(joint);
        let shorter = if is_sprout {
            beyond
        } else {
            beyond.min(straight.length())
        };
        let mut width = 2.0 * (CROOK * shorter / radius).atan();
        width = width.min(FOLDED);
        if is_sprout {
            width = width.min(FRAC_PI_2 - (PRESS * radius / beyond.max(1e-6)).atan());
        }
        let [along, _] = self.limb_beyond(joint);
        let straight = straight.try_normalize().unwrap_or(along);
        let cone = Turning::Cone {
            width,
            way: self.way_toward(joint, straight),
            lean: along.angle_between(straight),
            twist: Turning::even(TWIST),
        };
        Some(cone.tidy())
    }

    /// What a joint needs so that nothing about it is without a limit: those of
    /// [`roomy`](Self::roomy) where it turns freely, and a limited twist where it has a cone
    /// that says nothing about that. `None` where nothing is missing.
    pub fn missing_limits(&self, joint: JointId) -> Option<Turning> {
        match self.turning(joint) {
            Turning::Free => self.roomy(joint),
            Turning::Cone {
                width,
                way,
                lean,
                twist: [least, most],
            } if most - least >= 2.0 * Turning::FARTHEST - 1e-3 && self.turns(joint) => {
                Some(Turning::Cone {
                    width,
                    way,
                    lean,
                    twist: Turning::even(TWIST),
                })
            }
            _ => None,
        }
    }

    /// Gives every joint its [`missing_limits`](Self::missing_limits). Those that are there
    /// already stay. Returns the joints that changed.
    pub fn limit_free_joints(&mut self) -> Vec<JointId> {
        let joints = (1..=self.count_limbs()).map(JointId);
        let limits = joints.filter_map(|joint| Some((joint, self.missing_limits(joint)?)));
        let limits: Vec<_> = limits.collect();
        for (joint, turning) in &limits {
            self.set_turning(*joint, *turning);
        }
        limits.into_iter().map(|(joint, _)| joint).collect()
    }
}
