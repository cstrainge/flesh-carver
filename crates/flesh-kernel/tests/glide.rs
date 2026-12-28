//! Limbs that glide over the body they grow from.

use flesh_kernel::{
    Armature, Bone, CrossSection, Joint, JointId, Pose, Quat, Turning, Vec2, Vec3, mirrored,
};

const FACING: Vec3 = Vec3::NEG_Z;

/// A ribcage that is wider than it is deep, and a limb on its back that starts under the skin:
/// where the blade starts, the shoulder, the elbow and the hand.
fn body(side: f32) -> (Armature, [JointId; 4]) {
    let joint = |y, radius| Joint::new(Vec3::new(0.0, y, 0.0), radius, 0.03);
    let wide = Bone {
        sections: [CrossSection::new(1.5, 0.0, 0.0); 2],
        ..Bone::default()
    };
    let mut body = Armature::new("hips", joint(0.0, 0.11));
    let waist = body.grow(Armature::ROOT, "waist", joint(0.2, 0.11), wide.clone());
    let chest = body.grow(waist, "chest", joint(0.45, 0.13), wide.clone());
    body.grow(chest, "neck", joint(0.6, 0.05), wide);
    let joint = |x, y, z, radius| Joint::new(Vec3::new(side * x, y, z), radius, 0.015);
    let next = Some((chest, 0.6));
    let blade = body.sprout(waist, next, "blade", joint(0.07, 0.35, -0.08, 0.02));
    let grow =
        |body: &mut Armature, from, name, joint| body.grow(from, name, joint, Bone::default());
    let shoulder = grow(&mut body, blade, "shoulder", joint(0.17, 0.42, -0.05, 0.03));
    let elbow = grow(&mut body, shoulder, "elbow", joint(0.2, 0.15, -0.05, 0.025));
    let hand = grow(&mut body, elbow, "hand", joint(0.2, -0.1, -0.03, 0.02));
    body.set_glide(blade, 0.12);
    (body, [blade, shoulder, elbow, hand])
}

fn at(body: &Armature, pose: &Pose, joint: JointId) -> Vec3 {
    let mut places = body.joints(pose).into_iter();
    places.find(|(other, _)| *other == joint).unwrap().1
}

/// How high above the ribs a limb starts, by the flesh that is really there.
fn height(body: &Armature, pose: &Pose, joint: JointId) -> f32 {
    let mut bare = body.clone();
    bare.remove(joint);
    let flesh = bare.compile().unwrap();
    flesh.distance(at(body, pose, joint)).value
}

#[test]
fn a_blade_follows_the_ribs() {
    let (body, [blade, shoulder, ..]) = body(1.0);
    let rest = Pose::default();
    let start = at(&body, &rest, blade);
    let deep = height(&body, &rest, blade);
    for by in [
        (0.0, 0.1),
        (0.0, -0.1),
        (0.07, 0.05),
        (-0.1, 0.0),
        (0.06, -0.08),
    ] {
        let mut pose = Pose::default();
        pose.glide(blade, by.into());
        let now = at(&body, &pose, blade);
        let went = now.distance(start);
        assert!(went > 0.7 * Vec2::from(by).length(), "{by:?}: {went}");
        let off = height(&body, &pose, blade) - deep;
        assert!(off.abs() < 0.012, "{by:?}: {off}");
        // The rest of the limb goes along, and nothing stretches.
        let length = |pose: &Pose| at(&body, pose, shoulder).distance(at(&body, pose, blade));
        assert!((length(&pose) - length(&rest)).abs() < 1e-5);
        body.compile_posed(&pose).unwrap();
    }
}

#[test]
fn it_goes_no_further_than_it_may_and_never_off_the_body() {
    let (mut body, [blade, ..]) = body(1.0);
    let mut pose = Pose::default();
    pose.glide(blade, Vec2::new(0.0, 0.5));
    let given = body.settled(&pose).glided(blade);
    assert!((given.length() - 0.12).abs() < 1e-6);
    body.set_glide(blade, 5.0);
    pose.glide(blade, Vec2::new(3.0, 0.0));
    let given = body.settled(&pose).glided(blade);
    assert!(given.x > 0.1 && given.x < 0.4, "{given}");
    assert!(at(&body, &pose, blade).y < 0.8);
    body.set_glide(blade, 0.0);
    assert_eq!(body.settled(&pose).glided(blade), Vec2::ZERO);
    assert_eq!(at(&body, &pose, blade), at(&body, &Pose::default(), blade));
}

#[test]
fn the_start_of_a_limb_glides_where_it_is_pulled() {
    let (body, [blade, ..]) = body(1.0);
    let mut there = Pose::default();
    there.glide(blade, Vec2::new(0.05, 0.07));
    let to = at(&body, &there, blade);
    let pose = body.reach(&Pose::default(), blade, to, FACING);
    assert!(at(&body, &pose, blade).distance(to) < 1e-3);
    assert_eq!(pose.rotation(blade), Quat::IDENTITY);
}

#[test]
fn a_blade_helps_the_arm_to_reach() {
    let (free, [blade, _, _, hand]) = body(1.0);
    let mut fixed = free.clone();
    fixed.set_glide(blade, 0.0);
    let to = Vec3::new(0.35, 0.75, -0.02);
    let reached = |body: &Armature| body.reach(&Pose::default(), hand, to, FACING);
    let pose = reached(&free);
    // With the arm up, the blade came along although the arm could still go further.
    assert!(at(&free, &pose, hand).distance(to) < 2e-3);
    assert!(free.glides(blade));
    // A blade on its own only turns with what is before the shoulder, so pull that.
    let shoulder = free.find("shoulder").unwrap();
    let up = at(&free, &Pose::default(), shoulder) + Vec3::new(-0.02, 0.05, 0.0);
    let pose = free.reach(&Pose::default(), shoulder, up, FACING);
    assert!(pose.glided(blade).length() > 0.01, "{}", pose.glided(blade));
    let miss = |body: &Armature| {
        let pose = body.reach(&Pose::default(), shoulder, up, FACING);
        at(body, &pose, shoulder).distance(up)
    };
    assert!(miss(&free) < 2e-3 && miss(&fixed) > miss(&free));
}

#[test]
fn what_is_locked_does_not_glide() {
    let (mut body, [blade, shoulder, ..]) = body(1.0);
    body.set_turning(blade, Turning::Locked);
    let to = at(&body, &Pose::default(), shoulder) + Vec3::Y * 0.05;
    let pose = body.reach(&Pose::default(), shoulder, to, FACING);
    assert_eq!(pose.glided(blade), Vec2::ZERO);
}

#[test]
fn both_sides_glide_alike() {
    let ((left, [blade, _, _, hand]), (right, _)) = (body(1.0), body(-1.0));
    let [mut a, mut b] = [Pose::default(), Pose::default()];
    a.glide(blade, Vec2::new(0.04, 0.09));
    b.glide(blade, Vec2::new(0.04, -0.09));
    for joint in [blade, hand] {
        let [a, b] = [at(&left, &a, joint), at(&right, &b, joint)];
        assert!(mirrored(a).distance(b) < 1e-4, "{a} {b}");
    }
}

/// Nothing about it is a shoulder: a fin on a tail, which has no joint beyond its tip, and
/// which slides on a limb instead of the body.
#[test]
fn anything_glides_over_anything() {
    let (mut body, [.., elbow, hand]) = body(1.0);
    let place = body
        .joint_at_rest(elbow)
        .position
        .lerp(body.joint_at_rest(hand).position, 0.5);
    let start = Joint::new(place + Vec3::new(0.0, 0.0, 0.03), 0.008, 0.005);
    let fin = body.sprout(elbow, Some((hand, 0.5)), "fin", start);
    let tip = Joint::new(place + Vec3::new(0.0, 0.05, 0.08), 0.004, 0.005);
    body.grow(fin, "tip", tip, Bone::default());
    body.set_glide(fin, 0.05);
    let mut pose = Pose::default();
    // The arm is bent as well.
    pose.bend(elbow, Quat::from_rotation_x(1.0));
    let before = at(&body, &pose, fin);
    pose.glide(fin, Vec2::new(0.04, 0.02));
    assert!(at(&body, &pose, fin).distance(before) > 0.03);
    assert!(body.glide_rim(&pose, fin).len() > 40);
    assert!(body.ground_beneath(elbow).is_none());
}
