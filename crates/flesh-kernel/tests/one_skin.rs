//! Skin of shaped limbs that bends as one piece.

use flesh_kernel::{
    Armature, Bone, Contour, Field, Head, HeadMap, Joint, JointId, Mouth, Pose, Quat, Shaped,
    Strap, Turning, Vec3,
};

/// A limb along Y whose three bones share one contour, with an oval, uneven outline.
fn limb() -> (Armature, [JointId; 2]) {
    let spokes = 12;
    let numbers = (0..9 * spokes).map(|i| {
        let around = (i % spokes) as f32 / spokes as f32 * std::f32::consts::TAU;
        let along = (i / spokes) as f32 / 8.0;
        1.0 + 0.25 * (2.0 * around).cos() + 0.1 * (6.0 * along).sin()
    });
    let contour = Contour::new(numbers.collect(), spokes).unwrap();
    let joint = |y| Joint::new(Vec3::Y * y, 0.06, 0.0);
    let bone = |from: f32| Bone {
        shaped: Some(Shaped {
            contour: contour.clone(),
            span: [from / 3.0, (from + 1.0) / 3.0],
        }),
        ..Bone::default()
    };
    let mut body = Armature::new("hip", joint(0.0));
    let knee = body.grow(Armature::ROOT, "knee", joint(0.3), bone(0.0));
    let ankle = body.grow(knee, "ankle", joint(0.6), bone(1.0));
    body.grow(ankle, "toe", joint(0.8), bone(2.0));
    (body, [knee, ankle])
}

fn bent(body: &Armature, joints: [JointId; 2], angles: [f32; 2]) -> Field {
    let mut pose = Pose::default();
    for (joint, angle) in joints.into_iter().zip(angles) {
        pose.bend(joint, Quat::from_rotation_x(angle));
    }
    body.compile_posed(&pose).unwrap()
}

fn volume(field: &Field) -> f32 {
    let (low, high) = field.bounding_box();
    let edge = 0.008;
    let count = ((high - low) / edge).ceil().as_uvec3();
    let mut inside = 0;
    for x in 0..count.x {
        for y in 0..count.y {
            for z in 0..count.z {
                let p = low + (Vec3::new(x as f32, y as f32, z as f32) + 0.5) * edge;
                inside += usize::from(field.distance(p).value < 0.0);
            }
        }
    }
    inside as f32 * edge.powi(3)
}

#[test]
fn only_a_bent_body_needs_it() {
    let (body, joints) = limb();
    assert!(body.compile().unwrap().one_skin().is_none());
    assert!(bent(&body, joints, [0.0, 0.0]).one_skin().is_none());
    assert!(bent(&body, joints, [0.5, 0.0]).one_skin().is_some());
}

#[test]
fn a_bent_limb_keeps_its_flesh() {
    let (body, joints) = limb();
    let rest = volume(&body.compile().unwrap());
    for angles in [[0.6, 0.0], [1.4, -0.7], [2.2, 0.4]] {
        let now = volume(&bent(&body, joints, angles));
        assert!(
            (now / rest - 1.0).abs() < 0.12,
            "{angles:?}: {now} instead of {rest}"
        );
    }
}

/// Follows lines through the body. Where the distance jumps, the skin has a hole or a flap.
#[test]
fn the_skin_has_no_tears() {
    let (body, joints) = limb();
    for angles in [[0.6, 0.0], [1.4, -0.7], [2.2, 0.4]] {
        let field = bent(&body, joints, angles);
        let (center, radius) = field.bounding_sphere();
        let step = 0.0005;
        let mut steepest = (0.0, Vec3::ZERO);
        for line in 0..150 {
            let spread = |by: f32| (line as f32 * by).fract() - 0.5;
            let from = center + Vec3::new(0.15 * spread(0.618), 1.6 * radius * spread(0.755), 0.0);
            let way = Vec3::new(0.3 * spread(0.57), 0.6 * spread(0.41), 1.0).normalize();
            let count = (2.0 * radius / step) as usize;
            let mut before = f32::NAN;
            for i in 0..count {
                let p = from + way * (i as f32 * step - radius);
                let now = field.distance(p).value;
                // Only what is seen counts.
                if now.min(before).abs() < 0.01 && now * before <= 0.0 {
                    let steep = (now - before).abs() / step;
                    if steep > steepest.0 {
                        steepest = (steep, p);
                    }
                }
                before = now;
            }
        }
        assert!(steepest.0 < 3.0, "{angles:?}: {steepest:?}");
    }
}

#[test]
fn what_is_left_of_it_still_bends_as_one_piece() {
    let (body, joints) = limb();
    let field = bent(&body, joints, [1.2, 0.0]);
    let names: Vec<_> = field.parts().iter().map(|part| part.name.clone()).collect();
    let far_end = names.last().unwrap();
    let left = field.only(|name| name != &**far_end).unwrap();
    assert!(left.one_skin().is_some());
    // Around the knee, which is nowhere near what is gone.
    for i in 0..60 {
        let turn = Quat::from_rotation_y(i as f32) * Quat::from_rotation_x(0.7 * i as f32);
        let p = Vec3::Y * 0.3 + turn * Vec3::X * (0.02 + 0.0015 * i as f32);
        let [whole, less] = [&field, &left].map(|field| field.distance(p).value);
        assert!((whole - less).abs() < 1e-4, "{whole} is now {less} at {p}");
    }
}

#[test]
fn muscles_lie_on_it_as_wholes() {
    let (mut body, joints) = limb();
    body.add_muscle(joints[0], joints[1], 1.0);
    // Fingers that only touch each other are drawn in groups while nothing is bent.
    for x in [-0.025, 0.025] {
        let root = Joint::new(Vec3::new(x, 0.7, 0.0), 0.02, 0.02);
        let root = body.grow(joints[1], format!("root{x}"), root, Bone::default());
        let tip = Joint::new(Vec3::new(x, 1.0, 0.0), 0.02, 0.0);
        body.grow(root, format!("tip{x}"), tip, Bone::default());
    }
    assert!(body.compile().unwrap().groups().len() > 1);
    let field = bent(&body, joints, [0.0, 0.6]);
    let members: Vec<_> = field.groups().iter().flatten().collect();
    assert_eq!(members.len(), field.parts().len());
    assert!(members.iter().all(|member| member.span == [0.0, 1.0]));

    let flesh = body.compile().unwrap();
    let ends = [0.05, 0.27].map(|y| flesh.settle_at_rest(Vec3::new(0.0, y, 0.09)));
    let mut strap = Strap::between("soft", &flesh, ends).unwrap();
    strap.bulges[0].radius = 0.04;
    strap.soft = 1.0;
    body.add_strap(strap);
    let field = bent(&body, joints, [0.0, 0.6]);
    // The skin under a muscle counts as far as the muscle melts into it.
    // Further out it is only known how far it is at least.
    let far = 0.5 * field.one_skin().unwrap().far();
    for i in 0..60 {
        let out = Quat::from_rotation_y(i as f32 * 0.4) * Vec3::X;
        let along = |step: i32| Vec3::Y * 0.004 * i as f32 + out * 0.001 * step as f32;
        let away = |step| field.distance(along(step)).value;
        for step in 20..110 {
            let jump = (away(step + 1) - away(step)).abs();
            assert!(
                away(step) > far || jump < 0.002,
                "{jump} at {}",
                along(step)
            );
        }
    }
}

/// A wide body with a head on a thin bone, and a thin ear beside the head.
#[test]
fn an_ear_goes_with_its_head_whether_that_has_a_mouth_or_not() {
    let middle = Vec3::Y * 0.6;
    let mut body = Armature::new("hip", Joint::new(Vec3::ZERO, 0.2, 0.0));
    let round = Shaped {
        contour: Contour::new(vec![1.0; 24], 12).unwrap(),
        span: [0.0, 1.0],
    };
    let chest = Bone {
        shaped: Some(round),
        ..Bone::default()
    };
    let neck = body.grow(Armature::ROOT, "neck", Joint::new(middle, 0.2, 0.0), chest);
    let thin = |place: Vec3, radius: f32| Joint::new(place, radius, 0.0);
    let skull = thin(Vec3::Y * 0.66, 0.01);
    let skull = body.grow(neck, "skull", skull, Bone::default());
    let crown = thin(Vec3::Y * 0.85, 0.01);
    body.grow(skull, "crown", crown, Bone::default());
    body.add_head(Head {
        name: "head".into(),
        home: "crown".into(),
        map: HeadMap::new(vec![0.3; 25], 5, [0.3, 0.3]).unwrap(),
        overhang: Head::OVERHANG,
        up: Vec3::Z,
        softness: 0.1,
        mouth: None,
    });
    let [root, tip] = [Vec3::new(0.05, 0.75, 0.0), Vec3::new(0.13, 0.83, 0.0)];
    let ear = body.grow(neck, "ear", thin(root, 0.002), Bone::default());
    body.grow(ear, "tip", thin(tip, 0.002), Bone::default());

    let turn = Quat::from_rotation_x(0.6);
    let mut pose = Pose::default();
    pose.bend(neck, turn);
    for mouth in [None, Some(Mouth::default())] {
        body.head_mut("head").unwrap().mouth = mouth;
        let field = body.compile_posed(&pose).unwrap();
        for t in [0.6, 0.8, 0.95] {
            let was = root.lerp(tip, t);
            let is = middle + turn * (was - middle);
            let [was, is] = [was, is].map(|p| field.distance(p).value);
            assert!(is < 0.0 && was > 0.01, "{t} {was} {is} {}", mouth.is_some());
        }
    }
}

/// A knee that twists the limb beyond it leaves the flesh behind where that starts, and it
/// catches up along the way.
#[test]
fn skin_winds_along_a_limb_that_its_joint_twists() {
    let (mut body, [knee, ankle]) = limb();
    body.set_turning(
        knee,
        Turning::Hinge {
            way: 0.0,
            range: [-2.0, 2.0],
            give: [0.0; 2],
            twist: Turning::even(1.5),
            follows: false,
        },
    );
    assert!(body.wrings_beyond(knee));
    let rest = body.compile().unwrap();
    let mut pose = Pose::default();
    pose.bend(knee, Quat::from_rotation_y(1.2));
    // Something else has to bend too, or it is only the limb that turns.
    pose.bend(ankle, Quat::from_rotation_x(0.5));
    let field = body.compile_posed(&pose).unwrap();
    assert!(field.one_skin().is_some());
    // Where the outline is widest, seen along the limb.
    let widest = |field: &Field, y: f32| {
        let away = |i: usize| {
            let angle = (i as f32 * 0.5).to_radians();
            let way = Vec3::new(angle.sin(), 0.0, angle.cos());
            let mut far = 0.0;
            for _ in 0..60 {
                far -= field.distance(Vec3::Y * y + way * far).value;
            }
            (far, angle)
        };
        (0..360)
            .map(away)
            .fold((0.0, 0.0), |a, b| if b.0 > a.0 { b } else { a })
            .1
    };
    for (y, wound) in [(0.32, 0.08), (0.39, 0.36), (0.45, 0.6)] {
        let turned = widest(&field, y) - widest(&rest, y);
        let turned = turned.sin().atan2(turned.cos());
        assert!(
            (turned - wound).abs() < 0.12,
            "{turned} instead of {wound} at {y}"
        );
    }
}
