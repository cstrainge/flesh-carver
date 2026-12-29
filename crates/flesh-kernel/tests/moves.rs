//! Moves from key pose to key pose.

use flesh_kernel::{Armature, Bone, Joint, JointId, Move, Pose, Quat, Stance, Vec3};

fn joint(x: f32, y: f32) -> Joint {
    Joint::new(Vec3::new(x, y, 0.0), 0.05, 0.01)
}

/// A body on two legs with knees.
fn walker() -> Armature {
    let mut body = Armature::new("pelvis", joint(0.0, 1.0));
    for (side, x) in [("left", 0.12), ("right", -0.12)] {
        let hip = body.grow(
            Armature::ROOT,
            format!("hip_{side}"),
            joint(x, 0.95),
            Bone::default(),
        );
        let knee = body.grow(hip, format!("knee_{side}"), joint(x, 0.5), Bone::default());
        body.grow(
            knee,
            format!("foot_{side}"),
            joint(x, 0.05),
            Bone::default(),
        );
    }
    body
}

fn bent(body: &Armature, name: &str, angle: f32) -> Stance {
    let mut pose = Pose::default();
    pose.bend(body.find(name).unwrap(), Quat::from_rotation_x(angle));
    Stance::of(body, &pose)
}

/// How far the left knee is bent at a frame.
fn knee(body: &Armature, it: &Move, frame: f32) -> f32 {
    let pose = it.at(body, frame).unwrap();
    let turn = pose.rotation(body.find("knee_left").unwrap());
    turn.to_scaled_axis().x
}

fn bends(keys: &[(u32, f32)], frames: u32, loops: bool) -> (Armature, Move) {
    let body = walker();
    let mut it = Move::new("kick", frames, loops);
    for (frame, angle) in keys {
        it.set_key(*frame, bent(&body, "knee_left", *angle));
    }
    (body, it)
}

#[test]
fn a_move_goes_through_its_keys_and_never_further() {
    let keys = [(0, 0.0), (10, 0.4), (14, 1.2), (30, 1.2), (40, 0.1)];
    let (body, it) = bends(&keys, 48, false);
    for (frame, angle) in keys {
        assert!((knee(&body, &it, frame as f32) - angle).abs() < 1e-3);
    }
    for i in 0..480 {
        let now = knee(&body, &it, i as f32 / 10.0);
        assert!((-1e-3..=1.201).contains(&now), "{now} at {i}");
    }
    // It holds still between two keys that are the same, and after the last.
    assert!((knee(&body, &it, 22.0) - 1.2).abs() < 1e-3);
    assert!((knee(&body, &it, 47.0) - 0.1).abs() < 1e-3);
    // It does not stop in a key on the way, but softly starts and ends.
    let speed = |frame: f32| knee(&body, &it, frame + 0.1) - knee(&body, &it, frame - 0.1);
    assert!(speed(10.0) > 0.01);
    assert!(speed(0.2) < 0.3 * speed(5.0));
}

#[test]
fn a_loop_has_no_seam() {
    let (body, it) = bends(&[(5, 0.1), (20, 0.9), (30, 0.4)], 40, true);
    let mut last = knee(&body, &it, 0.0);
    for i in 1..=800 {
        let now = knee(&body, &it, i as f32 / 10.0);
        assert!((now - last).abs() < 0.02, "it jumps at {i}");
        last = now;
    }
    assert!((knee(&body, &it, 45.0) - 0.1).abs() < 1e-3);
    // One key is a pose that stays, and none is no pose.
    let (body, it) = bends(&[(7, 0.3)], 40, true);
    assert!((knee(&body, &it, 33.0) - 0.3).abs() < 1e-3);
    assert!(bends(&[], 40, true).1.at(&body, 3.0).is_none());
}

#[test]
fn a_foot_that_is_pinned_in_both_keys_stays_put() {
    let body = walker();
    let foot = body.find("foot_left").unwrap();
    let at = |pose: &Pose, joint: JointId| {
        let joints = body.joints(pose);
        joints.iter().find(|(other, _)| *other == joint).unwrap().1
    };
    let home = at(&Pose::default(), foot);
    let mut up = Pose::default();
    up.set_pin(foot, true);
    let mut down = up.clone();
    down.shift(Vec3::new(0.0, -0.3, 0.0));
    let down = body.plant(&down, &[(foot, home)], Vec3::Z);
    assert!(at(&down, foot).distance(home) < 0.01);
    let mut it = Move::new("squat", 20, true);
    it.set_key(0, Stance::of(&body, &up));
    it.set_key(10, Stance::of(&body, &down));
    for frame in 0..20 {
        let pose = it.at(&body, frame as f32).unwrap();
        assert!(at(&pose, foot).distance(home) < 0.01, "it slips at {frame}");
        assert!(pose.is_pinned(foot));
    }
}

#[test]
fn a_stance_is_the_same_pose_again() {
    let body = walker();
    let mut pose = Pose::default();
    let knee = body.find("knee_right").unwrap();
    pose.bend(knee, Quat::from_rotation_x(0.7));
    pose.stretch(knee, 1.2)
        .set_pin(knee, true)
        .set_broken(knee, true);
    pose.shift(Vec3::X);
    let mut stance = Stance::of(&body, &pose);
    assert_eq!(Stance::of(&body, &stance.pose(&body)), stance);
    stance.rename(|name| (name != "knee_right").then(|| name.to_owned()));
    assert_eq!(stance.joints().count(), 0);
}
