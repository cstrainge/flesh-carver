//! The weight of a body, and what it does to moves.

use flesh_kernel::{Armature, Bone, Floor, Heft, Joint, Lean, Move, Pose, Stance, Vec3};

/// A trunk on two legs, with an arm to one side.
fn walker() -> Armature {
    let joint = |x, y, radius| Joint::new(Vec3::new(x, y, 0.0), radius, 0.01);
    let mut body = Armature::new("pelvis", joint(0.0, 1.0, 0.12));
    let chest = body.grow(
        Armature::ROOT,
        "chest",
        joint(0.0, 1.5, 0.15),
        Bone::default(),
    );
    body.grow(chest, "hand", joint(0.6, 1.5, 0.04), Bone::default());
    for (side, x) in [("left", 0.12), ("right", -0.12)] {
        let hip = joint(x, 0.95, 0.08);
        let hip = body.grow(Armature::ROOT, format!("hip_{side}"), hip, Bone::default());
        let knee = joint(x, 0.5, 0.06);
        let knee = body.grow(hip, format!("knee_{side}"), knee, Bone::default());
        let foot = joint(x, 0.05, 0.05);
        body.grow(knee, format!("foot_{side}"), foot, Bone::default());
    }
    body
}

fn weigh(body: &Armature) -> Heft {
    Heft::new(body, &body.compile().unwrap())
}

/// The body this far from its place, on its feet or off them.
fn moved(body: &Armature, by: Vec3, stands: bool) -> Stance {
    let mut pose = Pose::default();
    pose.shift(by);
    if stands {
        let rest = body.joints(&Pose::default());
        let feet: Vec<_> = rest
            .into_iter()
            .filter(|(joint, _)| body.name(*joint).starts_with("foot"))
            .collect();
        pose = body.plant(&pose, &feet, Vec3::Z);
    }
    Stance::of(body, &pose)
}

fn lean(body: &Armature, it: &Move) -> Lean {
    Lean::new(body, &weigh(body), it, &Floor::level(0.0))
}

#[test]
fn a_ball_weighs_what_a_ball_does() {
    let mut ball = Armature::new("ball", Joint::new(Vec3::Y, 0.1, 0.01));
    let rest = Pose::default();
    let volume = 4.0 / 3.0 * std::f32::consts::PI * 0.1_f32.powi(3);
    let heft = weigh(&ball);
    let dense = heft.mass() / volume;
    assert!((950.0..1100.0).contains(&dense), "{dense}");
    assert!(heft.center(&ball, &rest).distance(Vec3::Y) < 1e-3);
    // Bone is heavier than fat.
    ball.set_core(Armature::ROOT, Some(0.95));
    let bony = weigh(&ball).mass() / volume;
    assert!((1200.0..1350.0).contains(&bony), "{bony}");
}

#[test]
fn the_weight_goes_where_the_limbs_go() {
    let body = walker();
    let heft = weigh(&body);
    let rest = heft.center(&body, &Pose::default());
    assert!(rest.x > 0.005 && rest.x < 0.1, "the arm pulls: {rest}");
    assert!((1.0..1.4).contains(&rest.y), "{rest}");
    let mut up = Pose::default();
    up.bend(
        body.find("chest").unwrap(),
        flesh_kernel::Quat::from_rotation_z(1.5),
    );
    let raised = heft.center(&body, &up);
    assert!(
        raised.y > rest.y + 0.01 && raised.x < rest.x - 0.01,
        "{raised}"
    );
    let mut there = Pose::default();
    there.shift(Vec3::ONE);
    assert!(heft.center(&body, &there).distance(rest + Vec3::ONE) < 1e-4);
}

#[test]
fn what_stands_well_is_left_alone() {
    let body = walker();
    let mut squat = Move::new("squat", 60, true);
    squat.set_key(0, moved(&body, Vec3::ZERO, true));
    squat.set_key(30, moved(&body, Vec3::NEG_Y * 0.2, true));
    let lean = lean(&body, &squat);
    assert!(lean.moments().iter().all(|it| it.stands.len() == 2));
    let worst = lean.moments().iter().map(|it| it.off.length());
    let worst = worst.fold(0.0, f32::max);
    assert!(!lean.is_any_off(), "{worst}");
    // So is what flies and never lands.
    let mut fly = Move::new("fly", 60, true);
    fly.set_key(0, moved(&body, Vec3::Y, false));
    fly.set_key(30, moved(&body, Vec3::Y * 1.5, false));
    assert!(!self::lean(&body, &fly).is_any_off());
}

#[test]
fn what_would_tip_over_gets_back_above_its_feet() {
    let body = walker();
    let mut tips = Move::new("tips", 40, false);
    tips.set_key(0, moved(&body, Vec3::new(0.25, -0.1, 0.0), true));
    let lean = lean(&body, &tips);
    let moment = lean.at(20.0).unwrap();
    let over = moment.center + moment.off;
    assert!(moment.center.x > 0.22, "{moment:?}");
    assert!((over.x - 0.17).abs() < 0.01, "{over}");
    assert!(moment.off.y.abs() < 1e-4 && moment.off.z.abs() < 1e-3);
    // Its feet stay.
    let there = lean.pose(&body, 20.0).unwrap();
    let joints = body.joints(&there);
    for (joint, at) in &moment.stands {
        let now = joints.iter().find(|(other, _)| other == joint).unwrap().1;
        assert!(now.distance(*at) < 0.01, "a foot went from {at} to {now}");
    }
    // Once taken, there is nothing left to say, and the keys are where they were.
    let taken = lean.taken(&body).unwrap();
    assert_eq!(taken.keys().len(), 1);
    assert!(!self::lean(&body, &taken).is_any_off());
}

#[test]
fn a_jump_goes_up_and_down_like_one() {
    let body = walker();
    for loops in [false, true] {
        let mut jump = Move::new("jump", 60, loops);
        // It hangs in the air like a balloon.
        for (frame, up) in [(0, 0.0), (20, 0.0), (24, 0.1), (36, 0.1), (40, 0.0)] {
            jump.set_key(frame, moved(&body, Vec3::Y * up, up == 0.0));
        }
        let lean = lean(&body, &jump);
        let in_air: Vec<usize> = (0..=60)
            .filter(|i| lean.moments()[*i].stands.is_empty())
            .collect();
        let (from, to) = (in_air[0] - 1, in_air[in_air.len() - 1] + 1);
        assert!((20..23).contains(&from) && (38..41).contains(&to));
        let height = |i: usize| lean.moments()[i].center.y + lean.moments()[i].off.y;
        let time = (to - from) as f32 / Move::RATE;
        let top = height((from + to) / 2) - height(from);
        assert!((top - 9.81 * time * time / 8.0).abs() < 0.02, "{top}");
        for i in in_air.iter().skip(1).take(in_air.len() - 2) {
            let falls = height(i - 1) - 2.0 * height(*i) + height(i + 1);
            assert!((falls * 900.0 + 9.81).abs() < 0.1, "{falls} at {i}");
        }
        let taken = lean.taken(&body).unwrap();
        let again = self::lean(&body, &taken);
        let worst = |lean: &Lean| {
            let all = lean.moments().iter().map(|it| it.off.length());
            all.fold(0.0, f32::max)
        };
        println!("{} before, {} after", worst(&lean), worst(&again));
        assert!(worst(&again) < 0.25 * worst(&lean));
    }
}
