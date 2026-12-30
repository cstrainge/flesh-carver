use flesh_kernel::{Armature, Bone, Field, Form, Joint, JointId, Pose, Quat, Shades, Vec3};

const R: f32 = 0.05;

/// A finger that is solid from its second bone on, which has a joint in the middle.
fn finger(solid: f32, form: Form) -> (Armature, [JointId; 4]) {
    let joint = |z: f32| Joint::new(Vec3::Z * z, R, 0.02);
    let mut armature = Armature::new("root", joint(0.0));
    let soft = armature.grow(Armature::ROOT, "soft", joint(0.4), Bone::default());
    let hard = Bone {
        solid,
        form,
        ..Bone::default()
    };
    let first = armature.grow(soft, "first", joint(0.6), hard.clone());
    let tip = armature.grow(first, "tip", joint(0.8), hard);
    (armature, [Armature::ROOT, soft, first, tip])
}

fn claw() -> Form {
    Form {
        sharp: 0.9,
        width: 0.6,
        hollow: 0.5,
        hook: -Vec3::Y * 0.6,
        ..Form::default()
    }
}

fn radius(field: &Field, from: Vec3, way: Vec3) -> f32 {
    let far = from + way;
    let hit = field.raycast(far, -way).expect("it is there");
    (hit - from).dot(way)
}

#[test]
fn solid_bones_are_one_piece_that_goes_to_the_tip() {
    let (armature, [_, _, first, tip]) = finger(1.0, claw());
    let field = armature.compile().unwrap();
    assert_eq!(field.plates().len(), 1);
    assert_eq!(&*field.plates()[0].name, "first");
    assert_eq!(armature.solid_root(tip), Some(first));
    assert!(field.part("first").is_none() && field.part("soft").is_some());
    let at = field.raycast(Vec3::Z * 2.0, -Vec3::Z).unwrap();
    assert!((at.z - 0.8).abs() < 0.01, "the tip is at {at}");
    // It hooks down, so its middle is above the line.
    assert!(field.is_hard_at(field.raycast(Vec3::new(0.0, 1.0, 0.65), -Vec3::Y).unwrap()));
    let [up, down] = [Vec3::Y, -Vec3::Y].map(|way| radius(&field, Vec3::Z * 0.65, way));
    assert!(up > down + 0.03, "{up} above and {down} below");
}

#[test]
fn a_plain_solid_limb_is_as_thick_as_it_was() {
    let (armature, _) = finger(1.0, Form::default());
    let field = armature.compile().unwrap();
    for way in [Vec3::X, Vec3::Y, -Vec3::Y] {
        assert!((radius(&field, Vec3::Z * 0.7, way) - R).abs() < 1e-3);
    }
}

#[test]
fn the_more_solid_the_less_it_bends() {
    let turn = Quat::from_rotation_x(0.8);
    let tip = |solid: f32| {
        let (armature, [_, _, first, tip]) = finger(solid, claw());
        let mut pose = Pose::default();
        pose.bend(first, turn);
        let field = armature.compile_posed(&pose).unwrap();
        let plate = &field.plates()[0];
        let end = plate.outside(*plate.path.last().unwrap());
        let joint = armature.joints(&pose)[3].1;
        assert_eq!(armature.name(tip), "tip");
        assert!(end.distance(joint) < 1e-4, "{end} and not {joint}");
        end.distance(Vec3::Z * 0.8)
    };
    let [stiff, half, little] = [1.0, 0.5, 0.1].map(tip);
    assert!(stiff < 1e-5);
    assert!(half > 0.05 && little > half + 0.05, "{half}, {little}");
}

#[test]
fn it_turns_with_the_flesh_it_is_on() {
    let (armature, [_, soft, ..]) = finger(1.0, claw());
    let mut pose = Pose::default();
    pose.bend(soft, Quat::from_rotation_x(1.0));
    let [rest, posed] = [Pose::default(), pose].map(|pose| {
        let field = armature.compile_posed(&pose).unwrap();
        field.plates()[0].clone()
    });
    // Its shape stays exactly the same.
    for (a, b) in rest.path.iter().zip(&posed.path) {
        assert!(a.distance(*b) < 1e-5);
    }
    let turned = posed.turn * rest.turn.inverse();
    assert!(turned.angle_between(Quat::from_rotation_x(1.0)) < 1e-3);
}

#[test]
fn skin_climbs_over_it_as_far_as_it_is_covered() {
    let bare = |cover: f32| {
        let (armature, _) = finger(1.0, Form { cover, ..claw() });
        let field = armature.compile().unwrap();
        let from = (0..40).map(|i| Vec3::new(0.0, 1.0, 0.4 + 0.01 * i as f32));
        let hits = from.filter_map(|from| field.raycast(from, -Vec3::Y));
        hits.filter(|p| field.is_hard_at(*p)).count()
    };
    let [clean, lip, over] = [0.0, 0.5, 1.0].map(bare);
    assert!(clean > lip && lip > 0, "{clean} and {lip}");
    assert_eq!(over, 0);
}

#[test]
fn fat_leaves_it_alone() {
    let (mut armature, _) = finger(1.0, claw());
    let lean = armature.compile().unwrap();
    armature.set_fat(1.0);
    let plump = armature.compile().unwrap();
    assert_eq!(lean.plates()[0].radii, plump.plates()[0].radii);
    let wide = |field: &Field| radius(field, Vec3::Z * 0.2, Vec3::X);
    assert!(wide(&plump) > wide(&lean) + 0.005);
}

#[test]
fn a_whole_horn_turns_where_it_sprouts() {
    let ball = Joint::new(Vec3::ZERO, 0.3, 0.05);
    let mut armature = Armature::new("ball", ball);
    let base = Joint::new(Vec3::Y * 0.2, R, 0.02);
    let base = armature.sprout(Armature::ROOT, None, "base", base);
    armature.set_solid(base, 1.0, claw());
    let bone = Bone {
        solid: 1.0,
        form: claw(),
        ..Bone::default()
    };
    let end = Joint::new(Vec3::Y * 0.8, R, 0.02);
    let tip = armature.grow(base, "tip", end, bone);
    let field = armature.compile().unwrap();
    assert_eq!((field.parts().len(), field.plates().len()), (1, 1));
    let mut pose = Pose::default();
    pose.bend(base, Quat::from_rotation_z(0.5));
    let posed = armature.compile_posed(&pose).unwrap();
    let plate = &posed.plates()[0];
    let end = plate.outside(*plate.path.last().unwrap());
    let joint = armature.joints(&pose)[tip_index(&armature, tip)].1;
    assert!(joint.x < -0.2 && end.distance(joint) < 1e-4);
}

fn tip_index(armature: &Armature, joint: JointId) -> usize {
    let joints = armature.joints(&Pose::default());
    joints.iter().position(|(id, _)| *id == joint).unwrap()
}

#[test]
fn rays_never_step_through_it() {
    for form in [
        claw(),
        Form {
            width: 0.15,
            ..claw()
        },
        Form {
            width: 4.0,
            hollow: 1.0,
            ..claw()
        },
    ] {
        let (armature, _) = finger(1.0, form);
        let field = armature.compile().unwrap();
        let slope = field.slope_bound();
        let mut worst = 0.0f32;
        let of = |i: usize, k: usize| {
            let step = [0.754_877_7, 0.569_840_3, 0.430_159_7, 0.618_034][k];
            (i as f64 * step).fract() as f32 - 0.5
        };
        for i in 0..60_000 {
            let p = Vec3::new(of(i, 0) * 0.4, of(i, 1) * 0.4, 0.6 + of(i, 2) * 0.6);
            let way = Vec3::new(of(i, 3), of(i, 0), of(3 * i, 1)).normalize();
            let step = field.distance(p).value / slope;
            if step > 0.0 {
                worst = worst.max(-field.distance(p + way * step).value / step);
            }
        }
        assert!(worst < 0.02, "{worst} too far with width {}", form.width);
    }
}

#[test]
fn flesh_swells_up_around_the_root_and_follows_it() {
    let plain = Form {
        cover: 0.0,
        ..claw()
    };
    let full = Form {
        bulge: 1.0,
        ..plain
    };
    // How far out the flesh is on the side, a little before the root.
    let side = |form: Form, bend: f32| {
        let (armature, [_, soft, ..]) = finger(1.0, form);
        let mut pose = Pose::default();
        pose.bend(soft, Quat::from_rotation_x(bend));
        let field = armature.compile_posed(&pose).unwrap();
        let root = field.plates()[0].origin;
        let at = root + Vec3::Z * -0.03;
        let hit = field.raycast(at + Vec3::X, -Vec3::X).unwrap();
        assert!(!field.is_hard_at(hit));
        hit.x - at.x
    };
    let [flat, swollen] = [plain, full].map(|form| side(form, 0.0));
    assert!(swollen > flat + 0.1 * R, "{flat} and {swollen}");
    // It is still there when the finger is bent.
    let [flat, swollen] = [plain, full].map(|form| side(form, 0.6));
    assert!(swollen > flat + 0.1 * R, "bent: {flat} and {swollen}");
}

#[test]
fn rings_cut_into_a_horn_but_never_overstate_how_near_it_is() {
    let ringed = Form {
        ridges: 1.0,
        rings: 9.0,
        bulge: 1.0,
        ..claw()
    };
    let [plain, cut] = [
        Form {
            ridges: 0.0,
            ..ringed
        },
        ringed,
    ]
    .map(|form| finger(1.0, form).0.compile().unwrap());
    let up = |field: &Field, z: f32| radius(field, Vec3::Z * z, Vec3::Y);
    let steps = || (0..40).map(|i| 0.5 + 0.005 * i as f32);
    let deepest = steps()
        .map(|z| up(&plain, z) - up(&cut, z))
        .fold(0.0, f32::max);
    assert!(deepest > 0.05 * R, "only {deepest} deep");
    // No step of a ray may go through the surface.
    for i in 0..4000 {
        let spin = |n: f32| (i as f32 * n).fract() - 0.5;
        let p = Vec3::new(spin(0.618) * 0.3, spin(0.755) * 0.3, 0.6 + spin(0.57) * 0.5);
        let way = Vec3::new(spin(0.33), spin(0.71), spin(0.91)).normalize_or(Vec3::X) * 1e-3;
        let [a, b] = [p, p + way].map(|p| cut.distance(p));
        let change = (a.value - b.value).abs() / 1e-3;
        assert!(change < a.slope * 1.01, "{change} at {p}, told {}", a.slope);
    }
}

#[test]
fn a_claw_that_sprouts_backwards_leaves_no_crack_in_the_skin() {
    let form = Form {
        bulge: 1.0,
        ..claw()
    };
    let hard = Bone {
        solid: 1.0,
        form,
        ..Bone::default()
    };
    let joint = |y: f32, z: f32| Joint::new(Vec3::new(0.0, y, z), 0.7 * R, 0.02);
    let mut armature = Armature::new("root", Joint::new(Vec3::ZERO, R, 0.02));
    let end = Joint::new(Vec3::Z * 0.4, R, 0.02);
    let end = armature.grow(Armature::ROOT, "end", end, Bone::default());
    // Back a little and then ahead, so that its middle has a sharp bend near the root.
    let root = armature.grow(end, "claw", joint(0.3 * R, 0.4 - 0.9 * R), hard.clone());
    armature.grow(root, "tip", joint(1.5 * R, 0.4 + 4.0 * R), hard);
    let field = armature.compile().unwrap();
    let plate = &field.plates()[0];
    let step = 1e-3 * R;
    let (mut jumps, mut count) = (0, 0);
    for i in 0..64_000 {
        let at = [i % 40, i / 40 % 40, i / 1600].map(|n| n as f32 / 20.0 - 1.0);
        let p = plate.center + Vec3::from_array(at) * (plate.radius + R);
        let away = plate.distance(p);
        if away <= 0.0 || away > 1.2 * R {
            continue;
        }
        count += 1;
        let next = plate.distance(p + Vec3::Z * step);
        jumps += usize::from((next - away).abs() > 0.02 * R);
    }
    assert!(
        count > 5000 && jumps == 0,
        "{jumps} jumps at {count} places"
    );
}

#[test]
fn the_color_runs_into_a_second_one_and_can_have_blotches() {
    let light = |fade: f32, mottle: f32| {
        let mut body = Armature::new("body", Joint::new(Vec3::ZERO, 0.1, 0.0));
        let root = Joint::new(0.1 * Vec3::Y, 0.05, 0.0);
        let last = body.sprout(Armature::ROOT, None, "horn", root);
        let form = Form {
            color: Vec3::splat(0.8),
            tip_color: Vec3::splat(0.2),
            fade,
            mottle,
            ..Form::default()
        };
        body.set_solid(last, 1.0, form);
        let solid = Bone {
            solid: 1.0,
            ..Bone::default()
        };
        body.grow(
            last,
            "horn_tip",
            Joint::new(1.1 * Vec3::Y, 0.05, 0.0),
            solid,
        );
        let field = body.compile().unwrap();
        let horn = field.plates().iter().find(|plate| plate.is_limb).unwrap();
        (1..=11)
            .map(|i| horn.light_at(0.1 * i as f32 * Vec3::Y, &Shades::STANDARD).x)
            .collect::<Vec<_>>()
    };
    let flat = light(0.0, 0.0);
    assert!(flat.iter().all(|one| *one == flat[0]));
    let fading = light(1.0, 0.0);
    assert!(fading.windows(2).all(|two| two[1] <= two[0]));
    assert!((fading[10] - 0.0331).abs() < 1e-3, "{}", fading[10]);
    let mottled = light(0.0, 1.0);
    let [low, high] =
        [f32::min, f32::max].map(|pick| mottled.iter().copied().reduce(pick).unwrap());
    assert!(high > 1.1 * low, "{low} to {high}");
    assert!(low > 0.1 * flat[0] && high < 1.9 * flat[0]);
}

#[test]
fn a_flat_curved_blade_has_no_crack_across_it() {
    let form = Form {
        sharp: 0.5,
        width: 0.14,
        full: 0.12,
        hook: -Vec3::Z * 0.12,
        ..Form::default()
    };
    let hard = Bone {
        solid: 1.0,
        form,
        front: Vec3::Z,
        ..Bone::default()
    };
    let joint = |y: f32, z: f32, radius: f32| Joint::new(Vec3::new(0.0, y, z), radius, 0.0);
    let mut armature = Armature::new("root", joint(0.0, -0.3, 0.05));
    let body = armature.grow(
        Armature::ROOT,
        "body",
        joint(0.0, 0.0, 0.05),
        Bone::default(),
    );
    armature.grow(body, "end", joint(0.0, 0.3, 0.05), Bone::default());
    // Hardly longer than it is thick, so many places along it are about as near.
    let root = armature.sprout(body, None, "blade", joint(-0.0034, 0.004, 0.0254));
    armature.set_solid(root, 1.0, form);
    let middle = armature.grow(root, "middle", joint(0.0211, -0.0073, 0.0156), hard.clone());
    armature.grow(middle, "tip", joint(0.0325, -0.0162, 0.0018), hard);
    let field = armature.compile().unwrap();
    let plate = &field.plates()[0];
    // Over the flat of it, close to its rim.
    const COUNT: usize = 300;
    let step = 2.4 * plate.radius / COUNT as f32;
    let at = |i: usize| (i as f32 - 0.5 * COUNT as f32) * step;
    let mut jumps = 0;
    for i in 0..COUNT * COUNT {
        let p = plate.center + Vec3::new(0.0, at(i % COUNT), at(i / COUNT));
        let away = plate.distance(p);
        if away.abs() < 0.02 * plate.thickness {
            let next = [Vec3::Y, Vec3::Z].map(|way| plate.distance(p + way * step));
            jumps += next
                .iter()
                .filter(|next| (*next - away).abs() > 2.0 * step)
                .count();
        }
    }
    assert_eq!(jumps, 0);
}
