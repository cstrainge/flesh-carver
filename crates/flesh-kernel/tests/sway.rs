//! Loose plates and limbs lag behind the body, swing past it and settle.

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
    let mut last = Pose::default();
    for i in 0..frames {
        sway.advance(&arm, &last, &flesh, None, frame);
        let angle = (i as f32 * frame / 0.25).min(1.0) * 0.8;
        let pose = turned(shoulder, angle);
        flesh = arm.compile_swaying(&pose, &sway).unwrap();
        last = pose.clone();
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
    assert!(!sway.advance(&arm, &Pose::default(), &rest, None, FRAME));
    let pose = turned(shoulder, 0.5);
    let mut flesh = arm.compile_swaying(&pose, &sway).unwrap();
    assert!(sway.advance(&arm, &pose, &flesh, None, FRAME));
    let mut frames = 0;
    while sway.advance(&arm, &pose, &flesh, None, FRAME) {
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

/// A trunk with a tail of so many bones, 60 cm long, that leaves it along +X.
fn tail(loose: f32, bones: usize) -> Armature {
    let joint = |at: Vec3| Joint::new(at, 0.03, 0.01);
    let mut body = Armature::new("hips", joint(Vec3::ZERO));
    let chest = body.grow(
        Armature::ROOT,
        "chest",
        joint(Vec3::Y * 0.3),
        Bone::default(),
    );
    body.grow(chest, "head", joint(Vec3::Y * 0.4), Bone::default());
    let mut last = Armature::ROOT;
    for i in 0..=bones {
        let at = Vec3::X * (0.02 + 0.6 * i as f32 / bones as f32);
        last = match i {
            0 => body.sprout(last, None, "tail.0", joint(at)),
            _ => body.grow(last, format!("tail.{i}"), joint(at), Bone::default()),
        };
    }
    body.set_loose(last, loose);
    body
}

/// Where the end of the tail is, frame by frame, once the whole body has been turned by a
/// radian in a fifth of a second. Also where it belongs.
fn whip(body: &Armature, held: Option<&str>) -> (Vec<Vec3>, Vec3) {
    let mut sway = Sway::default();
    let flesh = body.compile().unwrap();
    let held = held.map(|name| body.find(name).unwrap());
    let end = |pose: &Pose| body.joints(pose).last().unwrap().1;
    let mut ends = Vec::new();
    let mut pose = Pose::default();
    for i in 0..360 {
        sway.advance(body, &pose, &flesh, held, FRAME);
        ends.push(end(&sway.pose(body, &pose)));
        pose = turned(Armature::ROOT, (i as f32 / 12.0).min(1.0));
    }
    (ends, end(&pose))
}

#[test]
fn a_loose_limb_whips_and_settles() {
    for bones in [1, 2, 5, 12, 40] {
        let (ends, home) = whip(&tail(1.0, bones), None);
        let rest = ends[0];
        let start = Vec3::X * 0.02;
        let angle = |p: Vec3| (p - start).y.atan2((p - start).x);
        let late = angle(ends[14]) / angle(home);
        assert!(
            (-0.2..0.75).contains(&late),
            "{bones} bones got {late} of the way"
        );
        let farthest = ends.iter().map(|p| angle(*p)).fold(f32::MIN, f32::max);
        let past = farthest / angle(home) - 1.0;
        assert!(
            (0.05..0.4).contains(&past),
            "{bones} bones went {past} past it"
        );
        let still = ends.iter().rposition(|p| p.distance(home) > 0.02).unwrap();
        assert!(still < 200, "{bones} bones took {still} frames");
        assert!(ends[359].distance(home) < 1e-3 && rest.distance(home) > 0.4);
    }
    let (ends, home) = whip(&tail(0.0, 5), None);
    assert!(ends[13..].iter().all(|p| p.distance(home) < 1e-5));
}

#[test]
fn only_its_own_limb_is_loose() {
    let mut body = tail(0.7, 4);
    for (joint, _) in body.joints(&Pose::default()) {
        let is_tail = body.name(joint).starts_with("tail");
        assert_eq!(
            body.joint_at_rest(joint).loose,
            if is_tail { 0.7 } else { 0.0 }
        );
    }
    body.set_loose(body.find("chest").unwrap(), 0.2);
    assert_eq!(body.joint_at_rest(body.find("head").unwrap()).loose, 0.2);
    assert_eq!(body.joint_at_rest(body.find("tail.2").unwrap()).loose, 0.7);
}

#[test]
fn what_is_in_the_hand_stays_there() {
    let body = tail(1.0, 5);
    let (ends, home) = whip(&body, Some("tail.5"));
    assert!(ends[13..].iter().all(|p| p.distance(home) < 1e-5));
    // What is beyond the hand still trails.
    let (ends, home) = whip(&body, Some("tail.3"));
    assert!(ends[13].distance(home) > 0.02);
}

#[test]
fn shaking_a_limb_does_not_tear_it_off() {
    for (bones, frame) in [(5, 0.004), (5, FRAME), (5, 0.1), (40, FRAME), (40, 0.1)] {
        let body = tail(1.0, bones);
        let flesh = body.compile().unwrap();
        for pace in [4.0, 7.0, 12.0, 20.0] {
            let mut sway = Sway::default();
            let mut most: f32 = 0.0;
            for i in 0..(6.0 / frame) as usize {
                let pose = turned(Armature::ROOT, 0.3 * (i as f32 * frame * pace).sin());
                sway.advance(&body, &pose, &flesh, None, frame);
                let end = body.joints(&sway.pose(&body, &pose)).last().unwrap().1;
                most = most.max(end.y.atan2(end.x).abs());
            }
            assert!(
                most < 1.1,
                "{most} at {pace} with {bones} bones, {frame} s a frame"
            );
        }
    }
}
