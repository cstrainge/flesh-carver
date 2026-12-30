//! A twist that is spread along the limb before the joint.

use std::sync::Arc;

use flesh_kernel::{
    Armature, Bone, Brush, Clay, Contour, CrossSection, Field, Follow, Joint, JointId, Plate, Pose,
    Quat, Scar, Shaped, TaperedCapsule, Turning, Vec3,
};

/// Shoulder, elbow, wrist and hand in a row along x, all of them flat.
fn arm() -> (Armature, [JointId; 3]) {
    let joint = |x| Joint::new(Vec3::new(x, 0.0, 0.0), 0.05, 0.02);
    let flat = || Bone {
        sections: [CrossSection::new(1.6, 0.0, 0.0); 2],
        ..Bone::default()
    };
    let mut arm = Armature::new("shoulder", joint(0.0));
    let elbow = arm.grow(Armature::ROOT, "elbow", joint(0.4), flat());
    let wrist = arm.grow(elbow, "wrist", joint(0.8), flat());
    let hand = arm.grow(wrist, "hand", joint(1.0), flat());
    (arm, [elbow, wrist, hand])
}

fn twisted(joint: JointId, angle: f32) -> Pose {
    let mut pose = Pose::default();
    pose.bend(joint, Quat::from_rotation_x(angle));
    pose
}

/// How far a point in front of a bone has gone around it, `t` along that.
fn turned(field: &Field, bone: &str, t: f32) -> f32 {
    let part = field.part(bone).unwrap();
    let at = part.rest.start().lerp(part.rest.end(), t);
    let on = part.posed.start().lerp(part.posed.end(), t);
    let out = part.to_posed(at + Vec3::Z * 0.06) - on;
    (-out.y).atan2(out.z)
}

#[test]
fn a_twist_spreads_along_the_limb_before_it() {
    let (mut arm, [_, wrist, _]) = arm();
    let field = arm.compile_posed(&twisted(wrist, 1.2)).unwrap();
    for t in [0.0, 0.25, 0.5, 1.0] {
        let turned = turned(&field, "wrist", t);
        assert!((turned - 1.2 * t).abs() < 1e-3, "{turned} at {t}");
    }
    assert_eq!(turned(&field, "elbow", 1.0), 0.0);
    assert!((turned(&field, "hand", 0.0) - 1.2).abs() < 1e-3);

    arm.set_wring(wrist, 0.5);
    let field = arm.compile_posed(&twisted(wrist, 1.2)).unwrap();
    assert!((turned(&field, "wrist", 1.0) - 0.6).abs() < 1e-3);
    arm.set_wring(wrist, 0.0);
    let field = arm.compile_posed(&twisted(wrist, 1.2)).unwrap();
    assert_eq!(turned(&field, "wrist", 1.0), 0.0);
}

#[test]
fn a_bend_does_not_wring() {
    let (arm, [_, wrist, _]) = arm();
    let mut pose = Pose::default();
    pose.bend(
        wrist,
        Quat::from_rotation_z(1.3) * Quat::from_rotation_y(0.2),
    );
    let field = arm.compile_posed(&pose).unwrap();
    assert!(turned(&field, "wrist", 1.0).abs() < 0.2);
    // Folded back on itself, nothing says how far it is twisted, and nothing jumps.
    for i in 0..60 {
        let turn = |i: i32| {
            let mut pose = Pose::default();
            let fold = Quat::from_rotation_z(2.6 + i as f32 * 0.02);
            pose.bend(wrist, fold * Quat::from_rotation_x(0.4));
            turned(&arm.compile_posed(&pose).unwrap(), "wrist", 1.0)
        };
        let step = (turn(i + 1) - turn(i)).abs();
        assert!(step < 0.15, "{step} at {i}");
    }
}

#[test]
fn an_elbow_does_not_wring_but_a_wrist_does() {
    let (mut arm, [elbow, wrist, _]) = arm();
    for (joint, follows) in [(elbow, false), (wrist, true)] {
        let turning = Turning::Hinge {
            way: 0.0,
            range: [-1.0, 1.0],
            give: [0.0; 2],
            twist: Turning::even(1.5),
            follows,
        };
        arm.set_turning(joint, turning);
        assert_eq!(arm.can_wring(joint), follows);
        let name = arm.name(joint).to_owned();
        let field = arm.compile_posed(&twisted(joint, 1.0)).unwrap();
        let turned = turned(&field, &name, 1.0);
        assert!((turned - f32::from(u8::from(follows))).abs() < 1e-3);
    }
}

/// An elbow that bends one way and twists all that is beyond it.
fn elbow_hinge() -> Turning {
    Turning::Hinge {
        way: 0.0,
        range: [-1.5, 1.5],
        give: [0.0; 2],
        twist: Turning::even(1.5),
        follows: false,
    }
}

#[test]
fn an_elbow_wrings_the_limb_beyond_it() {
    let (mut arm, [elbow, wrist, _]) = arm();
    arm.set_turning(elbow, elbow_hinge());
    assert!(arm.wrings_beyond(elbow) && !arm.wrings_beyond(wrist));
    let field = arm.compile_posed(&twisted(elbow, 1.2)).unwrap();
    for t in [0.0, 0.25, 0.5, 1.0] {
        let turned = turned(&field, "wrist", t);
        assert!((turned - 1.2 * t).abs() < 1e-3, "{turned} at {t}");
    }
    assert!((turned(&field, "hand", 0.5) - 1.2).abs() < 1e-3);

    // With the twist of the wrist on top.
    let mut pose = twisted(elbow, 0.8);
    pose.bend(wrist, Quat::from_rotation_x(0.6));
    let both = arm.compile_posed(&pose).unwrap();
    assert!((turned(&both, "wrist", 0.5) - 0.7).abs() < 1e-3);
    assert!((turned(&both, "hand", 0.5) - 1.4).abs() < 1e-3);

    // Bent as well, the two sides still agree on how the flesh is turned at the joint.
    let bend = Quat::from_rotation_y(-1.0);
    let mut pose = Pose::default();
    pose.bend(elbow, bend * Quat::from_rotation_x(1.2));
    let bent = arm.compile_posed(&pose).unwrap();
    let part = bent.part("wrist").unwrap();
    let start = part.rest.start();
    let out = part.to_posed(start + Vec3::Y * 0.05) - part.to_posed(start);
    assert!((out.normalize() - Vec3::Y).length() < 1e-2, "{out}");

    arm.set_wring(elbow, 0.0);
    let field = arm.compile_posed(&twisted(elbow, 1.2)).unwrap();
    assert!((turned(&field, "wrist", 0.0) - 1.2).abs() < 1e-3);
}

#[test]
fn a_twisted_elbow_leaves_no_step() {
    let (mut arm, [elbow, ..]) = arm();
    arm.set_turning(elbow, elbow_hinge());
    // How much the skin jumps between places a millimeter apart, all around the joint.
    let steepest = |arm: &Armature| {
        let field = arm.compile_posed(&twisted(elbow, 1.2)).unwrap();
        let mut worst = 0.0_f32;
        for around in 0..24 {
            let angle = around as f32 * std::f32::consts::TAU / 24.0;
            let out = Vec3::new(0.0, angle.sin(), angle.cos());
            let height = |x: f32| {
                let mut far = 0.15;
                for _ in 0..200 {
                    far -= field.distance(Vec3::X * x + out * far).value;
                }
                far
            };
            for i in 0..100 {
                let x = 0.35 + 0.001 * i as f32;
                worst = worst.max((height(x + 0.001) - height(x)).abs() / 0.001);
            }
        }
        worst
    };
    let wound = steepest(&arm);
    arm.set_wring(elbow, 0.0);
    let stepped = steepest(&arm);
    assert!(wound < 0.4 * stepped, "{wound} against {stepped}");
}

#[test]
fn a_muscle_does_not_stop_it() {
    let (mut arm, [elbow, ..]) = arm();
    let joint = |x| Joint::new(Vec3::new(x, 0.0, 0.0), 0.05, 0.02);
    let mut arm2 = Armature::new("shoulder", joint(0.0));
    let belly = arm2.grow(Armature::ROOT, "belly", joint(0.1), Bone::default());
    let elbow2 = arm2.grow(belly, "elbow", joint(0.4), Bone::default());
    let wrist = arm2.grow(elbow2, "wrist", joint(0.8), Bone::default());
    arm2.add_muscle(belly, wrist, 1.0);
    let field = arm2.compile_posed(&twisted(elbow2, 1.0)).unwrap();
    assert!((turned(&field, "belly", 1.0) - 0.25).abs() < 1e-3);
    assert!((turned(&field, "elbow", 0.0) - 0.25).abs() < 1e-3);
    assert!((turned(&field, "elbow", 1.0) - 1.0).abs() < 1e-3);
    // Nor does a joint that is locked.
    arm.set_turning(elbow, Turning::Locked);
    let wrist = arm.find("wrist").unwrap();
    let field = arm.compile_posed(&twisted(wrist, 1.0)).unwrap();
    assert!((turned(&field, "elbow", 1.0) - 0.5).abs() < 1e-3);
    assert!((turned(&field, "wrist", 0.0) - 0.5).abs() < 1e-3);
}

#[test]
fn what_sits_on_the_limb_goes_along() {
    let (mut arm, [elbow, wrist, _]) = arm();
    let at = |z| Joint::new(Vec3::new(0.6, 0.0, z), 0.02, 0.01);
    let base = arm.sprout(elbow, Some((wrist, 0.5)), "base", at(0.05));
    let tip = arm.grow(base, "tip", at(0.2), Bone::default());
    let rest = arm.compile().unwrap();
    let stroke: Vec<Vec3> = (0..40)
        .filter_map(|i| {
            let angle = std::f32::consts::TAU * i as f32 / 40.0;
            let (y, x) = angle.sin_cos();
            rest.raycast(Vec3::new(0.5 + 0.03 * x, 0.03 * y, 1.0), -Vec3::Z)
        })
        .collect();
    let plate = Plate::drawn("plate", &rest, &stroke).unwrap();
    let home = plate.home.clone();
    arm.add_plate(plate);
    assert_eq!(&*home, "wrist");
    let pose = twisted(wrist, 1.0);
    let field = arm.compile_posed(&pose).unwrap();
    let places = arm.joints(&pose);
    let tip = places.iter().find(|(id, _)| *id == tip).unwrap().1;
    let around = (-tip.y).atan2(tip.z);
    assert!((around - 0.5).abs() < 1e-3, "{around}");
    let plate = &field.plates()[0];
    let around = (-plate.center.y).atan2(plate.center.z);
    assert!((around - 0.25).abs() < 0.05, "{around}");
    // It can still be dragged to a place.
    let to = Vec3::new(0.7, -0.1, 0.1);
    let id = arm.find("tip").unwrap();
    let mut dragged = arm.clone();
    dragged.move_joint(&pose, id, to, Follow::Nothing);
    let places = dragged.joints(&pose);
    let now = places.iter().find(|(other, _)| *other == id).unwrap().1;
    assert!(now.distance(to) < 1e-4);
}

#[test]
fn sculpting_goes_along() {
    let (arm, [_, wrist, _]) = arm();
    let rest = arm.compile().unwrap();
    let mut clay = Clay::new(rest.clone());
    let mut stroke = Scar::sculpting(Brush::Clay, 0.03, 1.0);
    for i in 0..30 {
        let from = Vec3::new(0.45 + 0.01 * i as f32, 0.0, 1.0);
        stroke.extend(clay.bind(rest.raycast(from, -Vec3::Z).unwrap()));
    }
    clay.add(&[stroke]);
    let mut field = arm.compile_posed(&twisted(wrist, 1.4)).unwrap();
    field.set_clay(Some(Arc::new(clay)));
    let coat = field.coat().unwrap();
    let part = field.part("wrist").unwrap();
    for i in 1..8 {
        let p = Vec3::new(0.4 + 0.05 * i as f32, 0.01, 0.055);
        let back = coat.to_mold(part.to_posed(p), rest.distance(p).value);
        assert!(back.unwrap().distance(p) < 2e-3, "{p} came from {back:?}");
    }
}

#[test]
fn the_distance_is_never_too_steep() {
    let sections = [
        CrossSection::new(2.0, 0.3, 0.2),
        CrossSection::new(0.6, 0.0, 0.0),
    ];
    let bone = |wring| {
        let radii = [0.06, 0.04];
        TaperedCapsule::new(
            Vec3::ZERO,
            Vec3::X * 0.3,
            radii[0],
            radii[1],
            Vec3::Z,
            sections,
        )
        .wrung(wring)
    };
    for wring in [[0.0, 3.1], [-0.5, 1.5], [0.4, 0.4]] {
        let bone = bone(wring);
        let mut steepest = 0.0f32;
        for i in 0..20_000 {
            let spread = |step: f64| (f64::from(i) * step).fract() as f32 - 0.5;
            let p = Vec3::new(
                0.15 + 0.5 * spread(0.8191725),
                0.3 * spread(0.6710436),
                0.3 * spread(0.5497005),
            );
            let there = bone.distance(p).value;
            if there < 0.0 {
                continue;
            }
            let h = 1e-3;
            let along = |e: Vec3| bone.distance(p + e * h).value - bone.distance(p - e * h).value;
            let slope = Vec3::new(along(Vec3::X), along(Vec3::Y), along(Vec3::Z));
            steepest = steepest.max(slope.length() / (2.0 * h));
        }
        assert!(steepest <= bone.slope_bound(), "{steepest} for {wring:?}");
    }
}

#[test]
fn flesh_of_any_shape_goes_on_across_a_twisted_elbow() {
    let spokes = 8;
    let numbers = (0..9 * spokes).map(|i| 1.0 + 0.3 * ((i % spokes) as f32 * 1.7).sin());
    let contour = Contour::new(numbers.collect(), spokes).unwrap();
    let joint = |at| Joint::new(at, 0.05, 0.02);
    let bone = |span| Bone {
        shaped: Some(Shaped {
            contour: contour.clone(),
            span,
        }),
        ..Bone::default()
    };
    // The limb already has a bend in it at rest.
    let knee = Vec3::new(0.4, 0.0, 0.0);
    let end = Vec3::new(0.7, 0.25, 0.0);
    let mut arm = Armature::new("shoulder", joint(Vec3::ZERO));
    let elbow = arm.grow(Armature::ROOT, "elbow", joint(knee), bone([0.0, 0.5]));
    arm.grow(elbow, "wrist", joint(end), bone([0.5, 1.0]));
    arm.set_turning(elbow, elbow_hinge());
    let along = (end - knee).normalize();
    // How far the skin at the end of one bone is from that at the start of the next.
    let gap = |arm: &Armature, angle: f32| {
        let mut pose = Pose::default();
        pose.bend(elbow, Quat::from_axis_angle(along, angle));
        let field = arm.compile_posed(&pose).unwrap();
        let ends = ["elbow", "wrist"].map(|name| field.part(name).unwrap().posed.clone());
        let around = (0..24).map(|i| i as f32 * std::f32::consts::TAU / 24.0);
        let gaps = around.map(|a| {
            let (here, _) = ends[0].skin_at(1.0, a);
            here.distance(ends[1].skin_at(0.0, a).0)
        });
        gaps.fold(0.0, f32::max)
    };
    for angle in [0.0, 0.6, 1.2, -1.2] {
        let gap = gap(&arm, angle);
        assert!(gap < 1e-4, "{gap} at {angle}");
    }
    arm.set_wring(elbow, 0.0);
    assert!(gap(&arm, 1.2) > 0.01);
}

#[test]
fn a_curved_limb_stays_smooth_across_a_twisted_elbow() {
    let joint = |at| Joint::new(at, 0.05, 0.02);
    let bone = || Bone {
        is_curved: true,
        ..Bone::default()
    };
    let knee = Vec3::new(0.4, 0.0, 0.0);
    let end = Vec3::new(0.7, 0.25, 0.0);
    let mut arm = Armature::new("arm.0", joint(Vec3::ZERO));
    let elbow = arm.grow(Armature::ROOT, "arm.1", joint(knee), bone());
    arm.grow(elbow, "arm.2", joint(end), bone());
    arm.set_turning(elbow, elbow_hinge());
    // How far the line in the middle turns right at the elbow.
    let kink = |arm: &Armature| {
        let mut pose = Pose::default();
        pose.bend(elbow, Quat::from_axis_angle((end - knee).normalize(), 1.2));
        let field = arm.compile_posed(&pose).unwrap();
        let [before, after] = ["arm.1", "arm.2"].map(|name| &field.part(name).unwrap().posed);
        let into = before.middle(1.0) - before.middle(0.99);
        into.angle_between(after.middle(0.01) - after.middle(0.0))
    };
    let wound = kink(&arm);
    assert!(wound < 0.03, "{wound}");
    arm.set_wring(elbow, 0.0);
    assert!(kink(&arm) > 0.2);
}
