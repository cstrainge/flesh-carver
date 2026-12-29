//! Moves from key pose to key pose.

use flesh_kernel::{Armature, Bone, Floor, Joint, JointId, Move, Pose, Quat, Stance, Vec3};

fn joint(x: f32, y: f32) -> Joint {
    Joint::new(Vec3::new(x, y, 0.0), 0.05, 0.01)
}

/// A body on two legs with knees, and as hard as stone.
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
    body.set_squish(0.0);
    body
}

fn bent(body: &Armature, name: &str, angle: f32) -> Stance {
    let mut pose = Pose::default();
    pose.bend(body.find(name).unwrap(), Quat::from_rotation_x(angle));
    Stance::of(body, &pose)
}

/// How far the left knee is bent at a frame.
fn knee(body: &Armature, it: &Move, frame: f32) -> f32 {
    let pose = it.at(body, None, frame).unwrap();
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
    assert!(bends(&[], 40, true).1.at(&body, None, 3.0).is_none());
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
        let pose = it.at(&body, None, frame as f32).unwrap();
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

fn place(body: &Armature, pose: &Pose, name: &str) -> Vec3 {
    let joint = body.find(name).unwrap();
    let joints = body.joints(pose);
    joints.iter().find(|(other, _)| *other == joint).unwrap().1
}

/// The body moved by `by`, with its feet at these places.
fn steps(body: &Armature, by: Vec3, left: Vec3, right: Vec3) -> Stance {
    let mut pose = Pose::default();
    pose.shift(by);
    let feet = [("foot_left", left), ("foot_right", right)];
    let feet = feet.map(|(name, to)| (body.find(name).unwrap(), to));
    Stance::of(body, &body.plant(&pose, &feet, Vec3::Z))
}

#[test]
fn feet_on_the_floor_stay_put_without_a_pin() {
    let (body, floor) = (walker(), Floor::level(0.0));
    let home = ["foot_left", "foot_right"].map(|name| place(&body, &Pose::default(), name));
    // The left foot stands, the right one takes a step forward while the body dips and sways.
    let ahead = home[1] + Vec3::new(0.0, 0.0, 0.3);
    let mut it = Move::new("step", 20, false);
    it.set_key(0, steps(&body, Vec3::ZERO, home[0], home[1]));
    it.set_key(
        20,
        steps(&body, Vec3::new(0.05, -0.2, 0.15), home[0], ahead),
    );
    let slips = |floor: Option<&Floor>| {
        let slips = (0..=20).map(|frame| {
            let pose = it.at(&body, floor, frame as f32).unwrap();
            place(&body, &pose, "foot_left").distance(home[0])
        });
        slips.fold(0.0, f32::max)
    };
    assert!(slips(None) > 0.01, "nothing to hold back");
    assert!(slips(Some(&floor)) < 2e-3, "{}", slips(Some(&floor)));
    // The other one gets where its key has it.
    let end = it.at(&body, Some(&floor), 20.0).unwrap();
    assert!(place(&body, &end, "foot_right").distance(ahead) < 0.01);
}

#[test]
fn nothing_sinks_through_the_floor_between_keys() {
    let (body, floor) = (walker(), Floor::level(0.0));
    let home = ["foot_left", "foot_right"].map(|name| place(&body, &Pose::default(), name));
    // The left leg swings through from behind to the front, nearly stretched in the middle.
    let far = |z: f32| home[0] + Vec3::new(0.0, 0.0, z);
    let mut it = Move::new("swing", 20, false);
    for (frame, z) in [(0, -0.5), (20, 0.5)] {
        it.set_key(frame, steps(&body, Vec3::NEG_Y * 0.12, far(z), home[1]));
    }
    let above = |floor_to_use: Option<&Floor>, frame: f32| {
        let pose = it.at(&body, floor_to_use, frame).unwrap();
        floor.above(place(&body, &pose, "foot_left")) - 0.05
    };
    let lowest = |to_use: Option<&Floor>| {
        let all = (0..=200).map(|i| above(to_use, i as f32 / 10.0));
        all.fold(f32::INFINITY, f32::min)
    };
    assert!(lowest(None) < -0.03, "it never sank: {}", lowest(None));
    assert!(lowest(Some(&floor)) > -5e-3, "{}", lowest(Some(&floor)));
    // It comes and goes without a jump.
    let mut last = above(Some(&floor), 0.0);
    for i in 1..=200 {
        let now = above(Some(&floor), i as f32 / 10.0);
        assert!((now - last).abs() < 0.01, "it jumps at {i}");
        last = now;
    }
}

#[test]
fn a_key_may_press_a_foot_into_the_floor() {
    let (body, floor) = (walker(), Floor::level(0.0));
    let home = ["foot_left", "foot_right"].map(|name| place(&body, &Pose::default(), name));
    let deep = home[0] - Vec3::Y * 0.02;
    let mut it = Move::new("press", 20, false);
    it.set_key(0, steps(&body, Vec3::ZERO, home[0], home[1]));
    it.set_key(10, steps(&body, Vec3::NEG_Y * 0.1, deep, home[1]));
    let pose = it.at(&body, Some(&floor), 10.0).unwrap();
    assert!(place(&body, &pose, "foot_left").distance(deep) < 2e-3);
}

#[test]
fn soft_feet_settle_into_the_floor_by_the_weight_on_them() {
    let (mut body, floor) = (walker(), Floor::level(0.0));
    body.set_squish(1.0);
    let names = ["foot_left", "foot_right"];
    let home = names.map(|name| place(&body, &Pose::default(), name));
    // It leans onto the left foot, and then lifts the right one.
    let over = Vec3::new(0.12, -0.05, 0.0);
    let mut it = Move::new("shift", 30, false);
    it.set_key(0, steps(&body, Vec3::ZERO, home[0], home[1]));
    it.set_key(15, steps(&body, over, home[0], home[1]));
    it.set_key(30, steps(&body, over, home[0], home[1] + Vec3::Y * 0.3));
    let at = |frame: f32| it.at(&body, Some(&floor), frame).unwrap();
    let deep = |frame: f32| {
        let pose = at(frame);
        names.map(|name| 0.05 - floor.above(place(&body, &pose, name)))
    };
    let ([left, right], leaning, lifted) = (deep(0.0), deep(15.0), deep(30.0));
    assert!(left > 5e-3 && (left - right).abs() < 1e-3, "{left} {right}");
    assert!(
        leaning[0] > left + 1e-3 && leaning[1] < right - 1e-3,
        "{leaning:?}"
    );
    assert!(
        (leaning[0]..0.02).contains(&lifted[0]) && lifted[1] < -0.2,
        "{lifted:?}"
    );

    let mut last = deep(0.0);
    for i in 0..=300 {
        let frame = i as f32 / 10.0;
        let foot = place(&body, &at(frame), "foot_left") - home[0];
        assert!(foot.x.hypot(foot.z) < 1e-3, "it slips at {frame}: {foot}");
        let now = deep(frame);
        assert!((now[0] - last[0]).abs() < 1.5e-3, "it jumps at {frame}");
        last = now;
    }

    // A key that is made of what it shows is no deeper than that.
    let mut again = it.clone();
    for frame in [0, 15, 30] {
        again.set_key(frame, Stance::of(&body, &at(frame as f32)));
    }
    for frame in [0.0, 15.0, 30.0] {
        let now = again.at(&body, Some(&floor), frame).unwrap();
        for name in names {
            let by = place(&body, &now, name).distance(place(&body, &at(frame), name));
            assert!(by < 5e-4, "{name} at {frame}: {by}");
        }
    }
}
