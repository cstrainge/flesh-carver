//! Poses made in one move: with some joints pinned, along a line, or by force.

use std::f32::consts::{PI, TAU};

use flesh_kernel::{Armature, Bone, Joint, JointId, Pose, Quat, Turning, Vec3};

fn joint(x: f32, y: f32, z: f32, radius: f32) -> Joint {
    Joint::new(Vec3::new(x, y, z), radius, 0.01)
}

fn at(body: &Armature, pose: &Pose, joint: JointId) -> Vec3 {
    let joints = body.joints(pose);
    joints.iter().find(|(other, _)| *other == joint).unwrap().1
}

/// A body on straight legs, with a spine, a head and two arms.
fn walker() -> Armature {
    let bone = Bone::default;
    let mut body = Armature::new("pelvis", joint(0.0, 1.0, 0.0, 0.1));
    for (side, x) in [("left", 0.12), ("right", -0.12)] {
        let hip = body.grow(
            Armature::ROOT,
            format!("hip_{side}"),
            joint(x, 0.95, 0.0, 0.07),
            bone(),
        );
        let knee = body.grow(
            hip,
            format!("knee_{side}"),
            joint(x, 0.5, 0.0, 0.05),
            bone(),
        );
        body.grow(
            knee,
            format!("foot_{side}"),
            joint(x, 0.05, 0.0, 0.04),
            bone(),
        );
    }
    let chest = body.grow(Armature::ROOT, "chest", joint(0.0, 1.4, 0.0, 0.12), bone());
    body.grow(chest, "head", joint(0.0, 1.7, 0.0, 0.1), bone());
    for (side, x) in [("left", 1.0), ("right", -1.0)] {
        let shoulder = body.grow(
            chest,
            format!("shoulder_{side}"),
            joint(0.2 * x, 1.4, 0.0, 0.05),
            bone(),
        );
        let elbow = body.grow(
            shoulder,
            format!("elbow_{side}"),
            joint(0.5 * x, 1.4, 0.0, 0.04),
            bone(),
        );
        body.grow(
            elbow,
            format!("hand_{side}"),
            joint(0.8 * x, 1.4, 0.0, 0.03),
            bone(),
        );
    }
    body
}

/// A straight limb of bones that are all alike.
fn tentacle(bones: usize, length: f32) -> (Armature, Vec<JointId>) {
    let mut body = Armature::new("limb.0", joint(0.0, 0.0, 0.0, 0.03));
    let mut joints = vec![Armature::ROOT];
    for i in 1..=bones {
        let y = length * i as f32 / bones as f32;
        joints.push(body.grow(
            joints[i - 1],
            format!("limb.{i}"),
            joint(0.0, y, 0.0, 0.02),
            Bone::default(),
        ));
    }
    (body, joints)
}

#[test]
fn feet_stay_planted_while_the_body_crouches_and_leans() {
    let body = walker();
    let feet = ["foot_left", "foot_right"].map(|name| body.find(name).unwrap());
    let mut pose = Pose::default();
    feet.iter().for_each(|foot| {
        pose.set_pin(*foot, true);
    });
    let before = feet.map(|foot| at(&body, &pose, foot));
    for to in [
        Vec3::new(0.0, 0.7, 0.0),
        Vec3::new(0.15, 0.8, 0.1),
        Vec3::new(-0.2, 0.75, -0.1),
    ] {
        let posed = body.reach(&pose, Armature::ROOT, to, Vec3::Z);
        assert!(at(&body, &posed, Armature::ROOT).distance(to) < 2e-3);
        for (foot, before) in feet.iter().zip(before) {
            let slid = at(&body, &posed, *foot).distance(before);
            assert!(slid < 1e-4, "slid by {slid}");
        }
        let knee = at(&body, &posed, body.find("knee_left").unwrap());
        assert!(knee.z > 0.1, "the knee goes forward, not to {knee}");
        body.compile_posed(&posed).unwrap();
    }
    // Legs only go so far.
    let posed = body.reach(&pose, Armature::ROOT, Vec3::new(0.0, 2.0, 0.0), Vec3::Z);
    for (foot, before) in feet.iter().zip(before) {
        assert!(at(&body, &posed, *foot).distance(before) < 2e-3);
    }
    assert!(at(&body, &posed, Armature::ROOT).y < 1.1);
}

#[test]
fn a_body_follows_a_hand_that_reaches_too_far() {
    let body = walker();
    let [foot, other, hand] =
        ["foot_left", "foot_right", "hand_left"].map(|name| body.find(name).unwrap());
    let mut pose = Pose::default();
    pose.set_pin(foot, true).set_pin(other, true);
    // Within reach, only the arm moves.
    let near = Vec3::new(0.5, 1.6, 0.2);
    let posed = body.reach(&pose, hand, near, Vec3::Z);
    assert!(at(&body, &posed, hand).distance(near) < 1e-3);
    assert_eq!(posed.shifted(), Vec3::ZERO);
    let far = Vec3::new(0.9, 0.6, 0.2);
    let posed = body.reach(&pose, hand, far, Vec3::Z);
    assert!(at(&body, &posed, hand).distance(far) < 5e-3);
    for foot in [foot, other] {
        let slid = at(&body, &posed, foot).distance(at(&body, &pose, foot));
        assert!(slid < 1e-4, "slid by {slid}");
    }
}

#[test]
fn an_elbow_moves_while_its_hand_is_pinned() {
    let body = walker();
    let [elbow, hand] = ["elbow_left", "hand_left"].map(|name| body.find(name).unwrap());
    let mut pose = body.reach(&Pose::default(), hand, Vec3::new(0.55, 1.3, 0.2), Vec3::Z);
    pose.set_pin(hand, true);
    let to = at(&body, &pose, elbow) + Vec3::new(0.0, -0.1, 0.0);
    let posed = body.reach(&pose, elbow, to, Vec3::Z);
    assert!(at(&body, &posed, hand).distance(at(&body, &pose, hand)) < 1e-3);
    assert!(at(&body, &posed, elbow).distance(at(&body, &pose, elbow)) > 0.03);
}

#[test]
fn what_is_before_a_pin_on_the_same_limb_does_not_move() {
    let (body, joints) = tentacle(10, 1.0);
    let mut pose = body.reach(
        &Pose::default(),
        joints[5],
        Vec3::new(0.3, 0.2, 0.0),
        Vec3::Z,
    );
    pose.set_pin(joints[5], true);
    let posed = body.reach(&pose, joints[10], Vec3::new(0.1, 0.4, 0.1), Vec3::Z);
    for joint in &joints[..=5] {
        assert!(at(&body, &posed, *joint).distance(at(&body, &pose, *joint)) < 1e-5);
    }
    assert!(at(&body, &posed, joints[10]).distance(Vec3::new(0.1, 0.4, 0.1)) < 1e-3);
}

#[test]
fn planted_joints_only_move_their_own_limb() {
    let body = walker();
    let foot = body.find("foot_left").unwrap();
    let mut pose = Pose::default();
    pose.shift(Vec3::new(0.05, -0.2, 0.0));
    let planted = body.plant(&pose, &[(foot, Vec3::new(0.12, 0.05, 0.0))], Vec3::Z);
    assert!(at(&body, &planted, foot).distance(Vec3::new(0.12, 0.05, 0.0)) < 1e-3);
    let other = body.find("foot_right").unwrap();
    assert!(at(&body, &planted, other).distance(at(&body, &pose, other)) < 1e-5);
}

#[test]
fn one_line_coils_a_whole_limb() {
    let (body, joints) = tentacle(24, 1.2);
    let limb = body.limb_from(&Pose::default(), joints[0], Vec3::Y);
    assert_eq!(limb, joints);
    // A helix of 1.4 turns.
    let line: Vec<Vec3> = (0..=200)
        .map(|i| {
            let turn = 1.4 * TAU * i as f32 / 200.0;
            Vec3::new(0.12 * turn.cos() - 0.12, 0.03 * turn, 0.12 * turn.sin())
        })
        .collect();
    let posed = body.lay(&Pose::default(), &limb, &line);
    let mut furthest = 0;
    for joint in &limb {
        let at = at(&body, &posed, *joint);
        let nearest = line.iter().map(|p| p.distance(at));
        let nearest = nearest.fold(f32::INFINITY, f32::min);
        if nearest < 6e-3 {
            furthest += 1;
        }
    }
    // The line is a little shorter than the limb.
    assert!(furthest >= 21, "only {furthest} joints on the line");
    for pair in joints.windows(2) {
        let bone = at(&body, &posed, pair[0]).distance(at(&body, &posed, pair[1]));
        assert!((bone - 0.05).abs() < 1e-5);
    }
}

#[test]
fn a_hinged_limb_folds_along_a_line() {
    let (mut body, joints) = tentacle(3, 0.9);
    for joint in &joints[1..3] {
        body.set_turning(
            *joint,
            Turning::Hinge {
                way: 0.0,
                range: [0.0, 0.95 * PI],
                give: [0.0; 2],
                twist: [0.0; 2],
                follows: false,
            },
        );
    }
    // A hook to the side, where the hinges do not point at rest.
    let line = [
        Vec3::ZERO,
        Vec3::new(0.0, 0.3, 0.0),
        Vec3::new(0.3, 0.3, 0.0),
        Vec3::new(0.3, 0.0, 0.0),
    ];
    let posed = body.lay(&Pose::default(), &joints, &line);
    for (joint, spot) in joints.iter().zip(line).skip(1) {
        let missed = at(&body, &posed, *joint).distance(spot);
        assert!(missed < 2e-3, "missed by {missed}");
    }
}

#[test]
fn a_cracked_joint_keeps_its_limits_for_when_it_heals() {
    let (mut body, joints) = tentacle(2, 0.6);
    let knee = joints[1];
    let hinge = Turning::Hinge {
        way: 0.0,
        range: [0.0, 2.0],
        give: [0.0; 2],
        twist: [0.0; 2],
        follows: false,
    };
    body.set_turning(knee, hinge);
    let wrong_way = Vec3::new(0.0, 0.4, -0.28);
    let cracked = body.crack(&Pose::default(), joints[2], wrong_way);
    assert!(cracked.is_broken(knee));
    assert!(
        at(&body, &cracked, joints[2])
            .normalize()
            .distance(wrong_way.normalize())
            < 0.05
    );
    assert_eq!(body.turning(knee), hinge);
    // A later pull does not heal it by accident.
    let pulled = body.reach(&cracked, knee, Vec3::new(0.2, 0.2, 0.0), Vec3::Z);
    assert!(pulled.is_broken(knee));
    assert!(pulled.rotation(knee).angle_between(cracked.rotation(knee)) < 1e-3);
    let mut healed = cracked.clone();
    healed.set_broken(knee, false);
    assert!(at(&body, &healed, joints[2]).z > -1e-3);
    // Within the limits, nothing breaks.
    let fine = body.crack(&Pose::default(), joints[2], Vec3::new(0.0, 0.5, 0.2));
    assert!(!fine.is_broken(knee));
}

#[test]
fn a_neck_stretches_to_wherever_it_is_pulled() {
    let (body, joints) = tentacle(6, 0.6);
    let to = Vec3::new(0.3, 0.8, 0.1);
    let posed = body.stretch_to(&Pose::default(), joints[6], to);
    assert!(at(&body, &posed, joints[6]).distance(to) < 1e-3);
    let long = posed.stretched(joints[1]);
    assert!(
        long > 1.2
            && joints[1..]
                .iter()
                .all(|j| (posed.stretched(*j) - long).abs() < 1e-5)
    );
    body.compile_posed(&posed).unwrap();
    // Not without end.
    let posed = body.stretch_to(&Pose::default(), joints[6], Vec3::Y * 100.0);
    assert!(posed.stretched(joints[3]) <= 4.0 + 1e-4);
}

#[test]
fn a_stretched_bone_takes_its_muscle_along() {
    let mut body = Armature::new("shoulder", joint(0.0, 0.0, 0.0, 0.05));
    let bone = Bone::default;
    let belly = body.grow(Armature::ROOT, "belly", joint(0.0, 0.15, 0.0, 0.06), bone());
    let elbow = body.grow(belly, "elbow", joint(0.0, 0.3, 0.0, 0.04), bone());
    let wrist = body.grow(elbow, "wrist", joint(0.0, 0.6, 0.0, 0.03), bone());
    body.add_muscle(belly, wrist, 1.0);
    let to = Vec3::new(0.0, 0.9, 0.0);
    let posed = body.stretch_to(&Pose::default(), wrist, to);
    assert!(at(&body, &posed, wrist).distance(to) < 1e-3);
    assert!(at(&body, &posed, elbow).distance(Vec3::new(0.0, 0.45, 0.0)) < 1e-3);
    // A muscle that is pulled long slides along its bone by itself.
    assert!((0.2..0.45).contains(&at(&body, &posed, belly).y));
    body.compile_posed(&posed).unwrap();
}

#[test]
fn a_pose_with_all_of_it_carries_over_and_relaxes() {
    let (body, joints) = tentacle(3, 0.6);
    let mut pose = Pose::default();
    pose.bend(joints[1], Quat::from_rotation_x(0.5))
        .stretch(joints[2], 1.5)
        .set_broken(joints[1], true)
        .set_pin(joints[3], true)
        .shift(Vec3::X);
    let carried = pose.carried(&body, &body);
    assert!(carried.is_broken(joints[1]) && carried.is_pinned(joints[3]));
    assert_eq!(carried.shifted(), Vec3::X);
    assert_eq!(carried.stretched(joints[2]), 1.5);
    let relaxed = pose.relaxed();
    assert!(relaxed.is_at_rest() && relaxed.is_pinned(joints[3]) && !pose.is_at_rest());
}
