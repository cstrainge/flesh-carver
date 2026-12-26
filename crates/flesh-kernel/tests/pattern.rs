use flesh_kernel::{Armature, Bone, Joint, Pattern, Plate, Pose, Quat, Vec3};

fn joint(x: f32, y: f32, z: f32, radius: f32) -> Joint {
    Joint::new(Vec3::new(x, y, z), radius, 0.02)
}

/// A fat trunk with a thinner arm.
fn body() -> Armature {
    let mut body = Armature::new("hip", joint(0.0, 0.0, 0.0, 0.15));
    let neck = body.grow(
        Armature::ROOT,
        "neck",
        joint(0.0, 0.6, 0.0, 0.15),
        Bone::default(),
    );
    let elbow = body.grow(neck, "elbow", joint(0.5, 0.6, 0.0, 0.06), Bone::default());
    body.grow(elbow, "hand", joint(1.0, 0.6, 0.0, 0.06), Bone::default());
    body
}

/// An oval on the front of the trunk.
fn oval(body: &Armature, is_rod: bool) -> Plate {
    let flesh = body.compile().unwrap();
    let stroke: Vec<_> = (0..60)
        .map(|i| {
            let (sin, cos) = (i as f32 / 60.0 * if is_rod { 1.5 } else { 6.2 }).sin_cos();
            let from = Vec3::new(0.05 * cos, 0.3 + 0.07 * sin, 1.0);
            flesh.raycast(from, -Vec3::Z).unwrap()
        })
        .collect();
    match is_rod {
        true => Plate::rod("it", &flesh, &stroke).unwrap(),
        false => Plate::drawn("it", &flesh, &stroke).unwrap(),
    }
}

fn corners(body: &Armature, plate: &Plate) -> Vec<Vec3> {
    let flesh = body.compile().unwrap();
    let seat = body.seat_at_rest(&flesh, &plate.home, plate.along).unwrap();
    plate.outline.iter().map(|p| seat.outside(*p)).collect()
}

fn around(corners: &[Vec3]) -> f32 {
    let next = corners.iter().cycle().skip(1);
    corners.iter().zip(next).map(|(a, b)| a.distance(*b)).sum()
}

#[test]
fn lifting_a_plate_and_putting_it_back_changes_nothing() {
    let body = body();
    let mut bent = Pose::default();
    bent.bend(body.find("elbow").unwrap(), Quat::from_rotation_z(1.2));
    for (is_rod, pose) in [(false, Pose::default()), (true, bent)] {
        let plate = oval(&body, is_rod);
        let flesh = body.compile_posed(&pose).unwrap();
        let pattern = Pattern::of(&body, &flesh, &plate).unwrap();
        let back = pattern.laid(&body, &flesh).unwrap();
        assert_eq!(back.home, plate.home);
        for (a, b) in corners(&body, &back).iter().zip(corners(&body, &plate)) {
            assert!(a.distance(b) < 1e-4, "{a} is not {b}");
        }
    }
}

#[test]
fn a_plate_slides_around_the_body_and_onto_the_arm_and_stays_as_big() {
    let body = body();
    let flesh = body.compile().unwrap();
    let plate = oval(&body, false);
    let size = around(&corners(&body, &plate));
    let mut pattern = Pattern::of(&body, &flesh, &plate).unwrap();
    let [along, side] = pattern.ways(&flesh);
    assert!(along.dot(Vec3::Y) > 0.99 && side.x.abs() > 0.99);

    // Once around the trunk leads back to where it was.
    let start = pattern.middle();
    pattern.walk(&flesh, side * 0.15 * std::f32::consts::PI);
    assert!((pattern.middle() + start.with_y(-start.y)).length() < 0.02);
    let behind = pattern.laid(&body, &flesh).unwrap();
    assert!((around(&corners(&body, &behind)) / size - 1.0).abs() < 0.03);
    pattern.walk(
        &flesh,
        pattern.ways(&flesh)[1] * 0.15 * std::f32::consts::PI,
    );
    assert!(pattern.middle().distance(start) < 0.02);

    for i in 1..=20 {
        let to = start.lerp(Vec3::new(0.7, 0.6, 0.06), i as f32 / 20.0);
        pattern.slide_to(&flesh, to);
    }
    let moved = pattern.laid(&body, &flesh).unwrap();
    assert_eq!(&*moved.home, "hand");
    assert!((around(&corners(&body, &moved)) / size - 1.0).abs() < 0.1);
}

#[test]
fn corners_move_come_and_go() {
    let body = body();
    let flesh = body.compile().unwrap();
    let plate = oval(&body, false);
    let old = corners(&body, &plate);
    let mut pattern = Pattern::of(&body, &flesh, &plate).unwrap();
    let to = flesh.raycast(Vec3::new(0.09, 0.42, 1.0), -Vec3::Z).unwrap();
    pattern.move_corner(&flesh, 2, to);
    assert!(pattern.add_corner(&flesh, 4, old[3].midpoint(old[4])));
    let now = corners(&body, &pattern.laid(&body, &flesh).unwrap());
    assert_eq!(now.len(), old.len() + 1);
    for (i, corner) in now.iter().enumerate() {
        let wanted = match i {
            2 => to,
            4 => old[3].midpoint(old[4]),
            i if i > 4 => old[i - 1],
            i => old[i],
        };
        assert!(
            corner.distance(wanted) < 2e-3,
            "{i}: {corner} is not {wanted}"
        );
    }
    while pattern.len() > 3 {
        assert!(pattern.remove_corner(0));
    }
    assert!(!pattern.remove_corner(0));
}
