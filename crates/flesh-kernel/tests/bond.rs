//! Limbs whose ends are tied together, like arms with hands that have grown into a lump.

use flesh_kernel::{Armature, Bone, Joint, JointId, Pose, Quat, Sway, Turning, Vec3};

/// A spine with two arms that meet in front of the chest.
fn hugger() -> Armature {
    let joint = |x, y, z, radius| Joint::new(Vec3::new(x, y, z), radius, 0.02);
    let mut body = Armature::new("spine.0", joint(0.0, 0.0, 0.0, 0.12));
    let chest = body.grow(
        Armature::ROOT,
        "spine.1",
        joint(0.0, 0.5, 0.0, 0.12),
        Bone::default(),
    );
    body.grow(
        chest,
        "spine.2",
        joint(0.0, 0.7, 0.0, 0.08),
        Bone::default(),
    );
    for (name, side) in [("arm_left", 1.0), ("arm_right", -1.0)] {
        let mut at = chest;
        for (i, [x, y, z]) in [
            [0.2, 0.5, 0.0],
            [0.32, 0.25, 0.08],
            [0.2, 0.2, 0.3],
            [0.05, 0.2, 0.36],
        ]
        .into_iter()
        .enumerate()
        {
            let joint = joint(side * x, y, z, 0.05);
            at = body.grow(at, format!("{name}.{i}"), joint, Bone::default());
        }
    }
    body.set_bonded("arm_left", "arm_right", true);
    body
}

fn at(body: &Armature, pose: &Pose, name: &str) -> Vec3 {
    let joint = body.find(name).unwrap();
    let joints = body.joints(pose);
    joints.iter().find(|(other, _)| *other == joint).unwrap().1
}

fn find(body: &Armature, name: &str) -> JointId {
    body.find(name).unwrap()
}

#[test]
fn a_hand_takes_the_other_one_along() {
    let body = hugger();
    let hand = find(&body, "arm_left.3");
    let rest = Pose::default();
    for by in [
        Vec3::new(0.1, 0.0, 0.0),
        Vec3::new(0.0, 0.2, 0.0),
        Vec3::new(-0.08, -0.1, -0.05),
    ] {
        let to = at(&body, &rest, "arm_left.3") + by;
        let pose = body.reach(&rest, hand, to, Vec3::Z);
        let [left, right] = ["arm_left.3", "arm_right.3"].map(|name| at(&body, &pose, name));
        assert!(left.distance(to) < 0.01, "{by}: {left} is not {to}");
        assert!(
            body.bonds_apart(&pose) < 2e-3,
            "{}",
            body.bonds_apart(&pose)
        );
        assert!((left.distance(right) - 0.1).abs() < 0.01);
        // The body has no part in it.
        assert_eq!(at(&body, &pose, "spine.2"), at(&body, &rest, "spine.2"));
    }
}

#[test]
fn turning_a_shoulder_is_made_up_for_by_the_rest() {
    let body = hugger();
    let shoulder = find(&body, "arm_left.0");
    let turn = Quat::from_rotation_x(-0.4);
    let mut pose = Pose::default();
    pose.bend(shoulder, turn);
    assert!(body.bonds_apart(&pose) > 0.05);
    let closed = body.closed(&pose, Some(shoulder));
    assert!(body.bonds_apart(&closed) < 2e-3);
    assert!(closed.rotation(shoulder).angle_between(turn) < 1e-3);
    // Nothing to do for a pose that is closed, or turns both arms alike.
    assert_eq!(
        body.joints(&body.closed(&closed, None)),
        body.joints(&closed)
    );
    let mut bow = Pose::default();
    bow.bend(find(&body, "spine.1"), Quat::from_rotation_x(0.5));
    assert_eq!(body.joints(&body.closed(&bow, None)), body.joints(&bow));
}

#[test]
fn limits_of_either_arm_stop_both() {
    let mut body = hugger();
    let hinge = Turning::Hinge {
        way: 0.0,
        range: [-0.4, 0.4],
        give: Turning::even(0.1),
        twist: Turning::even(0.3),
        follows: true,
    };
    for name in ["arm_right.0", "arm_right.1", "arm_right.2"] {
        body.set_turning(find(&body, name), hinge);
    }
    let hand = find(&body, "arm_left.3");
    let rest = Pose::default();
    let from = at(&body, &rest, "arm_left.3");
    for by in [
        Vec3::new(2.0, 0.0, 0.0),
        Vec3::new(0.0, 2.0, 0.5),
        Vec3::new(0.0, -1.0, -2.0),
        Vec3::new(-1.0, 1.0, 1.0),
    ] {
        let pose = body.reach(&rest, hand, from + by, Vec3::Z);
        let apart = body.bonds_apart(&pose);
        assert!(apart < 0.01, "{by}: {apart} apart");
        assert!(at(&body, &pose, "arm_left.3").distance(from) > 0.02);
        for name in ["arm_right.0", "arm_right.1", "arm_right.2"] {
            let joint = find(&body, name);
            assert!(body.allows(&pose, joint, pose.rotation(joint)), "{name}");
        }
    }
}

#[test]
fn only_ends_that_can_move_apart_are_tied() {
    let mut body = hugger();
    assert!(body.is_bonded("arm_right", "arm_left"));
    assert!(!body.can_bond("arm_left", "arm_left"));
    assert!(!body.can_bond("arm_left", "leg"));
    body.remove(find(&body, "arm_right.0"));
    assert!(body.bonds().is_empty());
}

#[test]
fn loose_arms_swing_together() {
    let mut body = hugger();
    let mut worst = 0.0f32;
    let mut far = 0.0f32;
    for name in ["arm_left.3", "arm_right.3"] {
        body.set_loose(find(&body, name), 1.0);
    }
    let flesh = body.compile().unwrap();
    let mut sway = Sway::default();
    for i in 0..90 {
        let mut pose = Pose::default();
        let turn = (i as f32 / 12.0).min(1.0);
        pose.bend(Armature::ROOT, Quat::from_rotation_y(turn));
        sway.advance(&body, &pose, &flesh, None, 1.0 / 60.0);
        let swung = sway.pose(&body, &pose);
        worst = worst.max(body.bonds_apart(&swung));
        far = far.max(at(&body, &swung, "arm_left.3").distance(at(&body, &pose, "arm_left.3")));
    }
    assert!(worst < 2e-3, "{worst} apart");
    assert!(far > 0.01, "they moved by {far}");
}
