//! A lock of hair has to go along with the skin that it grows out of.

use std::f32::consts::FRAC_PI_2;

use flesh_kernel::{Armature, Bone, Field, Joint, JointId, Pose, Quat, Scar, Vec3, mirrored};

fn joint(x: f32, y: f32) -> Joint {
    Joint::new(Vec3::new(x, y, 0.0), 0.04, 0.03)
}

/// A trunk along y with an arm out to either side.
fn body() -> (Armature, JointId) {
    let mut body = Armature::new("hips", joint(0.0, 0.0));
    let chest = body.grow(Armature::ROOT, "chest", joint(0.0, 0.4), Bone::default());
    let left = body.grow(chest, "arm_left", joint(0.3, 0.4), Bone::default());
    body.grow(chest, "arm_right", joint(-0.3, 0.4), Bone::default());
    body.grow(left, "hand_left", joint(0.6, 0.4), Bone::default());
    (body, left)
}

fn lock(flesh: &Field, from: Vec3) -> Scar {
    let root = flesh.raycast(from + Vec3::Z, -Vec3::Z).unwrap();
    let run = [
        root,
        root + Vec3::new(0.02, 0.05, 0.06),
        root + Vec3::new(0.05, 0.02, 0.12),
    ];
    Scar::lock(0.01, 0.8, flesh, &run).unwrap()
}

#[track_caller]
fn assert_near(a: &[Vec3], b: &[Vec3]) {
    assert_eq!(a.len(), b.len());
    for (a, b) in a.iter().zip(b) {
        assert!(a.distance(*b) < 1e-3, "{a} is not {b}");
    }
}

#[test]
fn a_lock_turns_with_its_limb() {
    let (body, elbow) = body();
    let rest = body.compile().unwrap();
    let lock = lock(&rest, Vec3::new(0.45, 0.4, 0.04));
    let before = lock.run(&rest);
    let turn = Quat::from_rotation_z(FRAC_PI_2);
    let bent = body
        .compile_posed(Pose::default().bend(elbow, turn))
        .unwrap();
    let pivot = Vec3::new(0.3, 0.4, 0.0);
    let there: Vec<Vec3> = before.iter().map(|p| pivot + turn * (*p - pivot)).collect();
    assert_near(&lock.run(&bent), &there);

    // Made in that pose, it is back in place at rest.
    let made = lock.rerun(&bent, &there).unwrap();
    assert_near(&made.run(&rest), &before);
}

#[test]
fn a_lock_on_a_joint_turns_half_as_far() {
    let (body, elbow) = body();
    let rest = body.compile().unwrap();
    let lock = lock(&rest, Vec3::new(0.3, 0.4, 0.04));
    let way = |run: Vec<Vec3>| run[2] - run[0];
    let turn = Quat::from_rotation_z(1.2);
    let bent = body
        .compile_posed(Pose::default().bend(elbow, turn))
        .unwrap();
    let half = Quat::from_rotation_z(0.6) * way(lock.run(&rest));
    let now = way(lock.run(&bent));
    assert!(now.angle_between(half) < 0.15, "{now} is not {half}");
}

#[test]
fn the_twin_of_a_lock_is_its_mirror_image() {
    let (body, _) = body();
    let rest = body.compile().unwrap();
    let lock = lock(&rest, Vec3::new(0.15, 0.4, 0.04));
    let twin = lock.twin(&body).unwrap();
    let across: Vec<Vec3> = lock.run(&rest).into_iter().map(mirrored).collect();
    assert_near(&twin.run(&rest), &across);
    // Out of the middle, but not straight.
    let middle = self::lock(&rest, Vec3::new(0.0, 0.2, 0.04));
    let across: Vec<Vec3> = middle.run(&rest).into_iter().map(mirrored).collect();
    assert_near(&middle.twin(&body).unwrap().run(&rest), &across);
}

#[test]
fn a_lock_stays_where_it_is_when_bones_are_replaced() {
    let (body, elbow) = body();
    let old = body.compile().unwrap();
    let lock = lock(&old, Vec3::new(0.45, 0.4, 0.04));
    let mut body = body;
    body.set_radius(elbow, 0.041);
    let new = body.compile().unwrap();
    let moved = lock.moved_over(&old, &new).pop().unwrap();
    let [before, after] = [lock.run(&old), moved.run(&new)];
    for (a, b) in before.iter().zip(&after) {
        assert!(a.distance(*b) < 3e-3, "{a} is not {b}");
    }
}

#[test]
fn hair_is_no_clay_and_no_scar() {
    let (body, _) = body();
    let rest = body.compile().unwrap();
    let lock = lock(&rest, Vec3::new(0.45, 0.4, 0.04));
    assert!(lock.brush().is_some() && !lock.is_clay());
    let mut clay = flesh_kernel::Clay::new(rest.clone());
    clay.follow(&rest, &[vec![lock]]);
    assert!(clay.is_bare());
    assert!(Scar::lock(0.01, 0.5, &rest, &[Vec3::ZERO]).is_none());
}
