//! Skin that is pulled tight.

use std::sync::Arc;

use flesh_kernel::*;

/// A trunk that is broader than deep.
fn trunk(tight: f32) -> Armature {
    let joint = |y: f32, radius: f32| Joint::new(Vec3::Y * y, radius, 0.02);
    let bone = || Bone {
        sections: [CrossSection::new(1.35, 0.0, 0.0); 2],
        ..Bone::default()
    };
    let mut body = Armature::new("pelvis", joint(0.0, 0.12));
    let root = body.find("pelvis").unwrap();
    let belly = body.grow(root, "belly", joint(0.22, 0.115), bone());
    body.grow(belly, "chest", joint(0.5, 0.13), bone());
    body.set_tight(tight);
    body
}

/// The flesh with its clay on.
fn dressed(tight: f32, strokes: &[Vec<Scar>]) -> Field {
    let mut rest = trunk(tight).compile().unwrap();
    let mut clay = Clay::new(rest.clone());
    clay.follow(&rest, strokes);
    rest.set_clay(Some(Arc::new(clay)));
    rest
}

/// How far from the middle the skin is at a height, looking from a side.
fn breadth(flesh: &Field, y: f32, turn: f32) -> f32 {
    let out = Vec3::new(turn.cos(), 0.0, turn.sin());
    let from = Vec3::Y * y + out;
    let at = flesh.raycast(from, -out).expect("there is skin");
    1.0 - at.distance(from)
}

#[test]
fn skin_gets_tighter_and_stops_at_the_bone() {
    let bodies = [0.0, 0.3, 1.0].map(|tight| dressed(tight, &[]));
    for i in 0..60 {
        let (y, turn) = (0.05 + 0.4 * (i as f32 / 60.0), i as f32 * 2.4);
        let [loose, some, tight] = [0, 1, 2].map(|i| breadth(&bodies[i], y, turn));
        assert!(
            some < loose - 0.002 && tight < some,
            "{loose} {some} {tight}"
        );
        assert!(tight > 0.35 * 0.115, "it went into the bone: {tight}");
    }
}

#[test]
fn tight_skin_is_smooth() {
    let flesh = dressed(1.0, &[]);
    // Up along it, a bump or a crease would show as a bend.
    let step = 0.004;
    for side in 0..12 {
        let turn = side as f32 * 0.52;
        let line: Vec<_> = (0..80)
            .map(|i| breadth(&flesh, 0.08 + step * i as f32, turn))
            .collect();
        for three in line.windows(3) {
            let bend = (three[0] - 2.0 * three[1] + three[2]).abs() / step;
            assert!(bend < 0.15, "{bend} at side {side}");
        }
    }
}

#[test]
fn sculpting_stays_on_top() {
    let bump = |tight: f32| {
        let bare = dressed(tight, &[]);
        let mold = Clay::new(trunk(0.0).compile().unwrap());
        let mut scar = Scar::sculpting(Brush::Clay, 0.03, 1.0);
        let at = trunk(0.0).compile().unwrap();
        for i in 0..8 {
            let from = Vec3::new(0.01 * i as f32, 0.25, 1.0);
            scar.extend(mold.bind(at.raycast(from, -Vec3::Z).unwrap()));
        }
        let carved = dressed(tight, &[vec![scar]]);
        let front = std::f32::consts::FRAC_PI_2;
        breadth(&carved, 0.25, front) - breadth(&bare, 0.25, front)
    };
    let [loose, tight] = [0.0, 0.7].map(bump);
    assert!(loose > 0.002, "there is a bump: {loose}");
    assert!(tight > 0.6 * loose, "{tight} is left of {loose}");
}

#[test]
fn a_thicker_bone_holds_the_skin_out() {
    let waist = |core: f32| {
        let mut body = trunk(1.0);
        for name in ["pelvis", "belly", "chest"] {
            let joint = body.find(name).unwrap();
            body.set_core(joint, Some(core));
        }
        let mut rest = body.compile().unwrap();
        let mut clay = Clay::new(rest.clone());
        clay.follow(&rest, &[]);
        rest.set_clay(Some(Arc::new(clay)));
        breadth(&rest, 0.25, 0.0)
    };
    let [thin, thick] = [0.2, 0.9].map(waist);
    assert!(thick > thin + 0.008, "{thin} {thick}");
    // The skin lies on it, and does not go in.
    assert!(thick > 0.9 * 0.115, "{thick}");
}

/// The trunk with guts at the front of its belly.
fn gutted(tight: f32, full: f32, out: f32) -> Field {
    let mut body = trunk(tight);
    body.add_sac(Sac {
        name: "guts".into(),
        home: "belly".into(),
        along: 1.0,
        at: Vec3::new(0.0, 0.0, out),
        size: Vec3::new(0.9, 0.9, 0.8),
        full,
    });
    let mut rest = body.compile().unwrap();
    let mut clay = Clay::new(rest.clone());
    clay.follow(&rest, &[]);
    rest.set_clay(Some(Arc::new(clay)));
    rest
}

const FRONT: f32 = std::f32::consts::FRAC_PI_2;

#[test]
fn full_guts_hold_the_belly_out_and_empty_ones_let_it_cave_in() {
    for tight in [0.0, 0.6] {
        let plain = breadth(&dressed(tight, &[]), 0.22, FRONT);
        let front = [0.0, 0.5, 1.0].map(|full| breadth(&gutted(tight, full, 0.6), 0.22, FRONT));
        assert!(
            (front[0] - plain).abs() < 1e-3,
            "nothing in it: {front:?} {plain}"
        );
        assert!(
            front[2] > front[1] - 1e-4 && front[2] > plain + 0.02,
            "{front:?} {plain}"
        );
        // As far as the guts go: 0.6 and 0.8 of how thick it is.
        assert!((front[2] - 1.4 * 0.115).abs() < 0.01, "{front:?}");
    }
    let [loose, tight] = [0.0, 0.8].map(|tight| breadth(&gutted(tight, 0.0, 0.6), 0.22, FRONT));
    assert!(tight < loose - 0.02, "{tight} {loose}");
}

#[test]
fn a_huge_gut_is_whole_and_leaves_the_back_alone() {
    let flesh = gutted(0.0, 1.6, 1.2);
    let front = breadth(&flesh, 0.22, FRONT);
    assert!(front > 2.2 * 0.115, "{front}");
    let back = |flesh: &Field| breadth(flesh, 0.22, -FRONT);
    assert!((back(&flesh) - back(&dressed(0.0, &[]))).abs() < 2e-3);
    let step = 0.005;
    let line: Vec<_> = (0..60)
        .map(|i| breadth(&flesh, 0.08 + step * i as f32, FRONT))
        .collect();
    for two in line.windows(2) {
        assert!((two[0] - two[1]).abs() < 8.0 * step, "torn: {two:?}");
    }
}

#[test]
fn guts_that_get_bigger_show_on_clay_that_is_there() {
    let body = |full| {
        let mut body = trunk(0.5);
        body.add_sac(Sac {
            name: "guts".into(),
            home: "belly".into(),
            along: 0.5,
            at: Vec3::Z * 0.3,
            size: Vec3::splat(0.9),
            full,
        });
        body.compile().unwrap()
    };
    let front = |clay: &Clay, rest: &Field| {
        let mut flesh = rest.clone();
        flesh.set_clay(Some(Arc::new(clay.clone())));
        breadth(&flesh, 0.11, std::f32::consts::FRAC_PI_2)
    };
    let [small, big] = [0.6, 1.4].map(body);
    let mut clay = Clay::new(small.clone());
    clay.follow(&small, &[]);
    let before = front(&clay, &small);
    clay.follow(&big, &[]);
    let after = front(&clay, &big);
    let mut fresh = Clay::new(big.clone());
    fresh.follow(&big, &[]);
    let wanted = front(&fresh, &big);
    assert!(wanted > before + 0.01, "{before} {wanted}");
    assert!((after - wanted).abs() < 1e-3, "{after} instead of {wanted}");
}
