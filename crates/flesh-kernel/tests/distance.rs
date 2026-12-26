use flesh_kernel::{
    Armature, Bone, CrossSection, Distance, Field, Joint, Part, TaperedCapsule, Vec3, smooth_min,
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
    assert_eq!(blend(1.0, 0.9, 0.4, 1.0).distance.value, 0.9);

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
                let capsule = TaperedCapsule::new(start, end, radii[0], radii[1], front, sections);
                Part {
                    name: format!("bone {i}").into(),
                    rest: capsule,
                    posed: capsule,
                    softness: random.within(0.0, 0.3),
                    detail: None,
                    is_muscle: false,
                    continues: false,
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
            bone,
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
