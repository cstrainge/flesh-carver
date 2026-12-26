//! Strings make plates move when something else does.

use flesh_kernel::{
    Armature, Beat, Bone, Field, Joint, JointId, Plate, Pose, Quat, Shift, Tie, Vec3,
};

struct Back {
    body: Armature,
    chest: JointId,
    shoulder: JointId,
}

/// A trunk with an arm out of its side and a shoulder blade on its back, which faces +Z.
fn back() -> Back {
    let joint = |x, y, radius| Joint::new(Vec3::new(x, y, 0.0), radius, 0.04);
    let mut body = Armature::new("hips", joint(0.0, 0.0, 0.12));
    let chest = body.grow(
        Armature::ROOT,
        "chest",
        joint(0.0, 0.25, 0.14),
        Bone::default(),
    );
    let neck = body.grow(chest, "neck", joint(0.0, 0.6, 0.12), Bone::default());
    let shoulder = body.sprout(chest, Some((neck, 0.7)), "shoulder", joint(0.13, 0.5, 0.06));
    body.grow(shoulder, "hand", joint(0.45, 0.5, 0.04), Bone::default());
    let flesh = body.compile().unwrap();
    for (name, x) in [("blade", 0.05), ("other", -0.06)] {
        body.add_plate(oval(&flesh, name, x, 0.42));
    }
    Back {
        body,
        chest,
        shoulder,
    }
}

fn oval(flesh: &Field, name: &str, x: f32, y: f32) -> Plate {
    let stroke: Vec<Vec3> = (0..60)
        .map(|i| {
            let (sin, cos) = (i as f32 * 0.105).sin_cos();
            let from = Vec3::new(x + 0.035 * cos, y + 0.05 * sin, 1.0);
            flesh.raycast(from, -Vec3::Z).unwrap()
        })
        .collect();
    let mut plate = Plate::drawn(name, flesh, &stroke).unwrap();
    plate.depth = -0.5;
    plate
}

fn tie(from: &str, to: &str, pull: f32) -> Tie {
    Tie {
        name: format!("{from} to {to}").into(),
        from: from.into(),
        to: vec![to.into()],
        pull,
        lesson: None,
        ripple: 0.0,
    }
}

fn raised(back: &Back, angle: f32) -> Pose {
    let mut pose = Pose::default();
    pose.bend(back.shoulder, Quat::from_rotation_z(angle));
    pose
}

fn blade(back: &Back, pose: &Pose) -> (Vec3, Quat) {
    let flesh = back.body.compile_posed(pose).unwrap();
    let plate = flesh.plate("blade").unwrap();
    (plate.origin, plate.turn)
}

#[test]
fn a_blade_glides_under_the_skin_when_the_arm_goes_up() {
    let mut back = back();
    let rest = blade(&back, &Pose::default());
    let up = raised(&back, 1.2);
    assert!(blade(&back, &up).0.distance(rest.0) < 1e-5, "no string yet");
    assert!(back.body.add_tie(tie("shoulder", "blade", 0.7)));
    assert_eq!(blade(&back, &Pose::default()), rest);
    let moved = blade(&back, &up);
    assert!(moved.0.distance(rest.0) > 0.02);
    assert!(moved.1.angle_between(rest.1) > 0.3);
    // It goes over the ribs, and not through them or away from them.
    let mut bald = back.body.clone();
    bald.remove_plate("blade");
    assert!(bald.ties().is_empty());
    let deep = |at: Vec3, pose| bald.compile_posed(pose).unwrap().distance(at).value;
    assert!((deep(moved.0, &up) - deep(rest.0, &Pose::default())).abs() < 5e-3);

    let mut down = back.body.clone();
    down.tie_mut("shoulder to blade").unwrap().pull = -0.7;
    back.body = down;
    let opposite = blade(&back, &up).0 - rest.0;
    assert!(opposite.dot(moved.0 - rest.0) < 0.0);
}

#[test]
fn it_goes_where_it_was_shown() {
    let mut back = back();
    assert!(back.body.add_tie(tie("shoulder", "blade", 0.6)));
    assert!(back.body.add_tie(tie("chest", "blade", 0.5)));
    let up = raised(&back, 1.0);
    let mut wanted = Shift {
        slide: Vec3::new(0.03, 0.02, 0.0),
        turn: Vec3::Z * 0.5,
        rise: 0.7,
        swell: 0.4,
    };
    assert_eq!(back.body.pupil(&Pose::default(), "blade").unwrap(), None);
    let pupil = back.body.pupil(&up, "blade").unwrap().unwrap();
    assert_eq!(&*pupil, "shoulder to blade");
    assert!(
        !back
            .body
            .teach(&Pose::default(), &pupil, "blade", wanted)
            .unwrap()
    );

    let same = |a: Shift, b: Shift| {
        assert!(a.slide.distance(b.slide) < 1e-5, "{a:?} is not {b:?}");
        assert!(a.turn.distance(b.turn) < 1e-5 && (a.rise - b.rise).abs() < 1e-5);
        assert!((a.swell - b.swell).abs() < 1e-5);
    };
    let now = |back: &Back, pose: &Pose| back.body.shift(pose, "blade").unwrap().unwrap();
    assert!(back.body.teach(&up, &pupil, "blade", wanted).unwrap());
    same(now(&back, &up), wanted);
    let half = Shift {
        slide: wanted.slide * 0.5,
        turn: wanted.turn * 0.5,
        rise: wanted.rise * 0.5,
        swell: wanted.swell * 0.5,
    };
    same(now(&back, &raised(&back, 0.5)), half);

    // Another string can be taught on top, and the first keeps what it knows.
    let mut hunched = up.clone();
    hunched.bend(back.chest, Quat::from_rotation_x(0.8));
    wanted.rise = 1.5;
    assert!(
        back.body
            .teach(&hunched, "chest to blade", "blade", wanted)
            .unwrap()
    );
    same(now(&back, &hunched), wanted);
    wanted.rise = 0.7;
    same(now(&back, &up), wanted);
}

#[test]
fn a_joint_that_carries_the_plate_pulls_too() {
    let mut back = back();
    assert!(back.body.add_tie(tie("chest", "blade", 1.0)));
    let mut pose = Pose::default();
    pose.bend(back.chest, Quat::from_rotation_x(0.6));
    let shift = back.body.shift(&pose, "blade").unwrap().unwrap();
    assert!(shift.slide.length() > 0.02, "{shift:?}");
    // Turning all of the creature is no reason for anything in it to move.
    let mut pose = Pose::default();
    pose.bend(Armature::ROOT, Quat::from_rotation_y(2.0));
    let shift = back.body.shift(&pose, "blade").unwrap().unwrap();
    assert!(shift.slide.length() < 1e-5, "{shift:?}");
}

#[test]
fn plates_can_pull_each_other_but_not_in_circles() {
    let mut back = back();
    assert!(back.body.add_tie(tie("shoulder", "blade", 0.7)));
    assert!(back.body.add_tie(tie("blade", "other", -1.0)));
    assert!(!back.body.add_tie(tie("other", "blade", 1.0)));
    assert!(!back.body.add_tie(tie("blade", "blade", 1.0)));
    assert!(!back.body.add_tie(tie("blade", "other", 0.3)));
    assert!(!back.body.add_tie(tie("tail", "blade", 1.0)));
    assert!(!back.body.add_tie(tie("blade", "hand", 1.0)));
    let up = raised(&back, 0.8);
    let shift = |name| back.body.shift(&up, name).unwrap().unwrap();
    let [a, b] = ["blade", "other"].map(|name| shift(name).slide);
    // They are on either side of the spine, so the opposite is mirrored.
    assert!((a.x - b.x).abs() + (a.y + b.y).abs() < 1e-6, "{a} {b}");
    assert!(shift("blade").slide.length() > 0.01);
    // Cutting the arm off cuts its string.
    back.body.remove(back.shoulder);
    let left: Vec<&str> = back.body.ties().iter().map(|tie| &*tie.name).collect();
    assert_eq!(left, ["blade to other"]);
}

#[test]
fn a_breath_goes_from_rib_to_rib_and_is_mirrored() {
    let mut back = back();
    back.body.add_beat(Beat {
        name: "breath".into(),
        every: 2.0,
        nerves: 0.0,
    });
    let mut breath = tie("breath", "blade", 1.0);
    breath.to.push("other".into());
    breath.ripple = 0.25;
    assert!(back.body.add_tie(breath));
    let shift = |back: &Back, pose: &Pose, name| back.body.shift(pose, name).unwrap().unwrap();
    let mut pose = Pose::default();
    assert_eq!(shift(&back, &pose, "blade"), Shift::default());
    pose.run(0.5);
    let first = shift(&back, &pose, "blade").rise;
    assert!(first > shift(&back, &pose, "other").rise);
    pose.run(0.75);
    assert!((shift(&back, &pose, "other").rise - first).abs() < 1e-5);

    // Held at its fullest, it can be shown to one, and the other learns it too.
    pose.hold("breath", true);
    let wanted = Shift {
        slide: Vec3::new(0.02, 0.01, 0.0),
        turn: Vec3::Z * 0.4,
        rise: 0.0,
        swell: 0.0,
    };
    let string = "breath to blade";
    assert!(back.body.teach(&pose, string, "other", wanted).unwrap());
    let [blade, other] = ["blade", "other"].map(|name| shift(&back, &pose, name));
    assert!((other.slide - wanted.slide).length() < 1e-6);
    assert!((blade.slide - Vec3::new(-0.02, 0.01, 0.0)).length() < 1e-6);
    assert!((blade.turn + wanted.turn).length() < 1e-6);
    let flesh = back.body.compile_posed(&pose).unwrap();
    let [a, b] = ["blade", "other"].map(|name| flesh.plate(name).unwrap().origin);
    let rest = back.body.compile().unwrap();
    let [c, d] = ["blade", "other"].map(|name| rest.plate(name).unwrap().origin);
    assert!((a.x - c.x) * (b.x - d.x) < 0.0, "they part or meet");

    // The string stays with what is left, and the breath stops with the last of it.
    back.body.remove_plate("blade");
    assert_eq!(back.body.ties()[0].to.len(), 1);
    back.body.remove_plate("other");
    assert!(back.body.beats().is_empty());
}
