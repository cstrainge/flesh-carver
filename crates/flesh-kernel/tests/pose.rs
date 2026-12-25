//! What has to survive when a creature moves: coordinates, shares and detail.

use std::{f32::consts::FRAC_PI_2, sync::Arc};

use flesh_kernel::{
    Armature, Bone, Coords, CrossSection, Detail, Field, Follow, Joint, JointId, Part, Pose, Quat,
    TaperedCapsule, Vec3, smooth_min,
};

#[track_caller]
fn assert_near(actual: f32, expected: f32, tolerance: f32) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "expected {expected}, got {actual}"
    );
}

/// Points on a grid that covers `field` and a margin around it.
fn grid(field: &Field, steps: usize) -> impl Iterator<Item = Vec3> {
    let (center, radius) = field.bounding_sphere();
    let at = move |i: usize| (i as f32 / (steps - 1) as f32 * 2.0 - 1.0) * radius * 1.2;
    (0..steps * steps * steps).map(move |i| {
        center + Vec3::new(at(i % steps), at(i / steps % steps), at(i / steps / steps))
    })
}

/// Two 30 cm bones in a line, 45 mm thick at the elbow.
fn arm(softness: f32, bone: Bone) -> (Armature, JointId, JointId) {
    let joint = |x, radius| Joint::new(Vec3::new(x, 0.0, 0.0), radius, softness);
    let mut arm = Armature::new("shoulder", joint(-0.3, 0.055));
    let elbow = arm.grow(Armature::ROOT, "elbow", joint(0.0, 0.045), bone);
    let wrist = arm.grow(elbow, "wrist", joint(0.3, 0.035), bone);
    (arm, elbow, wrist)
}

fn shaped() -> Bone {
    Bone {
        front: Vec3::new(0.2, 0.3, 1.0),
        sections: [
            CrossSection::new(1.6, 0.8, 0.0),
            CrossSection::new(0.7, 0.1, 0.6),
        ],
        elasticity: 1.0,
    }
}

#[test]
fn coordinates_lead_back_to_the_same_point() {
    let bone = shaped();
    let capsule = TaperedCapsule::new(
        Vec3::ZERO,
        Vec3::new(0.2, 1.0, 0.1),
        0.3,
        0.15,
        bone.front,
        bone.sections,
    );
    let field = arm(0.04, bone).0.compile().unwrap();
    for p in grid(&field, 12).map(|p| p * 3.0) {
        let coords = capsule.coords(p);
        assert!(capsule.point(coords).distance(p) < 1e-5);
        assert_near(coords.direction.length(), 1.0, 1e-5);
        assert_eq!(coords.height, capsule.distance(p).value);
    }
    // Two points on the end cap that an angle around the bone cannot tell apart.
    let [_, along, front] = capsule.frame();
    let on_cap =
        |tilt: f32| capsule.coords(capsule.end() + (along * tilt.cos() + front * tilt.sin()) * 0.4);
    assert_eq!(on_cap(0.2).t, on_cap(0.6).t);
    assert!(on_cap(0.2).direction.distance(on_cap(0.6).direction) > 0.3);
}

#[test]
fn shares_add_up_and_split_evenly_at_the_joint() {
    let (arm, elbow, _) = arm(0.04, Bone::default());
    let field = arm
        .compile_posed(Pose::default().bend(elbow, Quat::from_rotation_z(FRAC_PI_2)))
        .unwrap();
    for p in grid(&field, 16) {
        for width in [0.0, 0.1] {
            let sum: f32 = field.weights(p, width).iter().map(|(_, share)| share).sum();
            assert_near(sum, 1.0, 1e-5);
        }
    }
    let shares = field.weights(Vec3::new(0.05, -0.05, 0.0), 0.0);
    let names: Vec<&str> = shares.iter().map(|(part, _)| &*part.name).collect();
    assert_eq!(names, ["elbow", "wrist"]);
    let far = field.weights(Vec3::new(-0.25, 0.06, 0.0), 0.0);
    assert_eq!((far.len(), far[0].1), (1, 1.0));
}

#[test]
fn skipping_far_bones_changes_nothing() {
    // A chain of nearby bones, each soft enough to reach well past the next.
    let mut armature = Armature::new("0", Joint::new(Vec3::ZERO, 0.05, 0.2));
    let mut last = Armature::ROOT;
    for i in 1..9 {
        let at = Vec3::new(i as f32 * 0.1, (i % 2) as f32 * 0.12, (i % 3) as f32 * 0.08);
        let joint = Joint::new(at, 0.05, 0.02 * (i % 4) as f32);
        last = armature.grow(last, i.to_string(), joint, shaped());
    }
    let field = armature.compile().unwrap();
    for p in grid(&field, 24) {
        let every_bone =
            field.parts()[1..]
                .iter()
                .fold(field.parts()[0].distance(p), |total, part| {
                    smooth_min(
                        total,
                        part.distance(p),
                        part.softness,
                        part.posed.start_ball(p),
                    )
                    .distance
                });
        assert_eq!(field.distance(p).value, every_bone.value);
    }
}

#[test]
fn bending_carries_everything_beyond_the_joint() {
    let (arm, elbow, _) = arm(0.0, shaped());
    let mut pose = Pose::default();
    pose.bend(Armature::ROOT, Quat::from_rotation_z(FRAC_PI_2));
    pose.bend(elbow, Quat::from_rotation_z(-FRAC_PI_2));
    let field = arm.compile_posed(&pose).unwrap();
    let upper = &field.part("elbow").unwrap().posed;
    let lower = &field.part("wrist").unwrap().posed;
    assert!(upper.end().distance(Vec3::new(-0.3, 0.3, 0.0)) < 1e-5);
    assert!(lower.end().distance(Vec3::new(0.0, 0.3, 0.0)) < 1e-5);

    // The two turns cancel, so the lower arm is only moved, never rolled.
    let part = field.part("wrist").unwrap();
    for (rest, posed) in part.rest.frame().iter().zip(part.posed.frame()) {
        assert!(rest.distance(posed) < 1e-5);
    }
}

#[test]
fn half_turn_does_not_flip_the_front() {
    // A front fixed in the world would jump as the bone swings past it.
    let (arm, elbow, _) = arm(0.0, Bone::default());
    let mut last: Option<Vec3> = None;
    for step in 0..=180 {
        let turn = Quat::from_rotation_y((step as f32).to_radians());
        let field = arm
            .compile_posed(Pose::default().bend(elbow, turn))
            .unwrap();
        let [_, _, front] = field.part("wrist").unwrap().posed.frame();
        if let Some(last) = last {
            assert!(front.distance(last) < 0.02);
        }
        last = Some(front);
    }
}

#[test]
fn elastic_bones_keep_their_volume() {
    let radius_at = |elasticity, stretch| {
        let bone = Bone {
            elasticity,
            ..Bone::default()
        };
        let (arm, elbow, _) = arm(0.0, bone);
        let field = arm
            .compile_posed(Pose::default().stretch(elbow, stretch))
            .unwrap();
        let bone = &field.part("elbow").unwrap().posed;
        assert_near(bone.length(), 0.3 * stretch, 1e-5);
        bone.radii()[0]
    };
    assert_eq!(radius_at(0.0, 2.0), 0.055);
    // Volume goes with length times radius squared.
    assert_near(radius_at(1.0, 2.0).powi(2) * 2.0, 0.055f32.powi(2), 1e-6);
    assert!(radius_at(1.5, 0.5) > radius_at(1.0, 0.5));
}

#[test]
fn surface_points_ride_through_a_pose_and_back() {
    let (arm, elbow, wrist) = arm(0.04, shaped());
    let mut pose = Pose::default();
    pose.bend(elbow, Quat::from_rotation_z(1.3))
        .stretch(wrist, 1.4);
    let field = arm.compile_posed(&pose).unwrap();
    let part = field.part("wrist").unwrap();
    for i in 0..200 {
        let angle = i as f32;
        let coords = Coords {
            t: i as f32 / 199.0,
            direction: Vec3::new(angle.sin(), 0.0, angle.cos()),
            height: 0.0,
        };
        let rest = part.rest.point(coords);
        let posed = part.to_posed(rest);
        assert_near(part.posed.distance(posed).value, 0.0, 1e-5);
        assert!(part.to_rest(posed).distance(rest) < 1e-5);
    }
}

/// A stroke point: where it sits on each bone, and how much each bone counts.
fn bind(field: &Field, p: Vec3, width: f32) -> Vec<(String, Coords, f32)> {
    let anchor = |(part, share): (&Part, f32)| (part.name.to_string(), part.posed.coords(p), share);
    field.weights(p, width).into_iter().map(anchor).collect()
}

/// Averages the anchors where the bones are now, then drops onto the surface.
fn follow(field: &Field, anchors: &[(String, Coords, f32)]) -> Vec3 {
    let mut p: Vec3 = anchors
        .iter()
        .map(|(name, coords, share)| field.part(name).unwrap().posed.point(*coords) * *share)
        .sum();
    for _ in 0..30 {
        let h = 1e-3;
        let along = |e: Vec3| field.distance(p + e * h).value - field.distance(p - e * h).value;
        let uphill = Vec3::new(along(Vec3::X), along(Vec3::Y), along(Vec3::Z)) / (2.0 * h);
        p -= uphill * field.distance(p).value / uphill.length_squared().max(1e-6);
    }
    assert_near(field.distance(p).value, 0.0, 1e-4);
    p
}

#[test]
fn stroke_across_a_bending_elbow_holds_together() {
    let (arm, elbow, _) = arm(0.04, Bone::default());
    let rest = arm.compile().unwrap();
    let bent = arm
        .compile_posed(Pose::default().bend(elbow, Quat::from_rotation_z(FRAC_PI_2)))
        .unwrap();
    // Points 2 mm apart along the side that ends up outside the bend.
    let stroke: Vec<_> = (-50..=50)
        .map(|i| {
            let on_top = [(
                String::from("elbow"),
                rest.parts()[0]
                    .posed
                    .coords(Vec3::new(i as f32 * 2e-3, -0.046, 0.0)),
                1.0,
            )];
            bind(&rest, follow(&rest, &on_top), 0.09)
        })
        .collect();
    let widest = |stroke: &[Vec<(String, Coords, f32)>]| {
        let points: Vec<Vec3> = stroke
            .iter()
            .map(|anchors| follow(&bent, anchors))
            .collect();
        let gaps = points.windows(2).map(|pair| pair[0].distance(pair[1]));
        gaps.fold(0.0, f32::max)
    };
    let blended = widest(&stroke);
    assert!(blended < 5e-3, "the stroke opened by {blended} m");

    let one_owner: Vec<_> = stroke
        .iter()
        .map(|anchors| {
            let strongest = anchors.iter().max_by(|a, b| a.2.total_cmp(&b.2)).unwrap();
            vec![(strongest.0.clone(), strongest.1, 1.0)]
        })
        .collect();
    assert!(widest(&one_owner) > 0.05, "one owner should tear");
}

/// Pores: a wave in every direction.
#[derive(Debug)]
struct Pores {
    depth: f32,
    spacing: f32,
}

impl Detail for Pores {
    fn relief(&self, p: Vec3) -> f32 {
        let q = p / self.spacing;
        self.depth * (q.x.sin() + q.y.sin() + q.z.sin()) / 3.0
    }
    fn slope(&self) -> f32 {
        self.depth / self.spacing / 3f32.sqrt()
    }
    fn max_relief(&self) -> f32 {
        self.depth
    }
}

#[test]
fn detail_rides_on_its_bone() {
    let pores = Pores {
        depth: 0.004,
        spacing: 0.01,
    };
    let (arm, elbow, wrist) = arm(0.0, shaped());
    let mut pose = Pose::default();
    pose.bend(elbow, Quat::from_rotation_z(1.0))
        .stretch(wrist, 1.3);
    let mut field = arm.compile_posed(&pose).unwrap();
    let on_rest = |field: &Field, t: f32| {
        let coords = Coords {
            t,
            direction: Vec3::Z,
            height: 0.0,
        };
        field.part("wrist").unwrap().rest.point(coords)
    };
    let smooth = field.clone();
    let relief = |t| pores.relief(on_rest(&smooth, t));
    let expected: Vec<f32> = (0..20).map(|i| relief(0.4 + i as f32 * 0.02)).collect();
    assert!(!field.set_detail("tail", None));
    assert!(field.set_detail("wrist", Some(Arc::new(pores))));
    for (i, expected) in expected.into_iter().enumerate() {
        let rest = on_rest(&smooth, 0.4 + i as f32 * 0.02);
        let posed = smooth.part("wrist").unwrap().to_posed(rest);
        assert_near(field.distance(posed).value, -expected, 1e-5);
    }
}

#[test]
fn steps_stay_safe_with_detail_on_stretched_bones() {
    for stretch in [0.5, 1.0, 2.0] {
        let (arm, elbow, wrist) = arm(0.04, shaped());
        let mut pose = Pose::default();
        pose.bend(elbow, Quat::from_rotation_z(1.0))
            .stretch(wrist, stretch);
        let mut field = arm.compile_posed(&pose).unwrap();
        let pores = |spacing| {
            Arc::new(Pores {
                depth: 0.005,
                spacing,
            })
        };
        field.set_detail("wrist", Some(pores(0.007)));
        field.set_joint_detail(Some(pores(0.02)));
        let directions: Vec<Vec3> = (0..150)
            .map(|i| {
                let y = 1.0 - 2.0 * (i as f32 + 0.5) / 150.0;
                let (sin, cos) = (i as f32 * 2.399_963).sin_cos();
                let around = (1.0 - y * y).sqrt();
                Vec3::new(cos * around, y, sin * around)
            })
            .collect();
        for p in grid(&field, 15) {
            let step = field.distance(p).step();
            for direction in &directions {
                if step > 0.0 {
                    let landing = field.distance(p + *direction * step).value;
                    assert!(landing > -1e-4, "stepped {landing} past the surface");
                }
            }
        }
        let (center, radius) = field.bounding_sphere();
        for direction in directions {
            assert!(field.distance(center + direction * radius).value >= -1e-5);
        }
    }
}

#[test]
fn names_find_bones_and_must_be_unique() {
    let (mut arm, elbow, _) = arm(0.0, Bone::default());
    assert_eq!(arm.find("elbow"), Some(elbow));
    assert_eq!(arm.find("shoulder"), Some(Armature::ROOT));
    assert_eq!(arm.find("tail"), None);
    arm.grow(
        elbow,
        "wrist",
        Joint::new(Vec3::Y, 0.1, 0.0),
        Bone::default(),
    );
    let error = arm.compile().unwrap_err().to_string();
    assert_eq!(error, "joint \"wrist\": name is used twice");
}

#[test]
fn a_moved_joint_lands_where_it_is_put_in_any_pose() {
    let (start, elbow, wrist) = arm(0.04, shaped());
    let mut bent = Pose::default();
    bent.bend(Armature::ROOT, Quat::from_rotation_x(0.4))
        .bend(elbow, Quat::from_rotation_z(1.2))
        .stretch(elbow, 1.3)
        .stretch(wrist, 0.8);
    for pose in [Pose::default(), bent] {
        let before = start.joints(&pose);
        for (moved, &(joint, from)) in before.iter().enumerate() {
            let shift = Vec3::new(0.05, -0.12, 0.07);
            for follow in [Follow::Limb, Follow::Nothing] {
                let mut arm = start.clone();
                arm.move_joint(&pose, joint, from + shift, follow);
                for (i, (_, at)) in arm.joints(&pose).into_iter().enumerate() {
                    let along = i == moved || (i > moved && follow == Follow::Limb);
                    let expected = before[i].1 + if along { shift } else { Vec3::ZERO };
                    assert!(at.distance(expected) < 1e-5, "joint {i}, moved {moved}");
                }
                arm.compile_posed(&pose).unwrap();
            }
        }
    }
}

#[test]
fn moving_a_joint_never_flips_a_bones_front() {
    // The wrist passes straight through the way the forearm's front faces.
    let (start, elbow, wrist) = arm(0.0, shaped());
    let pose = Pose::default();
    let center = start.joints(&pose)[1].1;
    let front = |angle: f32| {
        let mut arm = start.clone();
        let to = center + Quat::from_rotation_y(-angle) * Vec3::X * 0.3;
        arm.move_joint(&pose, wrist, to, Follow::Limb);
        arm.compile().unwrap().parts()[1].rest.frame()[2]
    };
    for i in 0..100 {
        let step = front(i as f32 * 0.03).distance(front((i + 1) as f32 * 0.03));
        assert!(step < 0.04, "front jumped by {step} at step {i}");
    }
    // A joint dropped onto its parent is still a body.
    let mut arm = start.clone();
    arm.move_joint(&pose, elbow, start.joints(&pose)[0].1, Follow::Limb);
    arm.compile().unwrap();
}
