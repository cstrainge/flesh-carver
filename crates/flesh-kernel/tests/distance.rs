use flesh_kernel::{
    Armature, Bone, CrossSection, Distance, Field, Joint, Part, Rooting, TaperedCapsule, Vec3,
    smooth_min,
};

const ROUND: [CrossSection; 2] = [CrossSection::ROUND; 2];

/// Small deterministic generator, so a failure always reproduces.
struct Random(u64);

impl Random {
    fn unit(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }

    fn within(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.unit()
    }

    fn point(&mut self, reach: f32) -> Vec3 {
        Vec3::new(
            self.within(-reach, reach),
            self.within(-reach, reach),
            self.within(-reach, reach),
        )
    }

    fn section(&mut self) -> CrossSection {
        CrossSection::new(self.within(0.4, 2.5), self.unit(), self.unit())
    }
}

#[track_caller]
fn assert_near(actual: f32, expected: f32, tolerance: f32) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "expected {expected}, got {actual}"
    );
}

/// An upright bone two units long with radius 0.5 and the same section throughout.
fn upright(section: CrossSection) -> TaperedCapsule {
    TaperedCapsule::new(Vec3::ZERO, Vec3::Y * 2.0, 0.5, 0.5, Vec3::Z, [section; 2])
}

/// Distance from the bone's middle to its surface in `direction`.
fn half_extent(capsule: &TaperedCapsule, direction: Vec3) -> f32 {
    let (mut inside, mut outside) = (0.0, 4.0);
    for _ in 0..40 {
        let middle = 0.5 * (inside + outside);
        if capsule.distance(Vec3::Y + direction * middle).value < 0.0 {
            inside = middle;
        } else {
            outside = middle;
        }
    }
    inside
}

#[test]
fn round_capsule_has_known_distances() {
    let c = upright(CrossSection::ROUND);
    assert_near(c.distance(Vec3::new(1.5, 1.0, 0.0)).value, 1.0, 1e-6);
    assert_near(c.distance(Vec3::new(0.0, 3.0, 0.0)).value, 0.5, 1e-6);
    assert_near(c.distance(Vec3::new(0.0, 1.0, 0.0)).value, -0.5, 1e-6);
    assert_near(c.distance(Vec3::new(0.0, -0.5, 0.0)).value, 0.0, 1e-6);
}

#[test]
fn tapered_capsule_matches_brute_force() {
    let mut random = Random(0x5eed);
    for _ in 0..40 {
        let (a, b) = (random.point(1.0), random.point(1.0));
        let (r0, r1) = (random.within(0.05, 0.5), random.within(0.05, 0.5));
        let c = TaperedCapsule::new(a, b, r0, r1, Vec3::Z, ROUND);
        for _ in 0..20 {
            let p = random.point(2.0);
            // The shape is a union of spheres, so its distance is the smallest of theirs.
            let expected = (0..=4000)
                .map(|i| {
                    let t = i as f32 / 4000.0;
                    p.distance(a.lerp(b, t)) - (r0 + (r1 - r0) * t)
                })
                .fold(f32::INFINITY, f32::min);
            assert_near(c.distance(p).value, expected, 2e-4);
        }
    }
}

#[test]
fn swallowed_end_leaves_the_larger_sphere() {
    let c = TaperedCapsule::new(Vec3::ZERO, Vec3::X * 0.1, 0.2, 1.0, Vec3::Z, ROUND);
    assert_near(c.distance(Vec3::new(0.1, 3.0, 0.0)).value, 2.0, 1e-6);
    let point = TaperedCapsule::sphere(Vec3::ONE, 0.25);
    assert_near(point.distance(Vec3::ONE).value, -0.25, 1e-6);
}

#[test]
fn aspect_sets_width_over_depth_and_keeps_area() {
    let c = upright(CrossSection::new(2.25, 0.0, 0.0));
    let (width, depth) = (half_extent(&c, Vec3::X), half_extent(&c, Vec3::Z));
    assert_near(width / depth, 2.25, 1e-3);
    assert_near(width * depth, 0.25, 1e-3);
}

#[test]
fn pinch_raises_a_ridge_on_the_front() {
    let c = upright(CrossSection::new(1.0, 1.0, 0.0));
    let corner = half_extent(&c, Vec3::Z);
    assert_near(corner, 0.5 * 1.125, 1e-3);
    assert_near(half_extent(&c, -Vec3::Z), 0.5 * 0.875, 1e-3);
    for angle in [120f32, 240.0] {
        let (sin, cos) = angle.to_radians().sin_cos();
        assert_near(half_extent(&c, Vec3::new(sin, 0.0, cos)), corner, 1e-3);
    }
}

#[test]
fn flatten_presses_depth_and_leaves_width() {
    let c = upright(CrossSection::new(1.0, 0.0, 1.0));
    assert_near(half_extent(&c, Vec3::X), 0.5, 1e-3);
    assert_near(half_extent(&c, Vec3::Z), 0.1, 1e-3);
    // A flat face: still the same depth well away from the middle.
    assert!(c.distance(Vec3::new(0.25, 1.0, 0.095)).value < 0.0);
    assert!(c.distance(Vec3::new(0.25, 1.0, 0.105)).value > 0.0);
}

#[test]
fn front_turns_the_section() {
    let wide = [CrossSection::new(2.0, 0.0, 0.0); 2];
    let c = TaperedCapsule::new(Vec3::ZERO, Vec3::Y * 2.0, 0.5, 0.5, Vec3::X, wide);
    assert!(half_extent(&c, Vec3::Z) > half_extent(&c, Vec3::X));
}

#[test]
fn section_changes_along_the_bone() {
    let ends = [CrossSection::ROUND, CrossSection::new(1.0, 0.0, 1.0)];
    let c = TaperedCapsule::new(Vec3::ZERO, Vec3::Y * 2.0, 0.5, 0.5, Vec3::Z, ends);
    let depth_at = |y: f32| c.distance(Vec3::new(0.0, y, 0.3)).value;
    assert!(depth_at(0.0) < 0.0);
    assert!(depth_at(2.0) > 0.0);
}

#[test]
fn blend_fills_crooks_and_shares_the_rest() {
    let blend = |a, b, softness, ball| {
        let distance = |value| Distance { value, slope: 1.0 };
        smooth_min(distance(a), distance(b), softness, ball)
    };
    // Deep in a crook the blend approaches a quarter of the softness.
    assert_near(blend(1.0, 1.0, 0.4, 1e4).distance.value, 0.9, 1e-4);
    assert_eq!(blend(1.0, 1.4, 0.4, 9.0).distance.value, 1.0);
    assert_eq!(blend(3.0, 2.0, 0.0, 9.0).distance.value, 2.0);
    // On the joint's own ball it adds a fifth of that, to hide seams.
    assert_near(blend(1.0, 1.0, 0.4, 1.0).distance.value, 0.98, 1e-6);
    assert_eq!(blend(1.0, 0.8, 0.4, 1.0).distance.value, 0.8);

    assert_eq!(blend(1.0, 1.0, 0.4, 1.0).share, 0.5);
    assert_eq!(blend(1.0, 2.0, 0.4, 1.0).share, 0.0);
    assert_eq!(blend(2.0, 1.0, 0.4, 1.0).share, 1.0);
}

#[test]
fn straight_limb_barely_swells_at_its_joints() {
    let mut limb = Armature::new("0", Joint::new(Vec3::ZERO, 0.2, 0.3));
    let mut last = Armature::ROOT;
    for i in 1..4 {
        let joint = Joint::new(Vec3::Y * i as f32, 0.2, 0.3);
        last = limb.grow(last, i.to_string(), joint, Bone::default());
    }
    let field = limb.compile().unwrap();
    for i in 0..=300 {
        let y = i as f32 / 100.0;
        let swell = -field.distance(Vec3::new(0.2, y, 0.0)).value;
        assert!(
            (-1e-6..=0.3 / 20.0 + 1e-6).contains(&swell),
            "{swell} at {y}"
        );
    }
}

#[test]
fn soft_joint_webs_and_hard_joint_creases() {
    let elbow = |softness| {
        let mut arm = Armature::new("root", Joint::new(Vec3::ZERO, 0.2, softness));
        for (name, tip) in [("a", Vec3::X), ("b", Vec3::Y)] {
            arm.grow(
                Armature::ROOT,
                name,
                Joint::new(tip, 0.2, 0.0),
                Bone::default(),
            );
        }
        arm.compile().unwrap()
    };
    let armpit = Vec3::new(0.24, 0.24, 0.0);
    assert!(elbow(0.0).distance(armpit).value > 0.0);
    assert!(elbow(0.3).distance(armpit).value < 0.0);
}

#[test]
fn field_steps_never_cross_the_surface() {
    // A step is safe if no point nearer than it lies inside. Probing within the
    // step's own ball checks exactly that.
    let mut random = Random(0xf1e5);
    let mut probes = 0;
    for _ in 0..150 {
        let parts = (0..3)
            .map(|i| {
                let start = random.point(0.5);
                let end = start + random.point(0.8);
                let radii = [random.within(0.05, 0.3), random.within(0.05, 0.3)];
                let front = random.point(1.0);
                let sections = [random.section(), random.section()];
                let capsule = if random.unit() < 0.5 {
                    TaperedCapsule::new(start, end, radii[0], radii[1], front, sections)
                } else {
                    TaperedCapsule::curved(start, end, radii, [0.0; 2], front, sections)
                };
                let capsule = capsule.swollen(random.within(-0.3, 0.3) * radii[0].min(radii[1]));
                Part {
                    name: format!("bone {i}").into(),
                    rest: capsule.clone(),
                    posed: capsule,
                    softness: random.within(0.0, 0.3),
                    detail: None,
                    is_muscle: false,
                    continues: false,
                    is_secondary: false,
                    rooting: Rooting::GoesOn,
                    along: [0.0, 1.0],
                }
            })
            .collect();
        let field = Field::new(parts);
        for _ in 0..60 {
            let p = random.point(1.5);
            let step = field.distance(p).step();
            if step <= 0.0 {
                continue;
            }
            for _ in 0..60 {
                let Some(direction) = random.point(1.0).try_normalize() else {
                    continue;
                };
                let landing = field.distance(p + direction * step).value;
                assert!(landing > -1e-4, "stepped {landing} past the surface");
                probes += 1;
            }
        }
    }
    assert!(probes > 100_000, "only {probes} probes ran");
}

#[test]
fn bounding_sphere_contains_the_surface() {
    let mut random = Random(0xb0b);
    for _ in 0..100 {
        let mut arm = Armature::new("root", Joint::new(Vec3::ZERO, 0.3, 0.4));
        let bone = Bone {
            front: random.point(1.0),
            sections: [random.section(), random.section()],
            ..Bone::default()
        };
        let mid = arm.grow(
            Armature::ROOT,
            "mid",
            Joint::new(random.point(1.0), 0.2, 0.4),
            bone.clone(),
        );
        arm.grow(mid, "tip", Joint::new(random.point(1.0), 0.1, 0.0), bone);
        let field = arm.compile().unwrap();
        let (center, radius) = field.bounding_sphere();
        for _ in 0..200 {
            if let Some(direction) = random.point(1.0).try_normalize() {
                assert!(field.distance(center + direction * radius).value >= -1e-5);
            }
        }
    }
}

#[test]
fn growth_order_does_not_change_parent_before_child_blending() {
    let joint = |x, y| Joint::new(Vec3::new(x, y, 0.0), 0.1, 0.1);
    let build = |finger_first: bool| {
        let mut arm = Armature::new("root", joint(0.0, 0.0));
        let left = arm.grow(Armature::ROOT, "left", joint(-0.2, 1.0), Bone::default());
        if finger_first {
            arm.grow(left, "tip", joint(-0.2, 1.5), Bone::default());
        }
        arm.grow(Armature::ROOT, "right", joint(0.2, 1.0), Bone::default());
        if !finger_first {
            arm.grow(left, "tip", joint(-0.2, 1.5), Bone::default());
        }
        arm.compile().unwrap()
    };
    let p = Vec3::new(0.0, 1.0, 0.05);
    assert_eq!(build(true).distance(p), build(false).distance(p));
}

#[test]
fn bad_armatures_are_refused() {
    let good = Joint::new(Vec3::ZERO, 0.1, 0.0);
    assert!(Armature::new("root", good).compile().is_ok());
    let flat = Armature::new(
        "root",
        Joint {
            radius: 0.0,
            ..good
        },
    );
    assert_eq!(
        flat.compile().unwrap_err().to_string(),
        "joint \"root\": radius must be positive"
    );
    let mut arm = Armature::new("root", good);
    let bone = Bone {
        sections: [CrossSection::new(-1.0, 0.0, 0.0); 2],
        ..Bone::default()
    };
    arm.grow(
        Armature::ROOT,
        "tip",
        Joint {
            position: Vec3::X,
            ..good
        },
        bone,
    );
    assert!(arm.compile().is_err());
}

/// Hips, a waist and a chest that are wider than deep.
fn torso() -> Armature {
    let joint = |y: f32, radius| Joint::new(Vec3::new(0.0, y, 0.0), radius, 0.08);
    let mut body = Armature::new("hips", joint(0.0, 0.145));
    let waist = body.grow(Armature::ROOT, "waist", joint(0.2, 0.115), Bone::default());
    let chest = body.grow(waist, "chest", joint(0.42, 0.165), Bone::default());
    for (joint, aspect) in [(Armature::ROOT, 1.55), (waist, 1.4), (chest, 1.6)] {
        body.set_aspect(joint, aspect);
        assert_eq!(body.aspect(joint), aspect);
    }
    body
}

#[test]
fn wide_bones_meet_without_a_ring() {
    let flesh = torso().compile().unwrap();
    for way in [Vec3::X, Vec3::Z, Vec3::new(0.6, 0.0, 0.8)] {
        let skin = |y: f32| {
            let from = way + Vec3::Y * y;
            1.0 - from.distance(flesh.raycast(from, -way).unwrap())
        };
        // How sharply the outline turns, right across the waist.
        let step = 0.004;
        for i in 0..80 {
            let y = 0.04 + i as f32 * step;
            let turn = skin(y - step) + skin(y + step) - 2.0 * skin(y);
            assert!((turn / step).abs() < 0.12, "{} at {y}, {way}", turn / step);
        }
    }
}

#[test]
fn limbs_keep_their_place_on_a_body_that_widens() {
    let mut body = torso();
    let chest = body.find("chest").unwrap();
    let waist = body.find("waist").unwrap();
    let joint = |x, y, z| Joint::new(Vec3::new(x, y, z), 0.05, 0.03);
    let arm = body.sprout(chest, None, "arm", joint(0.18, 0.44, 0.02));
    body.grow(arm, "hand", joint(0.5, 0.3, 0.0), Bone::default());
    let half = body.sprout(waist, Some((chest, 0.5)), "half", joint(0.1, 0.31, 0.0));
    let before = body.clone();
    assert!(body.reseated(&before).is_empty());

    // Twice as wide and just as deep.
    let Joint { radius, .. } = body.joint_at_rest(chest);
    body.set_radius(chest, radius * 2f32.sqrt());
    body.set_aspect(chest, 3.2);
    let seats = body.reseated(&before);
    assert_eq!(seats.len(), 2);
    let to = |joint| seats.iter().find(|(j, _)| *j == joint).unwrap().1;
    assert!(to(arm).distance(Vec3::new(0.36, 0.44, 0.02)) < 1e-4);
    assert!(to(half).x > 0.13 && to(half).x < 0.2);
}

#[test]
fn a_bone_can_run_the_way_its_front_faces() {
    // This one is normalized to just short of 1.
    let axis = Vec3::Z * 0.84;
    for front in [Vec3::Z, -Vec3::Z, Vec3::new(1e-7, 0.0, 1.0)] {
        let start = Vec3::Z * 0.13;
        let sections = [CrossSection::ROUND; 2];
        let bone = TaperedCapsule::new(start, start + axis, 0.03, 0.02, front, sections);
        for [a, b] in [[0, 1], [1, 2], [2, 0]] {
            assert!(bone.frame()[a].dot(bone.frame()[b]).abs() < 1e-3);
        }
        let above = bone.distance(Vec3::new(0.0, 0.3, 0.5)).value;
        assert!((above - 0.274).abs() < 2e-3, "{above}");
    }
}

#[test]
fn the_inner_side_of_a_slight_bend_is_one_hollow_curve() {
    // Along the inside of a bent limb the skin turns one way only. With a ridge and a groove
    // it would turn back and forth.
    for (bend, softness) in [(10.0f32, 0.05), (25.0, 0.02), (25.0, 0.055), (50.0, 0.05)] {
        let joint = |p, radius| Joint::new(p, radius, softness);
        let way = |angle: f32| Vec3::new(angle.sin(), angle.cos(), 0.0);
        let half = 0.5 * bend.to_radians();
        let mut limb = Armature::new("a", joint(-0.4 * way(-half), 0.047));
        let middle = limb.grow(
            Armature::ROOT,
            "b",
            joint(Vec3::ZERO, 0.047),
            Bone::default(),
        );
        limb.grow(middle, "c", joint(0.4 * way(half), 0.047), Bone::default());
        let field = limb.compile().unwrap();
        let skin: Vec<f32> = (-80..=80)
            .map(|i| {
                let from = Vec3::new(1.0, 0.0005 * i as f32, 0.0);
                field.raycast(from, Vec3::NEG_X).unwrap().x
            })
            .collect();
        let step = 8;
        let turns =
            (step..skin.len() - step).map(|i| skin[i - step] - 2.0 * skin[i] + skin[i + step]);
        let most = turns.clone().fold(f32::MIN, f32::max);
        let least = turns.fold(f32::MAX, f32::min);
        // The little softness that hides seams still swells by a hair.
        assert!(
            most > 0.0 && least > -0.002 * softness,
            "{bend} {softness}: {least} {most}"
        );
    }
}
