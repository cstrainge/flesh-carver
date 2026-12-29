//! Locks and limits of joints, in the file.

use flesh_creature::{Document, Shoot, lone};
use flesh_kernel::{Side, Turning, Vec3};
use std::fs;
use std::path::PathBuf;

const BEAST: &str = "creature beast {
    anatomy {
        bone body {
            points = [(0, 0, 0), (0, 0.4, 0), (0, 0.8, 0)]
            radius = 0.1
        }
        bone arm {
            parent = body.points[1.5]
            points = [(0.1, 0, 0), (0.3, 0, 0), (0.5, 0, 0.02), (0.7, 0, 0)]
            radius = 0.05
        }
    }
}";

const HINGE: Turning = Turning::Hinge {
    way: 0.5,
    range: [-0.25, 2.0],
    give: Turning::even(0.1),
    twist: Turning::even(0.2),
    follows: true,
};
const CONE: Turning = Turning::Cone {
    width: 0.9,
    way: -1.0,
    lean: 0.3,
    twist: Turning::even(0.7),
};

fn open(name: &str, text: &str) -> (Document, PathBuf) {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("turning");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join(name);
    fs::write(&path, text).unwrap();
    (Document::open(&path).unwrap(), path)
}

fn turnings(document: &Document, limb: &str) -> Vec<Turning> {
    let body = document.build();
    assert!(body.notices.is_empty(), "{:?}", body.notices);
    let armature = body.armature.unwrap();
    armature.compile().unwrap();
    let joints = (0..).map_while(|i| armature.find(&format!("{limb}.{i}")));
    joints.map(|joint| armature.turning(joint)).collect()
}

#[track_caller]
fn assert_same(a: &[Turning], b: &[Turning]) {
    let numbers = |turning: &Turning| match *turning {
        Turning::Free => [0.0; 9],
        Turning::Locked => [1.0; 9],
        Turning::Hinge {
            way,
            range: [open, closed],
            give,
            twist,
            follows,
        } => [
            2.0,
            way,
            open,
            closed,
            give[0],
            give[1],
            twist[0],
            twist[1],
            f32::from(u8::from(follows)),
        ],
        Turning::Cone {
            width,
            way,
            lean,
            twist,
        } => [3.0, width, way, lean, twist[0], twist[1], 0.0, 0.0, 0.0],
    };
    let is_same = |(a, b): (&Turning, &Turning)| {
        let mut both = numbers(a).into_iter().zip(numbers(b));
        both.all(|(a, b)| (a - b).abs() < 2e-3)
    };
    assert!(
        a.len() == b.len() && a.iter().zip(b).all(is_same),
        "{a:?} {b:?}"
    );
}

#[test]
fn limits_are_one_line_and_come_back() {
    let (mut beast, path) = open("lines.flesh", BEAST);
    for (joint, turning) in [
        ("arm.0", CONE),
        ("arm.1", HINGE),
        ("body.1", Turning::Locked),
    ] {
        assert!(beast.set_turning(joint, turning));
        beast.release();
    }
    beast.save().unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(
        text.contains("turns = [cone(51.6deg, -57.3deg, 17.2deg, 40.1deg), hinge(28.6deg, -14.3deg, 114.6deg, 5.7deg, 11.5deg), free, free]"),
        "{text}"
    );
    assert!(text.contains("turns = [free, lock, free]"), "{text}");
    let again = Document::open(&path).unwrap();
    let free = Turning::Free;
    assert_same(&turnings(&again, "arm"), &[CONE, HINGE, free, free]);
    assert_same(&turnings(&again, "body"), &[free, Turning::Locked, free]);
}

#[test]
fn limits_stay_with_their_joints_when_others_come_and_go() {
    let (mut beast, _) = open("joints.flesh", BEAST);
    let free = Turning::Free;
    assert!(beast.set_turning("arm.2", HINGE));
    beast.release();
    beast.split("arm.1", 0.5).unwrap();
    beast.release();
    let more = [free, free, free, HINGE, free];
    assert_same(&turnings(&beast, "arm"), &more);
    beast.dissolve("arm.1").unwrap();
    beast.release();
    assert_same(&turnings(&beast, "arm"), &[free, free, HINGE, free]);

    let shoot = Shoot {
        from: "arm.3",
        toward: None,
        extend: true,
        base: Vec3::ZERO,
        through: &[],
        tip: Vec3::new(0.9, 0.6, 0.0),
        radii: [0.05, 0.04],
        softness: 0.02,
        called: flesh_creature::Called::Alone,
    };
    assert_eq!(beast.grow(&shoot).unwrap(), "arm.4");
    beast.release();
    assert_same(&turnings(&beast, "arm"), &[free, free, HINGE, free, free]);
    assert!(beast.delete("arm.3"));
    beast.release();
    assert_same(&turnings(&beast, "arm"), &[free, free, HINGE]);
}

#[test]
fn a_copy_on_the_other_side_turns_the_other_way() {
    let (mut beast, _) = open("copy.flesh", BEAST);
    for (joint, turning) in [
        ("arm.0", CONE),
        ("arm.1", HINGE),
        ("arm.2", Turning::Locked),
    ] {
        assert!(beast.set_turning(joint, turning));
        beast.release();
    }
    let body = beast.build().armature.unwrap();
    let part = lone(&body, "arm.1").unwrap();
    beast.copy_across(&part, Side::Left).unwrap();
    let left = turnings(&beast, "arm_left");
    assert_same(&left, &[CONE, HINGE, Turning::Locked, Turning::Free]);
    let right: Vec<_> = left.iter().map(|turning| turning.mirrored()).collect();
    assert_same(&turnings(&beast, "arm_right"), &right);
    assert_ne!(left, right);
}

#[test]
fn one_word_goes_for_the_whole_limb_and_nonsense_is_told() {
    let whole = BEAST.replace("radius = 0.05", "radius = 0.05\n turns = lock");
    let (mut beast, _) = open("whole.flesh", &whole);
    let locked = Turning::Locked;
    assert_same(&turnings(&beast, "arm"), &[locked; 4]);
    assert!(beast.set_turning("arm.1", Turning::Free));
    let some = [locked, Turning::Free, locked, locked];
    assert_same(&turnings(&beast, "arm"), &some);

    for wrong in [
        "[sideways]",
        "[hinge(3)]",
        "[hinge(1, 0, 1, 1)]",
        "[cone(1, 0)]",
        "[hinge(0, 0, 1, (0, 1, 2), 0)]",
        "[hinge((0, 1), 0, 1)]",
        "[4]",
        "[cone(free)]",
    ] {
        let text = BEAST.replace("radius = 0.05", &format!("radius = 0.05\n turns = {wrong}"));
        let (beast, _) = open("wrong.flesh", &text);
        assert_eq!(beast.build().notices.len(), 1, "{wrong}");
    }
}

/// A wrist goes further away from the thumb than toward it, and turns over mostly one way.
#[test]
fn each_side_can_have_a_limit_of_its_own() {
    let (mut beast, path) = open("sides.flesh", BEAST);
    let hinge = |follows: bool| Turning::Hinge {
        way: 0.0,
        range: [-60.0_f32, 70.0].map(f32::to_radians),
        give: [-20.0_f32, 30.0].map(f32::to_radians),
        twist: [-25.0_f32, 0.0].map(f32::to_radians),
        follows,
    };
    let cone = Turning::Cone {
        width: 1.0,
        way: 0.0,
        lean: 0.0,
        twist: [-0.4, 0.9],
    };
    let wanted = [hinge(true), hinge(false), cone];
    for (i, turning) in wanted.into_iter().enumerate() {
        assert!(beast.set_turning(&format!("arm.{i}"), turning));
        beast.release();
    }
    beast.save().unwrap();
    let text = fs::read_to_string(&path).unwrap();
    let line = "hinge(0, -60deg, 70deg, (-20deg, 30deg), (-25deg, 0))";
    assert!(text.contains(line), "{text}");
    let again = Document::open(&path).unwrap();
    assert_same(&turnings(&again, "arm")[..3], &wanted);

    // A left hand has its thumb on the other side.
    let Turning::Hinge { give, twist, .. } = hinge(true).mirrored() else {
        unreachable!()
    };
    assert_eq!(give, [-30.0_f32, 20.0].map(f32::to_radians));
    assert_eq!(twist, [0.0, 25.0_f32.to_radians()]);
}

#[test]
fn what_is_left_out_is_plain() {
    let short = "turns = [cone(60deg), hinge(0, 0, 90deg)]";
    let text = BEAST.replace("radius = 0.05", &format!("radius = 0.05\n {short}"));
    let (mut beast, path) = open("short.flesh", &text);
    let [cone, hinge, ..] = turnings(&beast, "arm")[..] else {
        panic!("too few joints");
    };
    let [cone_is, hinge_is] = [cone, hinge].map(|turning| match turning {
        Turning::Cone { lean, twist, .. } => {
            lean == 0.0 && twist == Turning::even(Turning::FARTHEST)
        }
        Turning::Hinge { give, twist, .. } => give == [0.0; 2] && twist == [0.0; 2],
        _ => false,
    });
    assert!(cone_is && hinge_is, "{cone:?} {hinge:?}");
    assert!(beast.set_turning("arm.2", Turning::Locked));
    beast.release();
    beast.save().unwrap();
    let text = fs::read_to_string(&path).unwrap();
    let long = "turns = [cone(60deg), hinge(0, 0, 90deg), lock, free]";
    assert!(text.contains(long), "{text}");
}

#[test]
fn a_creature_can_lock_what_it_inherits() {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("turning");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("beast.flesh"), BEAST).unwrap();
    let (mut child, path) = open("cub.flesh", "creature cub : beast {\n}\n");
    assert!(child.set_turning("arm.1", Turning::Locked));
    child.release();
    child.save().unwrap();
    assert!(!fs::read_to_string(&path).unwrap().contains("points"));
    let free = Turning::Free;
    let now = turnings(&child, "arm");
    assert_same(&now, &[free, Turning::Locked, free, free]);
}

#[test]
fn a_curve_only_bends_at_its_own_points_once_they_are_limited() {
    let curved = BEAST.replace("bone arm", "spline arm");
    let (mut beast, _) = open("curve.flesh", &curved);
    assert!(beast.set_turning("arm.1", HINGE));
    let armature = beast.build().armature.unwrap();
    let is_locked = |name: &str| armature.is_locked(armature.find(name).unwrap());
    assert!(is_locked("arm.1.1") && is_locked("arm.1.5"));
    assert!(!is_locked("arm.0.3") && !is_locked("arm.2.1") && !is_locked("arm.1"));
}
