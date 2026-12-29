//! The hard bones inside of the flesh.

use flesh_kernel::{Armature, Field, Joint, JointId, Pose, Quat, Vec3, resized};

/// A back of five joints with an arm on it that has a muscle.
fn body() -> (Armature, Vec<JointId>, [JointId; 3]) {
    let mut body = Armature::new("spine.0", Joint::new(Vec3::ZERO, 0.1, 0.02));
    let mut spine = vec![body.find("spine.0").unwrap()];
    for i in 1..5 {
        let at = Vec3::new(0.0, 0.15 * i as f32, 0.01 * (i * i) as f32);
        let before = *spine.last().unwrap();
        let joint = Joint::new(at, 0.1, 0.02);
        spine.push(body.grow(before, format!("spine.{i}"), joint, Default::default()));
    }
    let side = Vec3::new(0.1, 0.5, 0.1);
    let shoulder = body.sprout(
        spine[3],
        Some((spine[4], 0.4)),
        "arm.0",
        Joint::new(side, 0.05, 0.01),
    );
    let at = |x: f32| Joint::new(side + x * Vec3::X, 0.05, 0.01);
    let belly = body.grow(shoulder, "arm.1/belly", at(0.12), Default::default());
    let elbow = body.grow(belly, "arm.1", at(0.3), Default::default());
    let wrist = body.grow(elbow, "arm.2", at(0.6), Default::default());
    body.add_muscle(belly, wrist, 1.0);
    (body, spine, [shoulder, elbow, wrist])
}

fn bones(body: &Armature, pose: &Pose) -> Field {
    body.compile_bones(pose, &body.compile_posed(pose).unwrap())
}

fn bent(spine: &[JointId], [shoulder, elbow, _]: [JointId; 3]) -> Pose {
    let mut pose = Pose::default();
    for joint in &spine[1..4] {
        pose.bend(*joint, Quat::from_rotation_x(0.4));
    }
    pose.bend(shoulder, Quat::from_rotation_z(0.5));
    pose.bend(elbow, Quat::from_rotation_y(1.4));
    pose
}

#[test]
fn every_limb_has_a_pole_that_stays_within_its_flesh() {
    let (body, spine, arm) = body();
    for pose in [Pose::default(), bent(&spine, arm)] {
        let flesh = body.compile_posed(&pose).unwrap();
        let bones = body.compile_bones(&pose, &flesh);
        for (joint, at) in body.joints(&pose) {
            let name = body.name(joint);
            assert!(bones.part(name).is_some() || name == "spine.0", "{name}");
            // The muscle goes up from the bone, and the bone stays.
            if !body.is_belly(joint) {
                assert!(bones.distance(at).value < 0.0, "{name}");
            }
        }
        for part in bones.parts() {
            for t in [0.0, 0.3, 0.7, 1.0] {
                for around in 0..8 {
                    let (p, _) = part.posed.skin_at(t, around as f32 * 0.8);
                    assert!(flesh.bare_skin(p) < 0.0, "{} sticks out", part.name);
                }
            }
        }
    }
}

#[test]
fn a_bone_stays_straight_where_its_muscle_bulges() {
    let (body, spine, arm) = body();
    let bones = bones(&body, &bent(&spine, arm));
    let [to_belly, on] = ["arm.1/belly", "arm.1"].map(|name| &bones.part(name).unwrap().posed);
    let ways = [to_belly, on].map(|bone| (bone.end() - bone.start()).normalize());
    assert!(ways[0].dot(ways[1]) > 0.9999, "{ways:?}");
    assert!(to_belly.end().distance(on.start()) < 1e-5);
}

#[test]
fn bones_can_be_thicker_and_flat() {
    let (mut body, spine, _) = body();
    let far = |body: &Armature, way: Vec3| {
        let bones = bones(body, &Pose::default());
        let middle = 0.5 * (Vec3::new(0.0, 0.15, 0.01) + Vec3::new(0.0, 0.3, 0.04));
        bones.distance(middle + 0.2 * way).value
    };
    let thin = far(&body, Vec3::X);
    for joint in &spine {
        body.set_core(*joint, Some(0.8));
    }
    assert!((thin - far(&body, Vec3::X) - 0.04).abs() < 2e-3);
    for joint in &spine {
        body.set_core_aspect(*joint, 3.0);
    }
    assert!(far(&body, Vec3::X) < far(&body, Vec3::Z) - 0.05);
}

#[test]
fn segments_share_the_limb_and_keep_apart() {
    let (mut body, spine, arm) = body();
    body.set_segments("spine", &[1.0; 12]);
    for pose in [Pose::default(), bent(&spine, arm)] {
        let bones = bones(&body, &pose);
        let vertebra = |i: usize| &bones.part(&format!("spine/{i}")).unwrap().posed;
        assert!(bones.part("spine.2").is_none() && bones.part("arm.2").is_some());
        for i in 0..12 {
            let own = vertebra(i);
            let middle = 0.5 * (own.start() + own.end());
            assert!(own.distance(middle).value < -0.01);
            for other in (0..12).filter(|other| *other != i) {
                assert!(
                    vertebra(other).distance(middle).value > 0.0,
                    "{i} in {other}"
                );
            }
        }
        // Each is turned a little from the one before it, and none a lot.
        for i in 1..12 {
            let [a, b] = [i - 1, i].map(|i| vertebra(i).frame()[2]);
            assert!(a.angle_between(b) < 0.35, "{}", a.angle_between(b));
        }
    }
    body.set_segments("spine", &[1.0]);
    assert!(bones(&body, &Pose::default()).part("spine.2").is_some());
}

#[test]
fn a_segment_grows_at_the_cost_of_its_neighbors() {
    let before = [1.0; 9];
    let now = resized(&before, 4, 1.8, 0.2);
    assert!((now.iter().sum::<f32>() - 9.0).abs() < 1e-4);
    assert!((now[4] - 1.8).abs() < 1e-5);
    assert!(now[3] < now[2] && now[2] < now[1] && now[0] < 1.0);
    assert!((now[3] - now[5]).abs() < 1e-6);
    // However far it is pulled, nobody vanishes.
    let most = resized(&before, 0, 100.0, 0.2);
    assert!((most.iter().sum::<f32>() - 9.0).abs() < 1e-3);
    assert!(
        most[1..].iter().all(|long| (long - 0.2).abs() < 1e-4),
        "{most:?}"
    );
    let least = resized(&before, 8, 0.0, 0.2);
    assert!((least[8] - 0.2).abs() < 1e-5 && least[7] > least[6]);
    assert!((least.iter().sum::<f32>() - 9.0).abs() < 1e-4);
}
