use flesh_kernel::{Brush, Clay, CrossSection, Field, Part, Scar, TaperedCapsule, Vec3};
use std::sync::Arc;

/// A flat limb along x, with its rim up.
fn blade() -> Field {
    let section = CrossSection {
        flatten: 0.75,
        ..Default::default()
    };
    let [from, to] = [-0.3, 0.3].map(|x| Vec3::new(x, 0.0, 0.0));
    let limb = TaperedCapsule::new(from, to, 0.1, 0.08, Vec3::Z, [section; 2]);
    Field::new(vec![Part {
        name: "blade".into(),
        rest: limb,
        posed: limb,
        softness: 0.0,
        detail: None,
        is_muscle: false,
        continues: false,
    }])
}

/// A stroke along the rim, a little beside it.
fn along_rim(clay: &Clay, strength: f32) -> Scar {
    let mut stroke = Scar::sculpting(Brush::Edge, 0.03, strength);
    for i in 0..60 {
        let from = Vec3::new(-0.13 + i as f32 * 0.0045, 0.4, 0.006);
        let p = clay.mold().raycast(from, -Vec3::Y).expect("it is below");
        stroke.extend(clay.bind(p));
    }
    stroke
}

/// Where the top of the rim is, and how thick it is a little below that.
fn rim(clay: &Clay) -> (f32, f32) {
    let mut body = clay.mold().clone();
    body.set_clay(Some(Arc::new(clay.clone())));
    let is_in = |y: f32, z: f32| body.distance(Vec3::new(0.0, y, z)).value < 0.0;
    let steps = |n: i32| (-n..n).map(|i| i as f32 * 0.0002);
    let top = steps(1000)
        .filter(|y| steps(200).any(|z| is_in(*y, z)))
        .fold(f32::MIN, f32::max);
    let thick = steps(200).filter(|z| is_in(top - 0.002, *z)).count();
    (top, thick as f32 * 0.0002)
}

#[test]
fn edge_makes_a_rim_keen_and_the_other_way_flat() {
    let bare = Clay::new(blade());
    let [mut keen, mut flat] = [bare.clone(), bare.clone()];
    keen.add(&[along_rim(&bare, 0.6)]);
    flat.add(&[along_rim(&bare, -0.6)]);
    let [bare, keen, flat] = [bare, keen, flat].map(|clay| rim(&clay));
    assert!(keen.1 < 0.6 * bare.1, "{keen:?} {bare:?}");
    assert!(keen.0 > bare.0 - 0.002, "{keen:?} {bare:?}");
    assert!(flat.0 < bare.0 - 0.002, "{flat:?} {bare:?}");
    assert!(flat.1 > 1.1 * bare.1, "{flat:?} {bare:?}");
}

#[test]
fn edge_is_the_same_whether_drawn_bit_by_bit_or_at_once() {
    let mut at_once = Clay::new(blade());
    let stroke = along_rim(&at_once, 0.6);
    let mut by_bits = at_once.clone();
    at_once.add(std::slice::from_ref(&stroke));
    by_bits.begin();
    let count = stroke.points().len();
    for i in (0..count).step_by(7) {
        by_bits.sculpt(&stroke, i..count.min(i + 7));
    }
    by_bits.finish(&[stroke]);
    assert_eq!(at_once.high(), by_bits.high());
    assert_eq!(at_once.depth(), by_bits.depth());
    assert_eq!(rim(&at_once), rim(&by_bits));
}
