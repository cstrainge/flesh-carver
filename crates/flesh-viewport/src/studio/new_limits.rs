//! Limits that joints get from the shape of their limb, so that nobody has to set them on
//! every new one.

use flesh_creature::Document;
use flesh_kernel::{Armature, JointId, Turning};

use super::Studio;

/// Joints that something about is without a limit, with what suits their shape. With
/// `before`, only those that had nothing to turn there.
fn suggested(now: &Armature, before: Option<&Armature>) -> Vec<(JointId, Turning)> {
    let is_new = |joint: JointId| {
        before.is_none_or(|before| {
            let old = before.find(now.name(joint));
            old.is_none_or(|old| !before.turns(old))
        })
    };
    let joints = now.joints(&Default::default()).into_iter();
    let joints = joints
        .map(|(joint, _)| joint)
        .filter(|joint| is_new(*joint));
    joints
        .filter_map(|joint| Some((joint, now.missing_limits(joint)?)))
        .collect()
}

/// Limits the joints that came since `before`, as part of the change that is going on.
/// Returns whether any did.
pub(super) fn limit_new(document: &mut Document, before: &Armature) -> bool {
    let Some(now) = document.build().armature else {
        return false;
    };
    let mut changed = false;
    for (joint, turning) in suggested(&now, Some(before)) {
        let name = now.name(joint);
        changed |= document.also(|document| {
            let is_set = document.set_turning(name, turning);
            if !is_set {
                document.cancel();
            }
            is_set
        });
    }
    changed
}

impl Studio {
    /// Whether any joint still bends or twists as far as it likes.
    pub fn has_free_joints(&self) -> bool {
        let body = &self.armature;
        let mut joints = body.joints(&self.pose).into_iter();
        joints.any(|(joint, _)| body.missing_limits(joint).is_some())
    }

    /// Gives every joint that bends or twists freely limits that suit its shape. The others
    /// keep theirs. Returns false if there are none, or the creature's file keeps them from
    /// changing.
    pub fn limit_free_joints(&mut self) -> bool {
        self.drop_joint();
        let turnings = suggested(&self.armature, None);
        let changed = self.set_turnings(&turnings);
        self.drop_joint();
        changed
    }
}

#[cfg(test)]
mod tests {
    use flesh_kernel::{Pose, Quat, Vec3};

    use super::*;
    use crate::studio::mirror;

    #[test]
    fn a_new_limb_does_not_go_down_into_the_body() {
        let (mut studio, camera, _) = mirror::tests::ball("limits_of_a_new_limb");
        let before = studio.armature.clone();
        mirror::tests::grow_arm(&mut studio, &camera);
        let body = studio.armature.clone();
        let new = body.joints(&Pose::default()).into_iter().map(|j| j.0);
        let new: Vec<_> = new
            .filter(|j| before.find(body.name(*j)).is_none())
            .collect();
        let turn: Vec<_> = new.iter().filter(|j| body.turns(**j)).collect();
        assert!(turn.len() >= 2, "one on each side");
        for joint in turn {
            assert!(matches!(body.turning(*joint), Turning::Cone { .. }));
            let twin = body
                .twin(body.name(*joint))
                .and_then(|name| body.find(&name));
            let twin = body.turning(twin.expect("the other side has one too"));
            let (
                Turning::Cone { way, width, .. },
                Turning::Cone {
                    way: other,
                    width: wide,
                    ..
                },
            ) = (body.turning(*joint), twin)
            else {
                panic!("both are cones");
            };
            assert!((width - wide).abs() < 1e-2 && (way + other).abs() < 2e-2);
        }
        // The joints that were there are as free as before.
        for (joint, _) in before.joints(&Pose::default()) {
            let now = body.find(before.name(joint)).unwrap();
            if before.turns(joint) {
                assert_eq!(body.turning(now), before.turning(joint));
            }
        }
        // The elbow and the arm were one step each, limits included.
        studio.undo();
        studio.undo();
        assert_eq!(
            studio.armature.joints(&Pose::default()).len(),
            before.joints(&Pose::default()).len()
        );
    }

    #[test]
    fn a_cone_that_says_nothing_of_the_twist_gets_one() {
        let (mut studio, camera, _) = mirror::tests::ball("limits_of_the_twist");
        mirror::tests::grow_arm(&mut studio, &camera);
        let body = studio.armature.clone();
        let joints = body.joints(&Pose::default()).into_iter().map(|j| j.0);
        let joint = joints.filter(|j| body.turns(*j)).last().unwrap();
        let cone = |twist| Turning::Cone {
            width: 0.3,
            way: 0.0,
            lean: 0.0,
            twist: Turning::even(twist),
        };
        assert!(studio.set_turnings(&[(joint, cone(Turning::FARTHEST))]));
        studio.drop_joint();
        assert!(studio.limit_free_joints());
        let Turning::Cone { width, twist, .. } = studio.armature.turning(joint) else {
            panic!("it stays a cone");
        };
        assert!((width - 0.3).abs() < 1e-3 && twist[1] < 1.0);
        // One that was set stays.
        assert!(studio.set_turnings(&[(joint, cone(1.5))]));
        studio.drop_joint();
        studio.limit_free_joints();
        let Turning::Cone { twist, .. } = studio.armature.turning(joint) else {
            panic!("it stays a cone");
        };
        assert!((twist[1] - 1.5).abs() < 1e-2);
    }

    #[test]
    fn old_joints_get_limits_only_when_asked() {
        let (mut studio, camera, _) = mirror::tests::ball("limits_when_asked");
        mirror::tests::grow_arm(&mut studio, &camera);
        let all = studio.armature.joints(&Pose::default()).into_iter();
        let all = all.map(|(joint, _)| (joint, Turning::Free));
        let all: Vec<_> = all.filter(|(joint, _)| *joint != Armature::ROOT).collect();
        assert!(studio.set_turnings(&all));
        studio.drop_joint();
        assert!(studio.has_free_joints());
        assert!(studio.limit_free_joints());
        assert!(!studio.has_free_joints());
        let body = studio.armature.clone();
        for (joint, _) in body.joints(&Pose::default()) {
            if body.turns(joint) && joint != Armature::ROOT {
                assert_ne!(body.turning(joint), Turning::Free);
                let mut pose = Pose::default();
                pose.bend(joint, Quat::from_scaled_axis(Vec3::X * 3.0));
                let got = body.settled(&pose).rotation(joint);
                assert!(got.angle_between(Quat::IDENTITY) < 2.9);
            }
        }
        studio.undo();
        assert!(studio.has_free_joints());
    }
}
