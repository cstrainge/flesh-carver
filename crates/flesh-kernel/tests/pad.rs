//! Fat that is painted on.

use std::sync::Arc;

use flesh_kernel::*;

const FIRM: FatKind = FatKind {
    thick: 0.5,
    loose: 0.0,
    hang: 0.0,
    lumps: 0.0,
};

fn trunk() -> Armature {
    trunk_of(0.12)
}

fn trunk_of(thick: f32) -> Armature {
    let joint = |y: f32| Joint::new(Vec3::Y * y, thick, 0.02);
    let mut body = Armature::new("pelvis", joint(0.0));
    let belly = body.grow(Armature::ROOT, "belly", joint(0.25), Bone::default());
    body.grow(belly, "chest", joint(0.5), Bone::default());
    body
}

/// A trunk with fat on its front, from a little below the middle to a little above it.
fn painted(kind: FatKind) -> Armature {
    painted_on(trunk(), kind)
}

fn painted_on(mut body: Armature, kind: FatKind) -> Armature {
    let rest = body.compile().unwrap();
    let clay = Clay::new(rest.clone());
    let mut dabs = Scar::painting("fat".into(), 0.1, 1.0);
    for i in 0..=10 {
        let from = Vec3::new(0.0, 0.17 + 0.016 * i as f32, 1.0);
        dabs.extend(clay.bind(rest.raycast(from, -Vec3::Z).unwrap()));
    }
    let mut mask = Mask::new("fat".into(), &rest);
    mask.follow(&rest, &[vec![dabs]]);
    let smear = Arc::new(Smear::new(&mask, &rest).expect("there is paint"));
    body.set_pads(vec![Pad { smear, kind }]);
    body
}

fn dressed(body: &Armature) -> Field {
    let mut rest = body.compile().unwrap();
    let mut clay = Clay::new(rest.clone());
    clay.follow(&rest, &[]);
    rest.set_clay(Some(Arc::new(clay)));
    rest
}

/// How far the skin is in front of the middle, or behind it.
fn out(flesh: &Field, y: f32, way: Vec3) -> f32 {
    let at = flesh.raycast(Vec3::Y * y + way, -way).expect("skin");
    at.dot(way)
}

#[test]
fn painted_fat_is_thick_where_it_is_painted_only() {
    let flesh = dressed(&painted(FIRM));
    let bare = dressed(&trunk());
    let more = |y, way| out(&flesh, y, way) - out(&bare, y, way);
    let front = more(0.25, Vec3::Z);
    // Half of the thickest there is, on a limb this thick.
    assert!((0.035..0.075).contains(&front), "{front}");
    let behind = more(0.25, Vec3::NEG_Z);
    assert!(behind.abs() < 1e-3, "{behind}");
    assert!(more(0.52, Vec3::Z).abs() < 1e-3);
    // No step where the paint ends.
    let line: Vec<f32> = (0..120).map(|i| more(0.004 * i as f32, Vec3::Z)).collect();
    for pair in line.windows(2) {
        assert!((pair[0] - pair[1]).abs() < 0.006, "{pair:?}");
    }
}

#[test]
fn hanging_fat_sinks_to_the_bottom_of_its_patch() {
    let hanging = dressed(&painted(FatKind { hang: 1.0, ..FIRM }));
    let firm = dressed(&painted(FIRM));
    let [low, high] = [0.19, 0.31].map(|y| {
        let [hangs, stays] = [&hanging, &firm].map(|flesh| out(flesh, y, Vec3::Z));
        hangs - stays
    });
    assert!(low > 0.005 && high < -0.01, "{low} {high}");
}

#[test]
fn lumps_are_uneven() {
    let bare = dressed(&trunk());
    let rough = |lumps| {
        let flesh = dressed(&painted(FatKind { lumps, ..FIRM }));
        let line = (0..40).map(|i| 0.2 + 0.0025 * i as f32);
        let line: Vec<f32> = line
            .map(|y| out(&flesh, y, Vec3::Z) - out(&bare, y, Vec3::Z))
            .collect();
        let bend = line.windows(9).map(|w| (w[0] + w[8] - 2.0 * w[4]).abs());
        bend.sum::<f32>()
    };
    let [even, uneven] = [0.0, 1.0].map(rough);
    assert!(uneven > 1.5 * even, "{even} {uneven}");
}

#[test]
fn only_loose_paint_swings() {
    let body = painted(FatKind { loose: 0.9, ..FIRM });
    assert!(body.is_loose() && !painted(FIRM).is_loose());
    let rest = body.compile().unwrap();
    let mut skin = Skin::new(&body, 0.0).unwrap();
    skin.advance(&rest, 0.0);
    skin.slap();
    let (mut front, mut behind) = (0.0f32, 0.0f32);
    for _ in 0..30 {
        skin.advance(&rest, 1.0 / 60.0);
        if let Some(drift) = skin.drift() {
            front = front.max(drift.at(Vec3::new(0.0, 0.25, 0.12)).length());
            behind = behind.max(drift.at(Vec3::new(0.0, 0.25, -0.12)).length());
        }
    }
    assert!(front > 0.004 && behind < 0.1 * front, "{front} {behind}");
}

#[test]
fn firm_paint_keeps_still_on_a_loose_creature() {
    let swing = |body: &Armature| {
        let rest = body.compile().unwrap();
        let mut skin = Skin::new(body, 0.8).unwrap();
        skin.advance(&rest, 0.0);
        skin.slap();
        let swings = (0..30).map(|_| {
            skin.advance(&rest, 1.0 / 60.0);
            let drift = skin.drift();
            drift.map_or(0.0, |d| d.at(Vec3::new(0.0, 0.25, 0.12)).length())
        });
        swings.fold(0.0, f32::max)
    };
    let [bare, firm] = [&trunk(), &painted(FIRM)].map(swing);
    assert!(firm < 0.3 * bare, "{bare} {firm}");
}

#[test]
fn steep_fat_has_no_steps() {
    let flesh = dressed(&painted(FatKind { thick: 0.9, ..FIRM }));
    for x in [0.0, 0.01, 0.02] {
        let depth = |y: f32| {
            let from = Vec3::new(x, y, 1.0);
            flesh.raycast(from, -Vec3::Z).expect("skin").z
        };
        // From the top of it to where it starts to level out.
        let line: Vec<f32> = (0..40).map(|i| depth(0.25 + 0.002 * i as f32)).collect();
        let bends = line.windows(5).map(|w| (w[0] + w[4] - 2.0 * w[2]).abs());
        let most = bends.fold(0.0, f32::max);
        assert!(most < 0.8e-3, "{most} at {x}");
    }
}

#[test]
fn fat_goes_along_when_the_body_gets_a_little_thicker() {
    let [slim, stout] = [0.12, 0.135].map(|thick| painted_on(trunk_of(thick), FIRM));
    let fresh = dressed(&stout);
    let mut rest = stout.compile().unwrap();
    let before = slim.compile().unwrap();
    let mut clay = Clay::new(before.clone());
    clay.follow(&before, &[]);
    clay.follow(&rest, &[]);
    rest.set_clay(Some(Arc::new(clay)));
    for i in 0..20 {
        let y = 0.15 + 0.01 * i as f32;
        let [there, wanted] = [&rest, &fresh].map(|flesh| out(flesh, y, Vec3::Z));
        assert!((there - wanted).abs() < 2e-3, "{there} instead of {wanted}");
    }
}
