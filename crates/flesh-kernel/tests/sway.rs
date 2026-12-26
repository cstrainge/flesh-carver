//! Loose plates lag behind the body, swing past it and settle.

use flesh_kernel::{Armature, Bone, Joint, JointId, Plate, Pose, Quat, Sway, Vec3};

const FRAME: f32 = 1.0 / 60.0;

/// An arm with a plate halfway along, on the side that faces +Z.
fn arm(loose: f32, depth: f32) -> (Armature, JointId) {
    let joint = |x| Joint::new(Vec3::X * x, 0.06, 0.02);
    let mut arm = Armature::new("shoulder", joint(0.0));
    let wrist = arm.grow(Armature::ROOT, "wrist", joint(0.5), Bone::default());
    arm.grow(wrist, "tip", joint(0.7), Bone::default());
    let flesh = arm.compile().unwrap();
    let around = (0..60).map(|i| {
        let (sin, cos) = (i as f32 * 0.105).sin_cos();
        let from = Vec3::new(0.3 + 0.05 * cos, 0.03 * sin, 1.0);
        flesh.raycast(from, -Vec3::Z).unwrap()
    });
    let mut plate = Plate::drawn("plate", &flesh, &around.collect::<Vec<_>>()).unwrap();
    (plate.loose, plate.depth) = (loose, depth);
    arm.add_plate(plate);
    (arm, Armature::ROOT)
}

fn turned(shoulder: JointId, angle: f32) -> Pose {
    let mut pose = Pose::default();
    pose.bend(shoulder, Quat::from_rotation_z(angle));
    pose
}

/// How far the plate is from where it belongs, frame by frame, while the arm swings up
/// for a quarter of a second and then stops.
fn swing(loose: f32, depth: f32, frame: f32) -> Vec<Vec3> {
    let (arm, shoulder) = arm(loose, depth);
    let mut sway = Sway::default();
    let mut flesh = arm.compile().unwrap();
    let frames = (4.0 / frame) as usize;
    let mut away = Vec::new();
    for i in 0..frames {
        sway.advance(&arm, &flesh, frame);
        let angle = (i as f32 * frame / 0.25).min(1.0) * 0.8;
        let pose = turned(shoulder, angle);
        flesh = arm.compile_swaying(&pose, &sway).unwrap();
        let home = arm.compile_posed(&pose).unwrap();
        let [now, home] = [&flesh, &home].map(|flesh| flesh.plate("plate").unwrap());
        away.push(home.turn.inverse() * (now.origin - home.origin));
    }
    away
}

#[test]
fn a_loose_plate_lags_and_settles() {
    let most = |away: &[Vec3]| away.iter().map(|a| a.length()).fold(0.0, f32::max);
    assert_eq!(most(&swing(0.0, 1.5, FRAME)), 0.0);
    let springy = swing(0.2, 1.5, FRAME);
    let floppy = swing(1.0, 1.5, FRAME);
    assert!(most(&springy) > 2e-3);
    assert!(most(&floppy) > 1.5 * most(&springy));
    assert!(most(&floppy) < 0.06, "it stays on its bone");
    for away in [&springy, &floppy] {
        let end = &away[away.len() - 20..];
        assert!(most(end) < 0.15 * most(away), "{} left", most(end));
    }
    // It overshoots: after lagging one way, it goes the other way.
    let side = |a: &Vec3| a.x * floppy[8].x + a.y * floppy[8].y;
    assert!(floppy.iter().any(|a| side(a) < -1e-5));
}

#[test]
fn slow_frames_do_no_harm() {
    for frame in [0.1, 0.03, 0.004] {
        let away = swing(1.0, 1.5, frame);
        assert!(away.iter().all(|a| a.is_finite() && a.length() < 0.08));
    }
}

#[test]
fn it_comes_to_rest_and_then_costs_nothing() {
    for (loose, depth) in [(0.5, -0.6), (1.0, 1.5), (1.0, -2.0)] {
        comes_to_rest(loose, depth);
    }
}

fn comes_to_rest(loose: f32, depth: f32) {
    let (arm, shoulder) = arm(loose, depth);
    let mut sway = Sway::default();
    let rest = arm.compile().unwrap();
    assert!(!sway.advance(&arm, &rest, FRAME));
    let pose = turned(shoulder, 0.5);
    let mut flesh = arm.compile_swaying(&pose, &sway).unwrap();
    assert!(sway.advance(&arm, &flesh, FRAME));
    let mut frames = 0;
    while sway.advance(&arm, &flesh, FRAME) {
        flesh = arm.compile_swaying(&pose, &sway).unwrap();
        frames += 1;
        assert!(frames < 1200, "it never stops");
        // A buried one stays under the skin.
        let plate = flesh.plate("plate").unwrap();
        let above = flesh.raycast(plate.origin + plate.out() * 0.3, -plate.out());
        assert!(depth > 0.0 || flesh.plate_at(above.unwrap()).is_none());
    }
    let home = arm.compile_posed(&pose).unwrap();
    let [a, b] = [&arm.compile_swaying(&pose, &sway).unwrap(), &home]
        .map(|flesh| flesh.plate("plate").unwrap().origin);
    assert!(a.distance(b) < 1e-5);
}
