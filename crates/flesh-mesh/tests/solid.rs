//! Solids for a resin printer.

use std::collections::HashMap;

use flesh_kernel::{Armature, Bone, Field, Joint, Plate, Vec3};
use flesh_mesh::{Print, Solid, Strand, Surface};

fn joint(p: [f32; 3], radius: f32) -> Joint {
    Joint::new(Vec3::from(p), radius, 0.03)
}

/// A body with a very thin feeler and a loose shell of bone.
fn beetle() -> (Armature, Field) {
    let mut body = Armature::new("hips", joint([0.0, 0.0, 0.0], 0.15));
    let chest = joint([0.0, 0.5, 0.0], 0.16);
    let chest = body.grow(Armature::ROOT, "chest", chest, Bone::default());
    let feeler = joint([0.1, 0.9, 0.1], 0.001);
    body.grow(chest, "feeler", feeler, Bone::default());
    let flesh = body.compile().unwrap();
    let around = (0..24).map(|i| (i as f32 * std::f32::consts::TAU / 24.0).sin_cos());
    let ring = around.map(|(sin, cos)| Vec3::new(0.08 * cos, 0.25 + 0.11 * sin, 0.2));
    let ring: Vec<Vec3> = ring.map(|p| Surface::skin(&flesh).settle(p)).collect();
    body.add_plate(Plate::drawn("shell", &flesh, &ring).unwrap());
    let flesh = body.compile().unwrap();
    (body, flesh)
}

/// Every edge has one face on each side, and none is just a point.
fn assert_closed(solid: &Solid) {
    let mut edges = HashMap::new();
    for face in &solid.faces {
        for k in 0..3 {
            *edges.entry((face[k], face[(k + 1) % 3])).or_insert(0) += 1;
        }
    }
    for ((a, b), count) in &edges {
        assert_ne!(a, b);
        assert_eq!((*count, edges.get(&(*b, *a))), (1, Some(&1)));
    }
}

fn bounds(solid: &Solid) -> [Vec3; 2] {
    let points = || solid.points.iter().copied();
    let low = points().fold(Vec3::INFINITY, Vec3::min);
    [low, points().fold(Vec3::NEG_INFINITY, Vec3::max)]
}

#[test]
fn a_print_is_closed_and_as_large_as_asked() {
    let (_, flesh) = beetle();
    let print = Print {
        size: 60.0,
        ..Print::default()
    };
    let solid = Solid::new(&flesh, &print).unwrap();
    assert_closed(&solid);
    assert_eq!(solid.notices, [""; 0]);
    let [low, high] = bounds(&solid);
    // It stands on the ground, and up is z. Thin parts that got thicker may add a little.
    assert!(low.z.abs() < 1e-3);
    assert!((high.z - 60.0).abs() < print.least, "{high}");
    assert!((high - low).max_element() < 60.0 + print.least);
}

#[test]
fn thin_parts_get_thick_enough_to_print() {
    let (_, flesh) = beetle();
    let print = Print {
        size: 60.0,
        ..Print::default()
    };
    let solid = Solid::new(&flesh, &print).unwrap();
    let [_, high] = bounds(&solid);
    // Near the tip of the feeler, all there is belongs to it.
    let tip = solid
        .points
        .iter()
        .filter(|p| p.z > high.z - 3.0 && p.z < high.z - 2.0);
    let (mut low, mut top) = (f32::INFINITY, f32::NEG_INFINITY);
    tip.for_each(|p| (low, top) = (low.min(p.y), top.max(p.y)));
    assert!(top - low > 0.75, "{}", top - low);
}

#[test]
fn a_hollow_print_has_even_walls_and_drains() {
    let (_, flesh) = beetle();
    let solid = |wall| {
        let print = Print {
            size: 80.0,
            wall,
            ..Print::default()
        };
        Solid::new(&flesh, &print).unwrap()
    };
    let (full, hollow) = (solid(None), solid(Some(2.0)));
    assert_closed(&hollow);
    assert_eq!(hollow.drains, 2);
    assert!(hollow.volume < 0.6 * full.volume);
    // Points inside are as far from the outside as the walls are thick, or in a hole.
    let mut near: HashMap<[i32; 3], Vec<Vec3>> = HashMap::new();
    let cube = |p: Vec3| (p / 2.0).floor().as_ivec3().to_array();
    for p in &full.points {
        near.entry(cube(*p)).or_default().push(*p);
    }
    let away = |p: &Vec3| {
        let [x, y, z] = cube(*p);
        let beside = (0..343).map(|i| [x + i % 7 - 3, y + i / 7 % 7 - 3, z + i / 49 - 3]);
        let all = beside.filter_map(|cube| near.get(&cube)).flatten();
        all.map(|q| p.distance(*q)).fold(f32::INFINITY, f32::min)
    };
    let inside: Vec<f32> = hollow.points.iter().step_by(50).map(away).collect();
    let inside: Vec<f32> = inside.into_iter().filter(|away| *away > 0.5).collect();
    let even = inside
        .iter()
        .filter(|away| (*away - 2.0).abs() < 0.3)
        .count();
    assert!(even * 10 > inside.len() * 9, "{even} of {}", inside.len());
}

#[test]
fn what_is_too_small_for_a_hollow_stays_solid() {
    let mut body = Armature::new("body", joint([0.0, 0.0, 0.0], 0.1));
    body.grow(
        Armature::ROOT,
        "neck",
        joint([0.0, 0.2, 0.0], 0.1),
        Bone::default(),
    );
    let near = Solid::new(&body.compile().unwrap(), &Print::default()).unwrap();
    assert_eq!(near.notices, [""; 0]);
    let print = Print {
        size: 10.0,
        wall: Some(2.0),
        ..Print::default()
    };
    let small = Solid::new(&body.compile().unwrap(), &print).unwrap();
    assert_eq!(small.drains, 0);
    assert!(small.notices[0].contains("no room for a hollow"));
}

#[test]
fn a_long_print_comes_in_pieces_that_peg_together() {
    let (_, flesh) = beetle();
    let print = |most, wall| Print {
        size: 150.0,
        most,
        wall,
        ..Print::default()
    };
    let whole = Solid::new(&flesh, &print(None, None)).unwrap();
    let pieces = Solid::pieces(&flesh, &print(Some(60.0), None)).unwrap();
    assert!((3..=5).contains(&pieces.len()), "{}", pieces.len());
    for piece in &pieces {
        assert_closed(piece);
        let [low, high] = bounds(piece);
        assert!(low.z.abs() < 1e-3);
        assert!((high - low).max_element() < 60.5, "{}", high - low);
    }
    let volume = |pieces: &[Solid]| pieces.iter().map(|piece| piece.volume).sum::<f32>();
    // Only the room around the pegs is missing.
    let missing = whole.volume - volume(&pieces);
    assert!((0.01..0.05 * whole.volume).contains(&missing), "{missing}");
    // Every hollow drains through a cut, or has holes of its own.
    let hollow = Solid::pieces(&flesh, &print(Some(60.0), Some(2.0))).unwrap();
    hollow.iter().for_each(assert_closed);
    assert!(
        hollow[0].drains >= 2 * (hollow.len() - 2),
        "{}",
        hollow[0].drains
    );
    assert!(
        volume(&hollow) < 0.75 * whole.volume,
        "{} of {}",
        volume(&hollow),
        whole.volume
    );
}

#[test]
fn hair_and_feathers_grow_out_of_the_print() {
    let (_, flesh) = beetle();
    let root = Surface::skin(&flesh).settle(Vec3::new(0.0, 0.25, -0.3));
    // Far too fine for a printer, and one that is wide and flat.
    let spike = |k: usize| (root - Vec3::Z * (0.02 * k as f32), 1e-4);
    let blade = |k: usize| (root - Vec3::new(0.02, 0.0, 0.02) * k as f32, 0.01);
    let strands = [
        Strand {
            points: (0..8).map(spike).collect(),
            side: None,
        },
        Strand {
            points: (0..8).map(blade).collect(),
            side: Some(Vec3::Y),
        },
    ];
    let print = Print {
        size: 60.0,
        ..Print::default()
    };
    let [solid] = &Solid::with_strands(&flesh, &strands, &print).unwrap()[..] else {
        panic!("it is one piece");
    };
    assert_closed(solid);
    // Nothing comes off.
    assert_eq!(solid.notices, [""; 0]);
    let deep = |solid: &Solid| {
        let [low, high] = bounds(solid);
        (high.y - low.y) / (high.z - low.z)
    };
    let bald = Solid::new(&flesh, &print).unwrap();
    assert!(deep(solid) > 1.1 * deep(&bald));
}
