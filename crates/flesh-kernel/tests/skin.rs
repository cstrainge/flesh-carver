//! Skin and fat that hang, ripple and slide.

use std::sync::Arc;

use flesh_kernel::{Armature, Bone, Field, Joint, JointId, Pose, Quat, Skin, Vec3};

const FRAME: f32 = 1.0 / 60.0;

/// A thick body lying along x, with a thinner limb at its end.
fn body() -> (Armature, JointId) {
    let joint = |x, radius| Joint::new(Vec3::new(x, 0.0, 0.0), radius, 0.03);
    let mut body = Armature::new("hip", joint(-0.3, 0.12));
    let chest = body.grow(Armature::ROOT, "chest", joint(0.1, 0.13), Bone::default());
    body.grow(chest, "hand", joint(0.5, 0.05), Bone::default());
    (body, chest)
}

fn worn(body: &Armature, pose: &Pose, skin: &Skin) -> Field {
    let mut flesh = body.compile_posed(pose).unwrap();
    flesh.set_drift(skin.drift().map(Arc::new));
    flesh
}

/// How high the skin is above the bone at `x`, seen from `way`.
fn height(flesh: &Field, x: f32, way: Vec3) -> f32 {
    let at = Vec3::new(x, 0.0, 0.0);
    let from = at + way;
    flesh.raycast(from, -way).expect("it is there").distance(at)
}

fn turned() -> Pose {
    let mut pose = Pose::default();
    pose.bend(Armature::ROOT, Quat::from_rotation_x(std::f32::consts::PI));
    pose
}

/// Moves the body by `by` at once, and tells how far off its place the skin is after that,
/// frame by frame.
fn shoved(jiggle: f32, by: Vec3, frames: usize) -> Vec<f32> {
    let (body, _) = body();
    let mut skin = Skin::new(&body, jiggle).unwrap();
    let flesh = body.compile().unwrap();
    for _ in 0..3 {
        skin.advance(&flesh, FRAME);
    }
    let mut pose = Pose::default();
    pose.shift(by);
    let flesh = body.compile_posed(&pose).unwrap();
    let at = by - Vec3::X * 0.1 + Vec3::Z * 0.125;
    let away = (0..frames).map(|_| {
        skin.advance(&flesh, FRAME);
        skin.drift()
            .map_or(0.0, |drift| drift.at(at).dot(by.normalize()))
    });
    away.collect()
}

#[test]
fn a_body_at_rest_keeps_its_shape() {
    let (body, _) = body();
    let mut skin = Skin::new(&body, 1.0).unwrap();
    let flesh = body.compile().unwrap();
    for _ in 0..60 {
        assert!(!skin.advance(&flesh, FRAME));
    }
    assert!(
        skin.drift().is_none(),
        "{:?}",
        skin.drift().map(|d| d.most())
    );
}

#[test]
fn it_hangs_when_the_body_is_turned_over() {
    let (body, _) = body();
    let mut last = 0.0;
    for jiggle in [0.0, 0.3, 1.0] {
        let mut skin = Skin::new(&body, jiggle).unwrap();
        skin.advance(&body.compile().unwrap(), FRAME);
        let flesh = body.compile_posed(&turned()).unwrap();
        let mut is_moving = true;
        for _ in 0..900 {
            is_moving = skin.advance(&flesh, FRAME);
        }
        assert!(!is_moving, "it settles, {jiggle}");
        let flesh = worn(&body, &turned(), &skin);
        let below = height(&flesh, -0.1, Vec3::NEG_Y) - height(&flesh, -0.1, Vec3::Y);
        println!("jiggle {jiggle}: hangs {below}");
        assert!(below >= last - 1e-4, "{jiggle}: {below} {last}");
        last = below;
    }
    assert!((0.01..0.12).contains(&last), "{last}");
}

#[test]
fn meat_shivers_and_a_waterbed_rolls() {
    let by = Vec3::X * 0.05;
    let still = shoved(0.0, by, 60);
    assert!(still.iter().all(|away| *away == 0.0));
    let [meat, water] = [0.2, 1.0].map(|jiggle| shoved(jiggle, by, 180));
    let swings = |away: &[f32]| away.windows(2).filter(|w| w[0] * w[1] < 0.0).count();
    let after = |away: &[f32], from: usize| {
        away[from..]
            .iter()
            .fold(0.0, |most: f32, a| most.max(a.abs()))
    };
    println!("meat {:?}", &meat[..40]);
    println!("water {:?}", &water[..90]);
    assert!(meat[0] < 0.0 && water[0] < 0.0, "it stays behind at first");
    assert!(swings(&water) >= 3, "it goes back and forth");
    assert!(
        after(&water, 45) > 5.0 * after(&meat, 45),
        "it goes on for longer"
    );
    assert!(after(&meat, 120) < 1e-3, "meat is quiet again");
}

#[test]
fn long_frames_do_no_harm() {
    let (body, chest) = body();
    let mut skin = Skin::new(&body, 1.0).unwrap();
    for i in 0..300 {
        let mut pose = Pose::default();
        pose.bend(chest, Quat::from_rotation_z(1.4 * (i % 2) as f32));
        pose.shift(Vec3::X * (i % 3) as f32);
        let flesh = body.compile_posed(&pose).unwrap();
        skin.advance(&flesh, [0.001, 0.016, 0.1, 3.0][i % 4]);
        if let Some(drift) = skin.drift() {
            assert!(
                drift.most().is_finite() && drift.most() < 0.07,
                "{}",
                drift.most()
            );
            assert!(drift.slope() < 0.71, "{}", drift.slope());
        }
    }
}

#[test]
fn distances_stay_safe_to_step_by() {
    let (body, chest) = body();
    let mut skin = Skin::new(&body, 1.0).unwrap();
    skin.advance(&body.compile().unwrap(), FRAME);
    let mut pose = turned();
    pose.bend(chest, Quat::from_rotation_z(1.2));
    for _ in 0..6 {
        skin.advance(&body.compile_posed(&pose).unwrap(), FRAME);
    }
    let flesh = worn(&body, &pose, &skin);
    assert!(flesh.drift().is_some());
    let bare = body.compile_posed(&pose).unwrap();
    let mut seed = 3u32;
    let mut roll = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as f32 / (1 << 24) as f32 - 0.5
    };
    for _ in 0..40_000 {
        let p = Vec3::new(1.4 * roll(), 1.2 * roll(), 0.6 * roll());
        let q = p + Vec3::new(roll(), roll(), roll()) * 0.004;
        let slope = (flesh.distance(p).value - flesh.distance(q).value).abs() / p.distance(q);
        assert!(
            slope <= flesh.slope_bound() * 1.01,
            "{p}: {slope} over {}, {:?} {:?}, bare {:?}, {} {}",
            p.distance(q),
            flesh.drift().unwrap().at(p),
            flesh.drift().unwrap().at(q),
            [p, q].map(|p| bare.distance(p).value),
            flesh.slope_bound(),
            flesh.drift().unwrap().slope()
        );
    }
}

#[test]
fn skin_is_drawn_in_where_a_joint_stretches_it() {
    let (body, chest) = body();
    let mut skin = Skin::new(&body, 1.0).unwrap();
    skin.advance(&body.compile().unwrap(), FRAME);
    let mut pose = Pose::default();
    pose.bend(chest, Quat::from_rotation_y(1.2));
    let flesh = body.compile_posed(&pose).unwrap();
    for _ in 0..900 {
        skin.advance(&flesh, FRAME);
    }
    let drift = skin.drift().expect("it has moved");
    println!("slides {}", drift.most());
    assert!(drift.most() > 0.002);
}

#[test]
fn what_grows_on_skin_goes_along() {
    let (body, _) = body();
    let mut skin = Skin::new(&body, 1.0).unwrap();
    skin.advance(&body.compile().unwrap(), FRAME);
    let mut pose = Pose::default();
    pose.shift(Vec3::Y * 0.04);
    let flesh = body.compile_posed(&pose).unwrap();
    for _ in 0..3 {
        skin.advance(&flesh, FRAME);
    }
    let worn = worn(&body, &pose, &skin);
    let drift = worn.drift().unwrap();
    assert!(drift.most() > 0.005, "{}", drift.most());
    for x in [-0.3, -0.1, 0.1, 0.3] {
        let root = flesh.raycast(Vec3::new(x, 1.0, 0.0), -Vec3::Y).unwrap();
        let away = worn.distance(drift.carried(root)).value.abs();
        assert!(away < 1e-3, "at {x} it is {away} off the skin");
    }
}
