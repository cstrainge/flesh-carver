use std::sync::Arc;

use flesh_kernel::{Armature, Bone, Field, Head, HeadMap, Joint, Pose, PosedHead, Quat, Vec3};

/// A neck with a deer's head on it, that nods by `nod`.
fn on_a_neck(nod: f32) -> Field {
    let joint = |y: f32, z: f32, radius: f32| Joint::new(Vec3::new(0.0, y, z), radius, 0.03);
    let mut armature = Armature::new("chest", joint(0.0, 0.0, 0.07));
    let neck = armature.grow(
        Armature::ROOT,
        "neck",
        joint(0.3, 0.1, 0.045),
        Bone::default(),
    );
    armature.grow(neck, "nose", joint(0.28, 0.35, 0.02), Bone::default());
    armature.add_head(Head {
        name: "head".into(),
        home: "nose".into(),
        map: HeadMap::deer(),
        up: Vec3::Y,
        softness: 0.12,
    });
    let mut pose = Pose::default();
    pose.bend(neck, Quat::from_rotation_x(nod));
    armature.compile_posed(&pose).unwrap()
}

fn deer() -> PosedHead {
    on_a_neck(0.4).heads()[0].clone()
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
        let q = head.posed.turn.inverse() * (p - head.posed.origin);
        let other = head.posed.origin + head.posed.turn * (q * Vec3::new(-1.0, 1.0, 1.0));
        let gap = head.distance(p).value - head.distance(other).value;
        assert!(gap.abs() < 1e-5, "{gap} at {q}");
    }
}

#[test]
fn never_changes_faster_than_it_says() {
    let head = deer();
    let slope = head.slope();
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

#[test]
fn turns_with_its_bone() {
    let [still, nodding] = [0.0, 0.7].map(on_a_neck);
    let [a, b] = [&still, &nodding].map(|field| &field.heads()[0]);
    assert_eq!(a.rest, a.posed);
    assert_eq!(a.rest, b.rest);
    // The nose is at the end of the bone, with the top of the head up.
    let nose = a.posed.origin + a.posed.turn * Vec3::Z * a.posed.length;
    assert!(nose.distance(Vec3::new(0.0, 0.28, 0.35)) < 1e-5);
    assert!((a.posed.turn * Vec3::Y).y > 0.95);
    for p in points(a) {
        let carried =
            b.posed.origin + b.posed.turn * (a.posed.turn.inverse() * (p - a.posed.origin));
        let gap = a.distance(p).value - b.distance(carried).value;
        assert!(gap.abs() < 1e-5, "{gap}");
    }
}

#[test]
fn melts_into_the_neck() {
    let field = on_a_neck(0.0);
    let (center, radius) = field.bounding_sphere();
    for p in points(&field.heads()[0]) {
        let here = field.distance(p);
        assert!(here.value <= field.heads()[0].distance(p).value + 1e-6);
        assert!(here.value > 0.0 || p.distance(center) <= radius);
        if here.value < -0.005 {
            continue;
        }
        let there = field.distance(p + Vec3::Y * 1e-3).value;
        assert!((there - here.value).abs() / 1e-3 <= here.slope + 1e-3);
    }
}

#[test]
fn a_pull_takes_the_skin_along_and_leaves_the_rest() {
    let deer = HeadMap::deer();
    // The brow, the cheek, the top of the snout and the chin, both ways.
    for (along, around) in [(0.45, 0.25), (0.4, 0.6), (0.8, 0.0), (0.85, 1.0)] {
        for by in [0.75, 1.4] {
            let pulled = deer.with_pulls(&deer.pull(along, around, by));
            let grown = |along, around| pulled.radius(along, around) / deer.radius(along, around);
            assert!((grown(along, around) - by).abs() < 0.03, "{along} {around}");
            let far = if along < 0.6 { 1.0 } else { 0.0 };
            assert!((grown(far, 1.0 - around) - 1.0).abs() < 0.03);
            // Pulling it back again makes it the deer that it was.
            let back = pulled.with_pulls(&pulled.pull(along, around, 1.0 / by));
            assert!((back.radius(along, around) / deer.radius(along, around) - 1.0).abs() < 0.03);
            assert!(pulled.slope() < 3.0, "{}", pulled.slope());
        }
    }
    assert!(Arc::ptr_eq(&deer.with_pulls(&[]), &deer));
}

#[test]
fn no_pull_turns_a_head_inside_out() {
    let mut map = HeadMap::deer();
    for i in 0..12 {
        let by = if i % 2 == 0 { 0.0 } else { 100.0 };
        let around = (i % 5) as f32 / 4.0;
        map = map.with_pulls(&map.pull(i as f32 / 11.0, around, by));
    }
    assert!(map.radii().iter().all(|radius| *radius > 0.0));
    assert!(map.slope() < 8.0, "{}", map.slope());
}
