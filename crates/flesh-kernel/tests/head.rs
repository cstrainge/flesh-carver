use flesh_kernel::{HeadMap, PosedHead, Quat, Vec3};

fn deer() -> PosedHead {
    PosedHead {
        map: HeadMap::deer(),
        origin: Vec3::new(0.1, -0.2, 0.3),
        turn: Quat::from_rotation_y(0.7) * Quat::from_rotation_x(-0.4),
        length: 0.29,
    }
}

/// Points around a head, the same every time.
fn points(head: &PosedHead) -> impl Iterator<Item = Vec3> {
    let (center, radius) = head.bounding_sphere();
    let spread = move |i: usize, step: f64| ((i as f64 * step).fract() * 2.0 - 1.0) as f32;
    (1..20_000).map(move |i| {
        let p = Vec3::new(
            spread(i, 0.8191725),
            spread(i, 0.6710436),
            spread(i, 0.5497005),
        );
        center + p * radius * 1.3
    })
}

#[test]
fn both_sides_are_the_same() {
    let head = deer();
    for p in points(&head) {
        let q = head.turn.inverse() * (p - head.origin);
        let other = head.origin + head.turn * (q * Vec3::new(-1.0, 1.0, 1.0));
        let gap = head.distance(p).value - head.distance(other).value;
        assert!(gap.abs() < 1e-5, "{gap} at {q}");
    }
}

#[test]
fn never_changes_faster_than_it_says() {
    let head = deer();
    let slope = head.distance(Vec3::ZERO).slope;
    assert!(slope < 2.5, "{slope}");
    for p in points(&head) {
        let here = head.distance(p).value;
        // No ray ever goes deep inside.
        if here < -0.005 {
            continue;
        }
        for e in [Vec3::X, Vec3::Y, Vec3::Z, Vec3::ONE.normalize()] {
            let there = head.distance(p + e * 1e-3).value;
            let steep = (there - here).abs() / 1e-3;
            assert!(steep <= slope + 1e-3, "{steep} > {slope}, {here} away");
        }
    }
}

#[test]
fn stays_inside_its_sphere() {
    let head = deer();
    let (center, radius) = head.bounding_sphere();
    for p in points(&head) {
        assert!(head.distance(p).value > 0.0 || p.distance(center) <= radius);
    }
}

#[test]
fn has_the_proportions_of_a_deer() {
    let map = HeadMap::deer();
    let wide = |along: f32| map.radius(along, 0.4);
    // The skull is widest around the eyes, and the muzzle is slim.
    assert!(wide(0.45) > 1.6 * wide(0.85));
    // The jaw is deepest in the cheek, and gets shallow toward the chin.
    assert!(map.radius(0.4, 0.95) > 1.3 * map.radius(0.85, 0.95));
}
