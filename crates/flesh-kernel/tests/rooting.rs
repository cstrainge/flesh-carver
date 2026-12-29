//! Limbs that grow out of the side of another.

use flesh_kernel::{Armature, Bone, Field, Joint, Rooting, Vec3};

const THICK: f32 = 0.07;

/// A pole along Y, and a small limb with its root `off` from the middle of it.
fn pole(off: f32, way: Vec3) -> Field {
    let joint = |at, radius| Joint::new(at, radius, 0.03);
    let mut body = Armature::new("foot", joint(Vec3::ZERO, THICK));
    let top = joint(Vec3::Y * 0.6, THICK);
    let top = body.grow(Armature::ROOT, "top", top, Bone::default());
    let root = Vec3::new(0.0, 0.3, off);
    let hip = body.sprout(Armature::ROOT, Some((top, 0.5)), "hip", joint(root, 0.025));
    body.grow(hip, "tip", joint(root + way * 0.1, 0.02), Bone::default());
    body.compile().unwrap()
}

/// How sharply the skin turns at most, per millimeter, on lines up the front of the pole, past the root.
fn sharpest(field: &Field) -> f32 {
    let normal = |x: f32, y: f32| {
        let p = field.raycast(Vec3::new(x, y, 1.0), -Vec3::Z)?;
        let slope = |way: Vec3| {
            let way = way * 2e-4;
            field.distance(p + way).value - field.distance(p - way).value
        };
        Some(Vec3::new(slope(Vec3::X), slope(Vec3::Y), slope(Vec3::Z)).normalize())
    };
    let line = |x: f32| {
        let normals = (0..80).filter_map(move |i| normal(x, 0.24 + i as f32 * 1e-3));
        let normals: Vec<Vec3> = normals.collect();
        let turns = normals.windows(2).map(|two| two[0].angle_between(two[1]));
        turns.fold(0.0, f32::max)
    };
    [0.0, 0.01, 0.02].map(line).into_iter().fold(0.0, f32::max)
}

#[test]
fn a_limb_leaves_no_ring_where_it_roots() {
    // Along the skin, with the root right below it.
    for off in [0.045, 0.055, 0.065] {
        let field = pole(off, Vec3::Y);
        let sharpest = sharpest(&field).to_degrees();
        assert!(sharpest < 2.1, "{off}: {sharpest}");
    }
}

#[test]
fn what_connects_it_only_shows_outside() {
    let rooting = |off| {
        let field = pole(off, Vec3::Z);
        let of = |name| field.part(name).unwrap().rooting;
        let drawn = field.groups().iter().flatten();
        let drawn = drawn.filter(|member| &*field.parts()[member.part].name == "hip");
        assert_eq!(drawn.count() == 0, of("hip") == Rooting::Hidden);
        [of("hip"), of("tip")]
    };
    assert_eq!(rooting(0.05), [Rooting::Hidden, Rooting::Melts]);
    assert_eq!(rooting(0.09), [Rooting::GoesOn; 2]);
}

#[test]
fn the_skin_does_not_jump_when_the_root_comes_out() {
    for way in [Vec3::Z, Vec3::new(0.0, 0.7, 0.7)] {
        let [before, after] = [THICK - 1e-4, THICK + 1e-4].map(|off| pole(off, way));
        let mut most = 0.0f32;
        for i in 0..4000 {
            let at = |by: f32| (i as f32 * by).fract() - 0.5;
            let p = Vec3::new(
                0.12 * at(0.618),
                0.3 + 0.16 * at(0.755),
                0.09 + 0.1 * at(0.57),
            );
            let [a, b] = [&before, &after].map(|field| field.distance(p).value);
            if a.abs() < 0.005 {
                most = most.max((a - b).abs());
            }
        }
        assert!(most < 0.002, "{way}: {most}");
    }
}
