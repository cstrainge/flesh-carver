//! What has to survive when a creature moves: coordinates, shares and detail.

use std::{f32::consts::FRAC_PI_2, sync::Arc};

use flesh_kernel::{
    Armature, Bone, Coords, CrossSection, Detail, Field, Follow, Joint, JointId, Part, Pose, Quat,
    TaperedCapsule, Turning, Vec3, smooth_min,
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
    let elbow = arm.grow(Armature::ROOT, "elbow", joint(0.0, 0.045), bone.clone());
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
        ..Bone::default()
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
    let mut armature = Armature::new("0.0", Joint::new(Vec3::ZERO, 0.05, 0.2));
    armature.set_fused("0", "0", true);
    let mut last = Armature::ROOT;
    for i in 1..9 {
        let at = Vec3::new(i as f32 * 0.1, (i % 2) as f32 * 0.12, (i % 3) as f32 * 0.08);
        let joint = Joint::new(at, 0.05, 0.02 * (i % 4) as f32);
        last = armature.grow(last, format!("0.{i}"), joint, shaped());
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
        let folds: f32 = field.folds().iter().flatten().map(|f| f.relief(p)).sum();
        assert_eq!(field.distance(p).value, every_bone.value - folds);
    }
}

#[test]
fn shares_go_by_the_nearest_of_all_bones() {
    // Limbs side by side that touch without melting, so all shares go to the nearest one.
    let mut armature = Armature::new("body", Joint::new(Vec3::ZERO, 0.1, 0.02));
    for i in 0..6 {
        let side = Vec3::new(0.5, 0.11 * i as f32 - 0.3, 0.05 * (i % 2) as f32);
        let near = armature.grow(
            Armature::ROOT,
            format!("limb{i}.0"),
            Joint::new(side, 0.05, 0.0),
            shaped(),
        );
        let far = Joint::new(side + Vec3::new(0.4, 0.0, 0.1), 0.04, 0.0);
        armature.grow(near, format!("limb{i}.1"), far, shaped());
    }
    let field = armature.compile().unwrap();
    for p in grid(&field, 20) {
        let away = |part: &&flesh_kernel::Part| part.distance(p).value;
        let nearest = field
            .parts()
            .iter()
            .min_by(|a, b| away(a).total_cmp(&away(b)));
        let nearest = &nearest.unwrap().name;
        let shares = field.weights(p, 0.0);
        assert!(shares.iter().any(|(part, _)| part.name == *nearest));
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

/// Shoulder, belly, elbow, belly, wrist and two fingers.
fn limb() -> (Armature, Vec<JointId>) {
    let joint = |x, y| Joint::new(Vec3::new(x, y, 0.0), 0.03, 0.02);
    let mut arm = Armature::new("0", joint(0.0, 0.0));
    let mut ids = vec![Armature::ROOT];
    let grown = [
        (0, 0.15, -0.02),
        (1, 0.3, 0.0),
        (2, 0.45, 0.06),
        (3, 0.6, 0.1),
        (4, 0.68, 0.14),
        (5, 0.74, 0.17),
        (4, 0.69, 0.06),
    ];
    for (i, (parent, x, y)) in grown.into_iter().enumerate() {
        let name = (i + 1).to_string();
        ids.push(arm.grow(ids[parent], name, joint(x, y), Bone::default()));
    }
    arm.add_muscle(ids[1], ids[3], 1.0);
    arm.add_muscle(ids[3], ids[4], 1.0);
    let hinge = Turning::Hinge {
        way: arm.way_toward(ids[2], Vec3::Y),
        range: [-0.3, 2.4],
        give: [0.0; 2],
        twist: [0.0; 2],
        follows: false,
    };
    arm.set_turning(ids[2], hinge);
    (arm, ids)
}

fn lengths(at: &[(JointId, Vec3)]) -> Vec<f32> {
    [(4, 5), (5, 6), (4, 7), (0, 2), (2, 4)]
        .map(|(a, b)| at[a].1.distance(at[b].1))
        .to_vec()
}

#[test]
fn a_pulled_wrist_swings_the_arm_without_stretching_it() {
    let (arm, ids) = limb();
    let rest = arm.joints(&Pose::default());
    for to in [
        Vec3::new(0.3, 0.3, 0.0),
        Vec3::new(-0.2, 0.4, 0.1),
        Vec3::new(0.1, -0.3, 0.35),
        Vec3::new(0.2, 0.05, -0.1),
        Vec3::new(-0.4, -0.3, 0.0),
    ] {
        let pose = arm.reach(&Pose::default(), ids[4], to, -Vec3::Z);
        let at = arm.joints(&pose);
        assert!(at[4].1.distance(to) < 2e-3, "{} is not {to}", at[4].1);
        // Muscles shift between the joints, but the joints stay as far apart.
        for (now, before) in lengths(&at).into_iter().zip(lengths(&rest)) {
            assert_near(now, before, 1e-4);
        }
        let angle = arm.hinge(ids[2]).unwrap().angle(pose.rotation(ids[2]));
        assert!((-0.301..=2.401).contains(&angle), "elbow at {angle}");
    }
}

#[test]
fn a_limb_points_at_what_it_cannot_reach() {
    let (arm, ids) = limb();
    let to = Vec3::new(0.0, 2.0, 0.0);
    let pose = arm.reach(&Pose::default(), ids[4], to, -Vec3::Z);
    let wrist = arm.joints(&pose)[4].1;
    assert!(wrist.normalize().dot(Vec3::Y) > 0.99, "{wrist}");
    assert!(wrist.length() > 0.58, "{wrist}");
}

#[test]
fn pulling_a_finger_leaves_the_arm_alone() {
    let (arm, ids) = limb();
    let rest = arm.joints(&Pose::default());
    let moved = |joint: usize, by: Vec3| -> Vec<usize> {
        let to = rest[joint].1 + by;
        let pose = arm.reach(&Pose::default(), ids[joint], to, -Vec3::Z);
        let at = arm.joints(&pose);
        (0..rest.len())
            .filter(|&i| at[i].1.distance(rest[i].1) > 1e-4)
            .collect()
    };
    let by = Vec3::new(-0.02, 0.03, 0.0);
    assert_eq!(moved(6, by), [6]);
    // A knuckle takes the whole hand along.
    assert_eq!(moved(5, by), [5, 6, 7]);
}

#[test]
fn a_straight_limb_folds_when_pushed() {
    let mut arm = Armature::new("0", Joint::new(Vec3::ZERO, 0.05, 0.02));
    let mut last = Armature::ROOT;
    for i in 1..5 {
        let joint = Joint::new(Vec3::Y * i as f32 * 0.1, 0.05, 0.02);
        last = arm.grow(last, i.to_string(), joint, Bone::default());
    }
    let to = Vec3::Y * 0.3;
    let pose = arm.reach(&Pose::default(), last, to, -Vec3::Z);
    let at = arm.joints(&pose);
    assert!(at[4].1.distance(to) < 2e-3, "{}", at[4].1);
    assert!(at.iter().all(|(_, p)| p.z.abs() < 1e-3));
}

#[test]
fn a_smooth_pull_never_makes_the_limb_jump() {
    let (arm, ids) = limb();
    let mut last: Option<Vec<Vec3>> = None;
    for i in 0..=200 {
        let t = i as f32 / 200.0;
        let to = Vec3::new(0.6 - 0.9 * t, 0.1 + 0.6 * t, 0.0);
        let pose = arm.reach(&Pose::default(), ids[4], to, -Vec3::Z);
        let at: Vec<Vec3> = arm.joints(&pose).into_iter().map(|(_, p)| p).collect();
        if let Some(last) = &last {
            for (a, b) in last.iter().zip(&at) {
                assert!(a.distance(*b) < 0.04, "jumped {} at {t}", a.distance(*b));
            }
        }
        last = Some(at);
    }
}

/// An arm bent square at the elbow, with a biceps that pulls on the forearm.
fn muscled() -> (Armature, [JointId; 4]) {
    let joint = |x, y, radius| Joint::new(Vec3::new(x, y, 0.0), radius, 0.03);
    let mut arm = Armature::new("shoulder", joint(-0.4, 0.0, 0.06));
    let biceps = arm.grow(Armature::ROOT, "biceps", joint(-0.2, 0.0, 0.05), shaped());
    let elbow = arm.grow(biceps, "elbow", joint(0.0, 0.0, 0.04), shaped());
    let forearm = arm.grow(elbow, "forearm", joint(0.0, 0.12, 0.045), shaped());
    let wrist = arm.grow(forearm, "wrist", joint(0.0, 0.3, 0.03), shaped());
    arm.add_muscle(biceps, forearm, 1.0);
    arm.add_muscle(forearm, wrist, 1.0);
    (arm, [biceps, elbow, forearm, wrist])
}

fn elbow_at(elbow: JointId, angle: f32) -> Pose {
    let mut pose = Pose::default();
    pose.bend(elbow, Quat::from_rotation_z(angle));
    pose
}

#[test]
fn a_moved_elbow_brings_the_muscles_beside_it() {
    let (start, [biceps, elbow, forearm, wrist]) = muscled();
    for pose in [Pose::default(), elbow_at(elbow, 0.6)] {
        let before = start.joints(&pose);
        let shift = Vec3::new(0.0, -0.1, 0.04);
        let moved = |follow| {
            let mut arm = start.clone();
            arm.move_joint(&pose, elbow, before[2].1 + shift, follow);
            (arm.joints(&Pose::default()), arm.joints(&pose))
        };
        let rest = start.joints(&Pose::default());
        let place = |joints: &[(JointId, Vec3)], id| {
            joints.iter().find(|(joint, _)| *joint == id).unwrap().1
        };

        // The belly stays halfway along the upper arm, so it goes half as far.
        for follow in [Follow::Limb, Follow::Nothing] {
            let (now, posed) = moved(follow);
            assert!(place(&now, biceps).distance(place(&rest, biceps) + shift * 0.5) < 1e-5);
            assert!(place(&posed, elbow).distance(place(&before, elbow) + shift) < 1e-5);
        }
        let (_, limb) = moved(Follow::Limb);
        let (_, alone) = moved(Follow::Nothing);
        for joint in [forearm, wrist] {
            let from = place(&before, joint);
            assert!(place(&limb, joint).distance(from + shift) < 1e-5);
        }
        assert!(place(&alone, wrist).distance(place(&before, wrist)) < 1e-5);
        let dragged = place(&alone, forearm).distance(place(&before, forearm));
        assert!(dragged > 0.03, "the forearm muscle moved {dragged}");
    }
}

#[test]
fn closing_the_elbow_bunches_the_muscle_up() {
    let (arm, [biceps, elbow, ..]) = muscled();
    let look = |angle: f32| {
        let pose = elbow_at(elbow, angle);
        let field = arm.compile_posed(&pose).unwrap();
        let bone = &field.part("biceps/front/origin").unwrap().posed;
        let at = arm.joints(&pose)[1];
        assert_eq!(at.0, biceps);
        let next = field.part("biceps/front/end").unwrap().posed.start();
        assert!(next.distance(bone.end()) < 1e-6);
        // The muscle is drawn around its handle.
        assert!(at.1.distance(bone.end()) < bone.radii()[1]);
        (at.1, bone.radii()[1])
    };
    let (rest, rest_radius) = look(0.0);
    assert!(rest.distance(Vec3::new(-0.2, 0.0, 0.0)) < 1e-6);
    assert_near(rest_radius, 0.0375, 1e-6);
    let (closed, thick) = look(0.9);
    let (open, thin) = look(-1.0);
    assert!(closed.x < rest.x - 0.01 && closed.y > 0.0 && thick > rest_radius * 1.04);
    assert!(open.x > rest.x + 0.005 && open.y < 0.0 && thin < rest_radius * 0.98);
    // It never jumps, not even where the arm is straight or folded flat.
    let mut last = look(-3.0);
    for i in -299..=300 {
        let next = look(i as f32 * 0.01);
        assert!(next.0.distance(last.0) < 2.5e-3 && (next.1 - last.1).abs() < 1e-3);
        last = next;
    }
}

#[test]
fn a_flexed_muscle_goes_where_it_is_put() {
    let (start, [biceps, elbow, ..]) = muscled();
    for angle in [-1.0, 0.0, 0.9] {
        let pose = elbow_at(elbow, angle);
        let before = start.joints(&pose);
        let to = before[1].1 + Vec3::new(0.03, 0.05, -0.04);
        for follow in [Follow::Limb, Follow::Nothing] {
            let mut arm = start.clone();
            arm.move_joint(&pose, biceps, to, follow);
            let after = arm.joints(&pose);
            assert!(after[1].1.distance(to) < 1e-5);
            if follow == Follow::Nothing {
                assert!(after[2].1.distance(before[2].1) < 1e-5);
            }
        }
    }
}

#[test]
fn a_muscles_belly_is_not_a_joint_to_pose() {
    let (arm, [biceps, elbow, ..]) = muscled();
    assert!(arm.is_belly(biceps) && !arm.is_belly(elbow));
    let turn = Quat::from_rotation_z(0.5);
    assert!(
        arm.compile_posed(Pose::default().bend(biceps, turn))
            .is_err()
    );
    // Its bone can be stretched, and takes it along.
    arm.compile_posed(Pose::default().stretch(elbow, 1.2))
        .unwrap();
}

#[test]
fn a_bunched_up_muscle_can_swing_the_arm() {
    let (arm, ids) = limb();
    let mut bent = Pose::default();
    bent.bend(ids[2], Quat::from_rotation_z(1.2));
    let at = arm.joints(&bent)[1].1;
    // Taking hold of it moves nothing.
    let held = arm.joints(&arm.reach(&bent, ids[1], at, -Vec3::Z));
    for (now, before) in held.iter().zip(arm.joints(&bent)) {
        assert!(now.1.distance(before.1) < 1e-4);
    }
    let to = Quat::from_rotation_z(0.5) * at;
    let pose = arm.reach(&bent, ids[1], to, -Vec3::Z);
    assert!(arm.joints(&pose)[1].1.distance(to) < 1e-3);
}

#[test]
fn a_folded_joint_melts_less() {
    let (arm, [_, elbow, ..]) = muscled();
    let softness = |angle: f32| {
        let field = arm.compile_posed(&elbow_at(elbow, angle)).unwrap();
        field.part("forearm").unwrap().softness
    };
    // The arm is modeled with a square elbow, so this straightens it.
    assert_near(softness(-FRAC_PI_2), 0.03, 1e-5);
    let mut last = softness(-FRAC_PI_2);
    for i in 1..=17 {
        let next = softness(i as f32 * 0.17 - FRAC_PI_2);
        assert!(next < last);
        last = next;
    }
    assert!(last < 0.004, "{last}");
}

#[test]
fn steps_stay_safe_around_muscles() {
    let (arm, [_, elbow, ..]) = muscled();
    let directions: Vec<Vec3> = (0..150)
        .map(|i| {
            let y = 1.0 - 2.0 * (i as f32 + 0.5) / 150.0;
            let (sin, cos) = (i as f32 * 2.399_963).sin_cos();
            let around = (1.0 - y * y).sqrt();
            Vec3::new(cos * around, y, sin * around)
        })
        .collect();
    for angle in [-1.4, 0.0, 0.9] {
        let field = arm.compile_posed(&elbow_at(elbow, angle)).unwrap();
        for p in grid(&field, 24) {
            let step = field.distance(p).step();
            for direction in &directions {
                if step > 0.0 {
                    let landing = field.distance(p + *direction * step).value;
                    assert!(landing > -1e-4, "stepped {landing} past the surface");
                }
            }
        }
        let (center, radius) = field.bounding_sphere();
        for direction in &directions {
            assert!(field.distance(center + *direction * radius).value >= -1e-5);
        }
        // Skipping a muscle that is far away must not change anything either.
        for part in field.parts() {
            let (center, radius) = part.posed.bounding_sphere();
            for direction in &directions {
                let p = center + *direction * radius * 1.3;
                assert!(part.posed.distance(p).value >= 0.3 * radius - 1e-5);
            }
        }
    }
}

#[test]
fn a_muscled_limb_has_no_ring_at_its_belly() {
    let (arm, _) = muscled();
    let field = arm.compile().unwrap();
    let [upper, lower] = ["biceps", "elbow"].map(|name| &field.part(name).unwrap().posed);
    let radius = |bone: &TaperedCapsule, t: f32| {
        let p = bone.start().lerp(bone.end(), t);
        -bone.distance(p + bone.frame()[2] * 1e-4).value
    };
    let step = 0.002;
    let before = (radius(upper, 1.0) - radius(upper, 1.0 - step)) / (upper.length() * step);
    let after = (radius(lower, step) - radius(lower, 0.0)) / (lower.length() * step);
    assert_near(before, after, 0.02);
}

fn index(arm: &Armature, joint: JointId) -> usize {
    let joints = arm.joints(&Pose::default());
    joints.iter().position(|(id, _)| *id == joint).unwrap()
}

/// The arm with a spike that starts partway along the forearm.
fn spiked() -> (Armature, JointId, JointId, [JointId; 2]) {
    let (mut arm, elbow, wrist) = arm(0.02, Bone::default());
    let at = |y| Joint::new(Vec3::new(0.1, y, 0.0), 0.015, 0.01);
    let base = arm.sprout(elbow, Some((wrist, 1.0 / 3.0)), "spike.0", at(0.0));
    let tip = arm.grow(base, "spike.1", at(0.2), Bone::default());
    (arm, elbow, wrist, [base, tip])
}

#[test]
fn a_sprout_leaves_the_body_as_it_was() {
    let (plain, ..) = arm(0.02, Bone::default());
    let (plain, spiked) = (plain.compile().unwrap(), spiked().0.compile().unwrap());
    let mut checked = 0;
    for p in grid(&plain, 30) {
        let before = plain.distance(p).value;
        // Away from the spike, the flesh should not notice that it hides a joint.
        if before.abs() < 0.02 && p.y < 0.0 {
            assert_near(spiked.distance(p).value, before, 2e-4);
            checked += 1;
        }
    }
    assert!(checked > 100);
}

#[test]
fn a_sprout_rides_its_bone() {
    let up = Vec3::Y * 0.09;
    for (pose, name, follow, share) in [
        (0.0, "wrist", Follow::Limb, 1.0 / 3.0),
        (0.0, "elbow", Follow::Limb, 1.0),
        (0.0, "elbow", Follow::Nothing, 2.0 / 3.0),
        (0.8, "elbow", Follow::Nothing, 2.0 / 3.0),
    ] {
        let (mut arm, elbow, _, spike) = spiked();
        let mut bent = Pose::default();
        bent.bend(elbow, Quat::from_rotation_z(pose));
        let place = |arm: &Armature, joint: JointId| arm.joints(&bent)[index(arm, joint)].1;
        let before = spike.map(|joint| place(&arm, joint));
        let joint = arm.find(name).unwrap();
        let to = place(&arm, joint) + up;
        arm.move_joint(&bent, joint, to, follow);
        assert!(place(&arm, joint).distance(to) < 1e-5);
        for (joint, before) in spike.into_iter().zip(before) {
            let moved = place(&arm, joint) - before;
            assert!(
                moved.distance(up * share) < 1e-5,
                "{name} {follow:?} {moved}"
            );
        }
    }
    // Pulling the spike itself leaves the arm alone.
    let (mut arm, _, wrist, [base, tip]) = spiked();
    let rest = Pose::default();
    let before = arm.joints(&rest);
    let to = Vec3::new(0.2, 0.3, 0.1);
    arm.move_joint(&rest, tip, to, Follow::Limb);
    let after = arm.joints(&rest);
    assert!(after[index(&arm, tip)].1.distance(to) < 1e-6);
    for joint in [wrist, base] {
        assert_eq!(after[index(&arm, joint)], before[index(&arm, joint)]);
    }
}

#[test]
fn a_sprout_swings_alone_and_does_not_stop_its_host() {
    let (arm, elbow, wrist, [base, tip]) = spiked();
    let reach = |joint, to| arm.reach(&Pose::default(), joint, to, Vec3::Z);
    let pose = reach(tip, Vec3::new(0.25, 0.13, 0.0));
    assert_eq!(pose.rotation(elbow), Quat::IDENTITY);
    assert_ne!(pose.rotation(base), Quat::IDENTITY);
    // The wrist still swings the whole arm, and the spike goes with it.
    let pose = reach(wrist, Vec3::new(0.1, 0.3, 0.0));
    assert_ne!(pose.rotation(Armature::ROOT), Quat::IDENTITY);
    let at = arm.joints(&pose);
    let on_bone = at[index(&arm, elbow)]
        .1
        .lerp(at[index(&arm, wrist)].1, 1.0 / 3.0);
    assert!(at[index(&arm, base)].1.distance(on_bone) < 1e-5);
}

#[test]
fn removing_a_joint_takes_what_grows_from_it() {
    let names = |arm: &Armature| -> Vec<String> {
        let joints = arm.joints(&Pose::default()).into_iter();
        joints
            .map(|(joint, _)| arm.name(joint).to_owned())
            .collect()
    };
    // A limb without its last joint is no limb.
    let (mut arm, _, _, [_, tip]) = spiked();
    assert!(arm.remove(tip));
    assert_eq!(names(&arm), ["shoulder", "elbow", "wrist"]);
    // The spike has nothing to ride on without the wrist.
    let (mut arm, _, wrist, _) = spiked();
    assert!(arm.remove(wrist));
    assert_eq!(names(&arm), ["shoulder", "elbow"]);
    assert!(!arm.remove(Armature::ROOT));

    // Later joints close the gap, and a pose finds them by name.
    let (mut arm, elbow, wrist, _) = spiked();
    let horn = Joint::new(Vec3::new(-0.3, 0.3, 0.0), 0.02, 0.0);
    let horn = arm.grow(Armature::ROOT, "horn", horn, Bone::default());
    arm.add_muscle(elbow, wrist, 1.0);
    let before = arm.clone();
    let mut pose = Pose::default();
    pose.bend(horn, Quat::from_rotation_z(0.4));
    assert!(arm.remove(wrist));
    assert_eq!(names(&arm), ["shoulder", "elbow", "horn"]);
    let pose = pose.carried(&before, &arm);
    let horn = arm.find("horn").unwrap();
    assert_eq!(pose.rotation(horn), Quat::from_rotation_z(0.4));
    assert!(!arm.is_belly(arm.find("elbow").unwrap()));
    assert!(arm.compile_posed(&pose).is_ok());
}

/// A plain limb with its middle joint bent, and what that squeezes out.
fn squeezed(angle: f32) -> (Field, Option<flesh_kernel::Fold>) {
    squeezed_at(Joint::TONE, angle)
}

fn squeezed_at(tone: f32, angle: f32) -> (Field, Option<flesh_kernel::Fold>) {
    let (mut arm, elbow, _) = arm(0.04, Bone::default());
    arm.set_tone(elbow, tone);
    let pose = elbow_at(elbow, angle);
    let field = arm.compile_posed(&pose).unwrap();
    let fold = field.folds().iter().flatten().next().copied();
    (field, fold)
}

#[test]
fn what_a_folded_limb_squeezes_out_stays_in_the_crook() {
    let straight = squeezed(0.0).0;
    for angle in [2.0, 2.3, 2.5, 2.7] {
        let (field, fold) = squeezed(angle);
        let fold = fold.unwrap();
        // Both bones, from the joint outward, seen from the side and from behind.
        let way = fold
            .along
            .try_normalize()
            .unwrap_or(fold.center.normalize());
        let mut most = 0.0_f32;
        for i in 0..40 {
            let middle = way * (0.004 * i as f32);
            for side in [1.0, -1.0] {
                for lean in [1.0, -1.0] {
                    let from = middle + fold.normal * lean * 0.6 * fold.width + Vec3::Z * side;
                    if let Some(skin) = field.raycast(from, Vec3::Z * -side) {
                        most = most.max(skin.z.abs());
                    }
                }
            }
        }
        let bare = straight.raycast(Vec3::Z, Vec3::NEG_Z).unwrap().z;
        assert!(most < 1.1 * bare, "a cuff at {angle}: {most}, was {bare}");
        // As high as the limb is thick, it is a ring around the limb, however narrow.
        assert!(fold.height < 0.5 * bare, "{} high at {angle}", fold.height);
    }
}

#[test]
fn folding_a_limb_squeezes_its_flesh_out() {
    // Straight, and up to a right angle, nothing touches.
    for angle in [0.0, 0.8, 1.5] {
        assert_eq!(squeezed(angle).1, None);
    }
    let (field, fold) = squeezed(2.5);
    let fold = fold.unwrap();
    // In the crook it rises on both sides of the crease, less in it, and not outside the bend.
    let beside = Vec3::Z * 0.01 + fold.center;
    let [left, right] = [-1.0, 1.0].map(|s| fold.relief(beside + fold.normal * s * fold.width));
    assert!(left > 0.01 && right > 0.01, "{left} {right}");
    assert!(fold.relief(beside) < left.min(right));
    let outside = Vec3::new(0.045, 0.0, 0.0);
    assert_near(fold.relief(outside), 0.0, 1e-6);
    assert!(field.fold_height() > 0.0);

    // It grows smoothly while the joint closes, and fades where one side
    // disappears into the other.
    let probe = |angle: f32| {
        let (_, fold) = squeezed(angle);
        fold.map_or((0.0, 0.0), |f| {
            (f.height, f.relief(Vec3::new(-0.06, 0.06, 0.05)))
        })
    };
    let mut last = probe(1.5);
    for i in 1..=163 {
        let next = probe(1.5 + i as f32 * 0.01);
        assert!((next.0 - last.0).abs() < 5e-3 && (next.1 - last.1).abs() < 5e-3);
        last = next;
    }
    assert!(last.0 < 1e-3);
}

#[test]
fn steps_stay_safe_in_folds() {
    for (tone, angle) in [(0.5, 1.8), (0.0, 2.3), (0.5, 2.7)] {
        let (field, _) = squeezed_at(tone, angle);
        for p in grid(&field, 30) {
            let distance = field.distance(p);
            for i in 0..60 {
                let y = 1.0 - 2.0 * (i as f32 + 0.5) / 60.0;
                let (sin, cos) = (i as f32 * 2.399_963).sin_cos();
                let around = (1.0 - y * y).sqrt();
                let direction = Vec3::new(cos * around, y, sin * around);
                if distance.value > 0.0 {
                    let landing = field.distance(p + direction * distance.step()).value;
                    assert!(landing > -1e-4, "stepped {landing} past the surface");
                }
            }
        }
    }
}

/// How far apart the two sides of the middle joint of a plain limb are, in radians,
/// when it is bent as far as it goes, and what that squeezes out.
fn jammed(tone: f32, thickness: f32) -> (f32, f32) {
    let (mut arm, elbow, wrist) = arm(0.04, Bone::default());
    arm.set_tone(elbow, tone);
    arm.set_radius(elbow, thickness);
    let pose = elbow_at(elbow, 2.6);
    let at = arm.joints(&pose);
    let place = |joint: JointId| at.iter().find(|(j, _)| *j == joint).unwrap().1;
    let [shoulder, middle, end] = [Armature::ROOT, elbow, wrist].map(place);
    let field = arm.compile_posed(&pose).unwrap();
    let apart = (shoulder - middle).angle_between(end - middle);
    (apart, field.fold_height())
}

#[test]
fn firm_flesh_bulges_less_and_stops_the_bend() {
    let free = std::f32::consts::PI - 2.6;
    let mut last = jammed(0.0, 0.045);
    assert_near(last.0, free, 1e-3);
    for i in 1..=20 {
        let next = jammed(i as f32 / 20.0, 0.045);
        assert!(next.0 >= last.0 - 1e-4 && next.1 < last.1 + 1e-6, "{i}");
        if i <= 10 {
            assert_near(next.0, free, 1e-3);
        }
        last = next;
    }
    assert!(last.0 > 0.9, "{}", last.0);
    // More meat gets in the way sooner.
    assert!(jammed(0.9, 0.07).0 > jammed(0.9, 0.045).0 + 0.1);

    // A limb that is made folded stays as it was made.
    let joint = |x, y| Joint::new(Vec3::new(x, y, 0.0), 0.04, 0.0);
    let mut leg = Armature::new("hip", joint(0.0, 0.0));
    let knee = leg.grow(Armature::ROOT, "knee", joint(0.4, 0.0), Bone::default());
    leg.grow(knee, "foot", joint(0.05, 0.1), Bone::default());
    leg.set_tone(knee, 1.0);
    let rest = leg.joints(&Pose::default());
    assert!(rest[2].1.distance(Vec3::new(0.05, 0.1, 0.0)) < 1e-6);
    let mut closer = Pose::default();
    closer.bend(knee, Quat::from_rotation_z(0.2));
    let held = leg.settled(&closer).rotation(knee);
    assert!(held.angle_between(Quat::IDENTITY) < 1e-3);
    let mut open = Pose::default();
    open.bend(knee, Quat::from_rotation_z(-0.7));
    let held = leg.settled(&open).rotation(knee);
    assert!(held.angle_between(open.rotation(knee)) < 1e-3);
}

#[test]
fn a_pulled_limb_jams_and_comes_loose_at_once() {
    let (mut arm, elbow, wrist) = arm(0.04, Bone::default());
    arm.set_tone(elbow, 1.0);
    // Pushed right into the shoulder, it stops short of it.
    let goal = Vec3::new(-0.28, 0.08, 0.0);
    let pose = arm.reach(&Pose::default(), wrist, goal, Vec3::Z);
    let apart = |pose: &Pose| {
        let at = arm.joints(pose);
        at[0].1.distance(at[2].1)
    };
    assert!(apart(&pose) > 0.25, "{}", apart(&pose));
    // The pose is one the arm can take, so the next pull has no slack to take up.
    let kept = arm.settled(&pose).rotation(elbow);
    assert!(kept.angle_between(pose.rotation(elbow)) < 1e-3);
    // Without tone it would have got there.
    arm.set_tone(elbow, 0.5);
    let pose = arm.reach(&Pose::default(), wrist, goal, Vec3::Z);
    assert!(arm.joints(&pose)[2].1.distance(goal) < 1e-3);
}

#[test]
fn shortcuts_change_nothing() {
    let joint = |x, y, z, radius| Joint::new(Vec3::new(x, y, z), radius, 0.05);
    let mut body = Armature::new("hips", joint(0.0, 0.0, 0.0, 0.14));
    let grow = |body: &mut Armature, from, name: &str, joint| {
        body.grow(from, name.to_owned(), joint, Bone::default())
    };
    let chest = grow(
        &mut body,
        Armature::ROOT,
        "chest",
        joint(0.0, 0.5, 0.0, 0.15),
    );
    for (side, x) in [("left", 1.0), ("right", -1.0)] {
        let elbow = joint(0.4 * x, 0.45, 0.0, 0.06);
        let elbow = grow(&mut body, chest, &format!("elbow_{side}"), elbow);
        let hand = joint(0.6 * x, 0.2, 0.1, 0.04);
        grow(&mut body, elbow, &format!("hand_{side}"), hand);
    }
    let field = body.compile().unwrap();
    let quick = field.clone().with_shortcuts();
    for i in 0..20_000 {
        // All over a box around the body, and a bit beyond it.
        let part = |step: f32| (i as f32 * step).fract() * 2.4 - 1.2;
        let p = Vec3::new(part(0.754_877), 0.25 + part(0.569_84), part(0.362_519));
        assert!(
            (field.whole_skin(p) - quick.whole_skin(p)).abs() < 1e-5,
            "{p}"
        );
    }
}

#[test]
fn a_long_body_of_level_bones_has_no_rings() {
    // A tail that is deeper than wide and gets thinner all the way.
    let joint = |i: i32| {
        let i = i as f32;
        Joint::new(Vec3::Y * 0.3 * i, 0.12 - 0.02 * i, 0.1)
    };
    let bone = Bone {
        is_level: true,
        sections: [CrossSection::new(0.6, 0.0, 0.1); 2],
        ..Bone::default()
    };
    // In one piece, or as a second limb that goes on from the end or the start of another.
    for splits_at in [None, Some(2), Some(0)] {
        let mut tail = Armature::new("0", joint(0));
        let mut last = tail.find("0").unwrap();
        if splits_at == Some(0) {
            tail.grow(last, "back", joint(-1), bone.clone());
        }
        for i in 1..5 {
            if splits_at == Some(i - 1) {
                last = tail.sprout(last, None, "stub", joint(i - 1));
            }
            last = tail.grow(last, i.to_string(), joint(i), bone.clone());
        }
        let tail = tail.compile().unwrap();
        assert_eq!(tail.groups().len(), 1, "one piece of flesh");
        let half_width = |y: f32| {
            let hit = tail.raycast(Vec3::new(1.0, y, 0.0), Vec3::NEG_X);
            hit.unwrap().x
        };
        // Never thicker than closer to the root.
        for i in 0..220 {
            let y = 0.02 + 0.005 * i as f32;
            let thicker = half_width(y + 0.005) - half_width(y);
            assert!(thicker < 2e-4, "{thicker} at {y}, {splits_at:?}");
        }
    }
}

#[test]
fn a_muscle_winds_and_stretches_with_the_joint_it_ends_at() {
    let joint = |x: f32, radius| Joint::new(Vec3::X * x, radius, 0.03);
    let mut arm = Armature::new("elbow", joint(0.0, 0.05));
    let belly = arm.grow(
        Armature::ROOT,
        "forearm",
        joint(0.14, 0.06),
        Bone::default(),
    );
    let wrist = arm.grow(belly, "wrist", joint(0.36, 0.03), Bone::default());
    arm.grow(wrist, "hand", joint(0.5, 0.03), Bone::default());
    arm.add_muscle(belly, wrist, 1.0);
    let front = |turn: Quat| {
        let mut pose = Pose::default();
        pose.bend(wrist, turn);
        let field = arm.compile_posed(&pose).unwrap();
        let half = |name: &str| field.part(name).unwrap().posed.clone();
        ["forearm/front/origin", "forearm/front/end"].map(half)
    };
    let around = |p: Vec3| p.y.atan2(p.z);
    let [_, rest] = front(Quat::IDENTITY);
    assert!(around(rest.end()).abs() < 1e-3);
    let mut last = 0.0;
    for i in 1..=30 {
        let twist = 0.1 * i as f32;
        let [before, after] = front(Quat::from_rotation_x(-twist));
        // It holds on where it starts, and goes along where it ends.
        assert!(around(before.start()).abs() < 1e-3);
        assert!((around(after.end()) - twist).abs() < 1e-3, "{twist}");
        let belly = around(after.start());
        assert!(belly > last && belly < 0.6 * twist, "{twist}: {belly}");
        assert!(before.end().distance(after.start()) < 1e-6);
        assert!(after.radii()[0] < rest.radii()[0]);
        last = belly;
    }
    // The front of the hand is +Z. Bending away from there pulls the front thin.
    let bent = |angle: f32| front(Quat::from_rotation_y(angle))[0].radii()[1];
    let (closed, open) = (bent(-1.0), bent(1.0));
    let usual = rest.radii()[0];
    assert!(
        open < 0.95 * usual && closed > 1.05 * usual,
        "{open} {usual} {closed}"
    );
}
