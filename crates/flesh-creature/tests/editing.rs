use flesh_creature::{
    Called, Cleave, Document, Fan, FanNames, FanSide, FanSkin, Ray, SaveError, Shape, Shoot, Slide,
    lone,
};
use flesh_kernel::{
    Armature, Beat, Bulge, Field, Form, Lesson, Plate, Quat, Shift, Side, Strap, Tie, Vec3, Web,
    mirrored,
};
use std::f32::consts::TAU;
use std::fs;
use std::path::PathBuf;

const STALKER: &str = include_str!("../../flesh-syntax/tests/fixtures/gaunt_stalker.flesh");

/// Writes files to a folder of their own and opens the first.
fn open(folder: &str, files: &[(&str, &str)]) -> (Document, PathBuf) {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("editing")
        .join(folder);
    fs::create_dir_all(&folder).unwrap();
    for (name, text) in files {
        fs::write(folder.join(name), text).unwrap();
    }
    let path = folder.join(files[0].0);
    (Document::open(&path).unwrap(), path)
}

fn at(document: &Document, joint: &str) -> Vec3 {
    let body = document.build();
    assert!(body.armature.unwrap().compile().is_ok());
    body.points
        .iter()
        .find(|p| p.joint == joint)
        .unwrap()
        .position
}

#[track_caller]
fn assert_near(a: Vec3, b: Vec3) {
    assert!(a.distance(b) < 3e-4, "{a} is not {b}");
}

#[test]
fn a_drag_changes_one_line_and_can_be_undone() {
    let (mut stalker, path) = open("undo", &[("stalker.flesh", STALKER)]);
    let points: Vec<_> = stalker
        .build()
        .points
        .into_iter()
        .map(|p| p.joint)
        .collect();
    assert_eq!(points, ["spine.0", "spine.1", "spine.2"]);

    let start = at(&stalker, "spine.1");
    // Many small moves leave no trace of the path between them.
    for i in 1..=50 {
        assert!(stalker.drag(
            "spine.1",
            start + Vec3::new(0.1, 0.0, -0.05) * (i as f32 / 50.0),
            false
        ));
    }
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        STALKER,
        "saved before release"
    );
    stalker.release();
    stalker.save().unwrap();
    let edited = STALKER.replace(
        "(0, 1.35, -0.08 * spine_hunch)",
        "(0.1, 1.35, -0.08 * spine_hunch - 0.05)",
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), edited);

    // The slider still bends the back.
    stalker.set_slider("spine_hunch", 1.0);
    assert_near(at(&stalker, "spine.1"), Vec3::new(0.1, 1.35, -0.13));
    // It is a number in the file like any other.
    let slid = edited.replace("spine_hunch   = 0.60", "spine_hunch   = 1");
    assert_eq!(stalker.text(), slid);
    stalker.set_slider("spine_hunch", 0.6);
    let edited = slid.replace("spine_hunch   = 1", "spine_hunch   = 0.6");

    assert!(stalker.undo());
    stalker.save().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), STALKER);
    assert!(!stalker.undo());
    stalker.save().unwrap();
    assert!(stalker.redo());
    stalker.save().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), edited);
    assert!(!stalker.redo());
    stalker.save().unwrap();
}

const LIMBS: &str = "creature c {
  anatomy {
    spline spine {
      points = [(0, 0, 0), (0, 1, 0), (0, 2, 0)]
      radius = 0.1
    }
    spline horn {
      parent = spine.tip
      points = [(0, 0, 0), (0, 0.5, 0)]
      radius = 0.05
    }
    spline claw {
      parent = horn.tip
      points = [(0, 0, 0), (0, 0.1, 0)]
      radius = 0.02
    }
  }
}
";

#[test]
fn a_limb_follows_or_stays() {
    let (mut c, _) = open("limbs", &[("c.flesh", LIMBS)]);
    let side = Vec3::X * 0.3;
    let before = c.build().points;
    let check = |c: &Document, moved: &[&str]| {
        for point in &before {
            let by = if moved.contains(&&*point.joint) {
                side
            } else {
                Vec3::ZERO
            };
            assert_near(at(c, &point.joint), point.position + by);
        }
    };
    assert!(c.drag("spine.1", Vec3::Y + side, true));
    check(
        &c,
        &["spine.1", "spine.2", "horn.0", "horn.1", "claw.0", "claw.1"],
    );
    assert!(c.drag("spine.1", Vec3::Y + side, false));
    check(&c, &["spine.1"]);
    // The horn stays rooted in the tip, and the rest of it holds still.
    assert!(c.drag("spine.2", Vec3::Y * 2.0 + side, false));
    check(&c, &["spine.2", "horn.0"]);
    assert!(c.drag("spine.0", side, true));
    check(
        &c,
        &[
            "spine.0", "spine.1", "spine.2", "horn.0", "horn.1", "claw.0", "claw.1",
        ],
    );
    c.cancel();
    assert_eq!(c.text(), LIMBS);
}

#[test]
fn moving_an_inherited_part_leaves_the_base_alone() {
    let kid = "creature kid : c + big {\n}\n";
    let big = "trait big { anatomy { spline spine { points *= 2 } } }";
    let (mut kid, path) = open(
        "inherit",
        &[("kid.flesh", kid), ("c.flesh", LIMBS), ("big.flesh", big)],
    );
    let to = Vec3::new(0.5, 2.0, 0.0);
    assert!(kid.drag("spine.1", to, false));
    kid.release();
    kid.save().unwrap();
    assert_near(at(&kid, "spine.1"), to);
    let expected = "creature kid : c + big {
  anatomy {
    spline spine {
      points += [(0, 0, 0), (0.25, 0, 0), (0, 0, 0)]
    }
  }
}
";
    // The trait doubles everything, so half the distance is enough.
    assert_eq!(kid.text(), expected);
    assert!(kid.drag("spine.1", to + Vec3::Z, false));
    kid.release();
    kid.save().unwrap();
    assert_eq!(
        kid.text(),
        expected.replace("(0.25, 0, 0)", "(0.25, 0, 0.5)")
    );
    assert_eq!(
        fs::read_to_string(path.with_file_name("c.flesh")).unwrap(),
        LIMBS
    );
    assert!(Document::open(&path).unwrap().build().notices.is_empty());
}

#[test]
fn points_that_cannot_move_stay_put() {
    let pinned = LIMBS.replace(
        "  anatomy {",
        "  react { spine.points[1] = (0, 1, 0) }\n  anatomy {",
    );
    let (mut c, path) = open("pinned", &[("c.flesh", &pinned)]);
    assert!(!c.drag("spine.1", Vec3::X, false));
    assert!(!c.drag("spine.0.3", Vec3::X, false));
    assert!(!c.drag("wing.1", Vec3::X, false));
    assert!(!c.drag("spine.2", Vec3::NAN, true));
    c.release();
    c.save().unwrap();
    assert_eq!(fs::read_to_string(path).unwrap(), pinned);
    assert!(!c.undo());
    c.save().unwrap();
}

#[test]
fn another_programs_changes_are_not_erased() {
    let (mut c, path) = open("changed", &[("c.flesh", LIMBS)]);
    fs::write(&path, "// mine\n").unwrap();
    assert!(c.drag("spine.0", Vec3::X, true));
    c.release();
    assert!(matches!(c.save(), Err(SaveError::ChangedOnDisk(_))));
    assert_eq!(fs::read_to_string(&path).unwrap(), "// mine\n");
    // The edit is still there once the file is back.
    fs::write(&path, LIMBS).unwrap();
    c.save().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), c.text());
    assert_ne!(c.text(), LIMBS);
}

fn names(document: &Document) -> Vec<String> {
    let points = document.build().points.into_iter();
    points.map(|p| p.joint).collect()
}

fn shoot<'a>(
    c: &Document,
    from: &'a str,
    toward: Option<(&'a str, f32)>,
    extend: bool,
    tip: Vec3,
) -> Shoot<'a> {
    let armature = c.build().armature.unwrap();
    let place = |joint| {
        armature
            .joint_at_rest(armature.find(joint).unwrap())
            .position
    };
    let base = place(from);
    Shoot {
        from,
        toward,
        extend,
        base: toward.map_or(base, |(next, t)| base.lerp(place(next), t)),
        through: &[],
        tip,
        radii: [0.06, 0.05],
        softness: 0.03,
        called: Called::Alone,
    }
}

#[test]
fn a_limb_grows_joint_by_joint_from_the_middle_of_a_bone() {
    let (mut c, path) = open("grow", &[("stalker.flesh", STALKER)]);
    let elbow = Vec3::new(0.3, 1.2, 0.0);
    let shoulder = Some(("spine.0.4", 0.5));
    // Only the last of many pulls counts.
    for x in 1..=5 {
        let to = Vec3::new(x as f32 * 0.06, 1.2, 0.0);
        let grown = c.grow(&shoot(&c, "spine.0.3", shoulder, false, to));
        assert_eq!(grown.as_deref(), Some("limb.1"));
    }
    c.release();
    c.save().unwrap();
    let wrist = Vec3::new(0.5, 1.0, 0.1);
    let grown = c.grow(&shoot(&c, "limb.1", None, true, wrist));
    assert_eq!(grown.as_deref(), Some("limb.2"));
    c.release();
    c.save().unwrap();
    assert_near(at(&c, "limb.1"), elbow);
    assert_near(at(&c, "limb.2"), wrist);
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("parent   = spine.points[0.5833]"), "{text}");
    assert!(text.contains("radius   = [0.06, 0.05, 0.05]"), "{text}");
    assert!(text.contains("material = pale_skin"), "{text}");

    // The arm keeps its place when the back moves.
    let root = at(&c, "limb.0");
    let chest = at(&c, "spine.1");
    assert!(c.drag("spine.1", chest + Vec3::X * 0.1, false));
    c.release();
    c.save().unwrap();
    let by = at(&c, "limb.0") - root;
    assert!(by.x > 0.03 && by.x < 0.09, "{by}");
    assert_near(at(&c, "limb.2"), wrist + by);
    for _ in 0..3 {
        assert!(c.undo());
        c.save().unwrap();
    }
    assert_eq!(fs::read_to_string(&path).unwrap(), STALKER);
}

#[test]
fn a_limb_that_cannot_be_extended_is_continued_by_another() {
    // The skull sits on the tip of the spine and should not slide off.
    let (mut c, _) = open("continue", &[("stalker.flesh", STALKER)]);
    let grown = c.grow(&shoot(&c, "spine.2", None, true, Vec3::new(0.0, 2.0, 0.1)));
    assert_eq!(grown.as_deref(), Some("limb.1"));
    c.cancel();
    // A base's file is not ours to change.
    let files = [("kid.flesh", "creature kid : c {\n}\n"), ("c.flesh", LIMBS)];
    let (mut kid, _) = open("continue_base", &files);
    let grown = kid.grow(&shoot(&kid, "claw.1", None, true, Vec3::new(0.0, 3.0, 0.0)));
    assert_eq!(grown.as_deref(), Some("limb.1"));
    // Plain numbers become lists when the new point differs.
    let (mut c, _) = open("continue_plain", &[("c.flesh", LIMBS)]);
    let grown = c.grow(&shoot(&c, "claw.1", None, true, Vec3::new(0.0, 3.0, 0.0)));
    assert_eq!(grown.as_deref(), Some("claw.2"));
    assert!(
        c.text()
            .contains("points = [(0, 0, 0), (0, 0.1, 0), (0, 0.5, 0)]")
    );
    assert!(c.text().contains("radius = [0.02, 0.02, 0.05]"));
}

#[test]
fn deleting_a_joint_takes_what_hangs_from_it() {
    let (mut c, path) = open("delete", &[("c.flesh", LIMBS)]);
    assert!(!c.delete("spine.0"));
    // The horn is on the tip, and the claw is on the horn.
    assert!(c.delete("spine.2"));
    c.release();
    c.save().unwrap();
    assert_eq!(names(&c), ["spine.0", "spine.1"]);
    assert!(c.build().notices.is_empty());
    assert!(!fs::read_to_string(&path).unwrap().contains("horn"));
    assert!(c.undo());
    c.save().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), LIMBS);
    // One point is no limb.
    assert!(c.delete("claw.1"));
    assert_eq!(names(&c).len(), 5);
    assert!(!c.text().contains("claw"));

    let kid = [("kid.flesh", "creature kid : c {\n}\n"), ("c.flesh", LIMBS)];
    let (mut kid, _) = open("delete_base", &kid);
    assert!(!kid.delete("claw.1"));
    assert_eq!(kid.text(), "creature kid : c {\n}\n");
}

#[test]
fn a_joint_gets_thicker_whatever_its_radius_comes_from() {
    let radius = |c: &Document, joint: &str| {
        let points = c.build().points;
        points.iter().find(|p| p.joint == joint).unwrap().radius
    };
    let (mut stalker, _) = open("thick", &[("stalker.flesh", STALKER)]);
    let (mut c, _) = open("thick_plain", &[("c.flesh", LIMBS)]);
    let big = "trait big { anatomy { spline spine { radius *= 2 } } }";
    let kid = "creature kid : c + big {\n}\n";
    let files = [("kid.flesh", kid), ("c.flesh", LIMBS), ("big.flesh", big)];
    let (mut kid, _) = open("thick_base", &files);
    for document in [&mut stalker, &mut c, &mut kid] {
        let others = ["spine.0", "spine.2"].map(|joint| radius(document, joint));
        let to = at(document, "spine.1") + Vec3::X * 0.1;
        assert!(document.drag("spine.1", to, true));
        for r in [0.12, 0.31, 0.2] {
            assert!(document.set_radius("spine.1", r));
            assert!((radius(document, "spine.1") - r).abs() < 2e-4);
        }
        document.release();
        document.save().unwrap();
        assert_near(at(document, "spine.1"), to);
        assert_eq!(others, ["spine.0", "spine.2"].map(|j| radius(document, j)));
        assert!(document.undo());
        document.save().unwrap();
    }
    assert_eq!(c.text(), LIMBS);
}

#[test]
fn a_new_creature_is_a_ball_until_it_is_changed() {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("editing");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join("3 eyed-beast.flesh");
    let _ = fs::remove_file(&path);
    let mut beast = Document::create(&path).unwrap();
    assert_eq!(beast.name(), "_3_eyed_beast");
    assert_eq!(names(&beast), ["body.0"]);
    assert!(!path.exists());
    let tip = Vec3::new(0.0, 0.6, 0.0);
    let grown = beast.grow(&shoot(&beast, "body.0", None, false, tip));
    assert_eq!(grown.as_deref(), Some("limb.1"));
    beast.release();
    beast.save().unwrap();
    assert_near(at(&Document::open(&path).unwrap(), "limb.1"), tip);
}

const PLATED: &str = "creature base {
  params { fury = 0 [0 .. 1] }
  anatomy {
    spline spine {
      points = [(0, 0, 0), (0, 0.4, 0), (0, 0.8, 0)]
      radius = 0.1
    }
    plate shield {
      parent    = spine.points[0.75]
      outline   = [(-0.04, -0.05, 0.09), (0.04, -0.05, 0.09), (0.04, 0.05, 0.09), (-0.04, 0.05, 0.09)]
      thickness = 0.008
      depth     = -1
    }
  }
  react { shield.depth += 2 * fury }
}
creature child : base { }
";

fn plate(document: &Document, name: &str) -> Option<Plate> {
    let armature = document.build().armature.unwrap();
    let plates = armature.plates();
    plates.iter().find(|plate| &*plate.name == name).cloned()
}

#[test]
fn plates_load_react_and_change_one_line() {
    let (mut base, path) = open("plates", &[("base.flesh", PLATED)]);
    let shield = plate(&base, "shield").unwrap();
    assert_eq!(&*shield.home, "spine.0.5");
    assert!((shield.along - 0.5).abs() < 1e-4);
    assert_eq!((shield.depth, shield.raw), (-1.0, 1.0));
    base.set_slider("fury", 1.0);
    assert_eq!(plate(&base, "shield").unwrap().depth, 1.0);
    base.set_slider("fury", 0.0);

    let deeper = Plate {
        depth: -2.004,
        ..shield
    };
    assert!(base.set_plate(&deeper));
    base.release();
    base.save().unwrap();
    let edited = PLATED.replace("= -1\n", "= -2\n");
    assert_eq!(fs::read_to_string(&path).unwrap(), edited);
    base.undo();
    base.save().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), PLATED);

    // A new one lands where it was put, on any bone of the curve.
    let new = Plate {
        name: "new".into(),
        home: "spine.1.2".into(),
        along: 0.25,
        ..deeper
    };
    let name = base.add_plate(&new, Called::Alone).unwrap();
    assert_eq!(name, "plate1");
    let added = plate(&base, &name).unwrap();
    assert_eq!(added.home, new.home);
    assert!((added.along - new.along).abs() < 1e-3);
    base.release();
    base.save().unwrap();
    assert!(base.delete_plate(&name));
    base.release();
    base.save().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), PLATED);
}

#[test]
fn a_plate_that_rides_a_joint_is_saved() {
    let (mut base, path) = open("riding", &[("base.flesh", PLATED)]);
    let mut shield = plate(&base, "shield").unwrap();
    assert_eq!((shield.ride, shield.sink), (None, 0.0));
    (shield.ride, shield.sink) = (Some(0.5), -0.25);
    assert!(base.set_plate(&shield));
    base.release();
    base.save().unwrap();
    let again = plate(&Document::open(&path).unwrap(), "shield").unwrap();
    assert_eq!((again.ride, again.sink), (Some(0.5), -0.25));
    // Off again, also where the file has a number for it.
    (shield.ride, shield.sink) = (None, 0.0);
    assert!(base.set_plate(&shield));
    base.release();
    base.save().unwrap();
    let again = plate(&Document::open(&path).unwrap(), "shield").unwrap();
    assert_eq!((again.ride, again.sink), (None, 0.0));
}

#[test]
fn a_plate_keeps_its_color_and_shine() {
    let (mut base, path) = open("colored", &[("base.flesh", PLATED)]);
    let mut shield = plate(&base, "shield").unwrap();
    let bone = shield.color;
    let red = Vec3::new(0.4, 0.2, 0.2);
    (shield.color, shield.shine) = (red, 0.5);
    assert!(base.set_plate(&shield));
    base.release();
    base.save().unwrap();
    let again = Document::open(&path).unwrap();
    let shown = plate(&again, "shield").unwrap();
    assert!(shown.color.distance(red) < 0.004 && shown.shine == 0.5);
    let field = again.build().armature.unwrap().compile().unwrap();
    assert!(
        field
            .plates()
            .iter()
            .any(|plate| plate.color == shown.color)
    );
    // Bone again, also where the file has a color for it.
    (shield.color, shield.shine) = (bone, 0.0);
    assert!(base.set_plate(&shield));
    base.release();
    base.save().unwrap();
    let again = plate(&Document::open(&path).unwrap(), "shield").unwrap();
    assert!(again.color.distance(bone) < 0.004 && again.shine == 0.0);
}

#[test]
fn an_inherited_plate_can_be_pushed_but_not_taken_out() {
    let child = "creature child : base { }\n";
    let base = PLATED.replace("creature child : base { }\n", "");
    let files = [("child.flesh", child), ("base.flesh", &*base)];
    let (mut child, path) = open("plate_child", &files);
    let mut shield = plate(&child, "shield").unwrap();
    shield.depth = 0.5;
    assert!(child.set_plate(&shield));
    child.release();
    child.save().unwrap();
    assert_eq!(plate(&child, "shield").unwrap().depth, 0.5);
    assert!(!child.delete_plate("shield"));
    child.cancel();
    assert_eq!(
        plate(&Document::open(&path).unwrap(), "shield")
            .unwrap()
            .depth,
        0.5
    );
}

#[test]
fn cutting_a_limb_takes_its_plates() {
    let (mut base, _) = open("plate_cut", &[("base.flesh", PLATED)]);
    let mut high = plate(&base, "shield").unwrap();
    high.home = "spine.1.3".into();
    let high = base.add_plate(&high, Called::Alone).unwrap();
    base.release();
    base.save().unwrap();
    assert!(base.delete("spine.2"));
    assert!(plate(&base, &high).is_none());
    assert!(plate(&base, "shield").is_some());
}

fn string(document: &Document, name: &str) -> Option<Tie> {
    let armature = document.build().armature.unwrap();
    armature
        .ties()
        .iter()
        .find(|tie| &*tie.name == name)
        .cloned()
}

#[test]
fn strings_are_saved_and_go_with_what_they_hang_on() {
    let (mut base, path) = open("strings", &[("base.flesh", PLATED)]);
    let shield = plate(&base, "shield").unwrap();
    let second = base.add_plate(&shield, Called::Alone).unwrap();
    base.release();
    base.save().unwrap();
    let plain = fs::read_to_string(&path).unwrap();
    let mut tie = Tie {
        name: "".into(),
        from: "spine.2".into(),
        to: vec!["shield".into()],
        ripple: 0.0,
        pull: 0.7,
        lesson: None,
    };
    let first = base.add_tie(&tie, None, Called::Alone).unwrap();
    base.release();
    base.save().unwrap();
    assert_eq!(first, "string1");
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("from = spine.points[2]"), "{text}");
    // The same two again, or in a circle, would make no sense.
    assert!(base.add_tie(&tie, None, Called::Alone).is_none());
    base.cancel();
    assert_eq!(fs::read_to_string(&path).unwrap(), text);

    tie.name = first.as_str().into();
    tie.pull = -0.4;
    tie.lesson = Some(Lesson {
        when: Vec3::new(0.0, 0.5, 1.0),
        shift: Shift {
            slide: Vec3::new(0.01, -0.02, 0.0),
            turn: Vec3::Z * 0.3,
            rise: 0.5,
            swell: 1.0,
        },
    });
    assert!(base.set_tie(&tie));
    base.release();
    base.save().unwrap();
    let again = string(&Document::open(&path).unwrap(), &first).unwrap();
    let (a, b) = (again.lesson.unwrap(), tie.lesson.unwrap());
    assert_eq!((again.pull, &again.from), (tie.pull, &tie.from));
    assert_near(a.shift.slide, b.shift.slide);
    assert!(a.when.distance(b.when) < 1e-3 && a.shift.turn.distance(b.shift.turn) < 1e-3);
    base.undo();
    base.save().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), text);

    // From a plate to a plate. Taking the one in the middle out takes both.
    tie.from = "shield".into();
    tie.to = vec![second.as_str().into()];
    let pair = base.add_tie(&tie, None, Called::Alone).unwrap();
    base.release();
    base.save().unwrap();
    assert!(base.delete_plate("shield"));
    base.release();
    base.save().unwrap();
    assert!(string(&base, &first).is_none() && string(&base, &pair).is_none());
    base.undo();
    base.save().unwrap();
    // Cutting off the end of the limb that it listens to takes it too.
    assert!(base.delete("spine.2"));
    assert!(string(&base, &first).is_none());
    assert!(string(&base, &pair).is_some());
    base.cancel();
    assert!(base.delete_tie(&first));
    base.release();
    base.save().unwrap();
    assert!(base.delete_tie(&pair));
    base.release();
    base.save().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), plain);
}

#[test]
fn a_string_with_a_loose_end_is_left_out() {
    let text = "creature c { anatomy {\n\
                bone arm { \n points = [(0, 0, 0), (0, 1, 0)] \n radius = 0.1 \n}\n\
                string s { \n from = tail \n to = arm \n}\n} }";
    let (document, _) = open("loose", &[("c.flesh", text)]);
    let body = document.build();
    assert!(body.armature.unwrap().ties().is_empty());
    assert_eq!(body.notices.len(), 1, "{:?}", body.notices);
}

#[test]
fn a_bunch_breathes_until_its_last_rib_is_gone() {
    let (mut base, path) = open("breath", &[("base.flesh", PLATED)]);
    let shield = plate(&base, "shield").unwrap();
    let second = base.add_plate(&shield, Called::Alone).unwrap();
    base.release();
    base.save().unwrap();
    let mut beat = Beat {
        name: "beat1".into(),
        every: 2.5,
        nerves: 0.0,
    };
    let mut tie = Tie {
        name: "".into(),
        from: beat.name.clone(),
        to: vec!["shield".into(), second.as_str().into()],
        pull: 1.0,
        lesson: None,
        ripple: 0.2,
    };
    let name = base.add_tie(&tie, Some(&beat), Called::Alone).unwrap();
    base.release();
    base.save().unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains(&format!("= [shield, {second}]")), "{text}");
    tie.name = name.as_str().into();
    tie.lesson = Some(Lesson {
        when: Vec3::X,
        shift: Shift::default(),
    });
    beat.nerves = 0.25;
    assert!(base.set_tie(&tie));
    base.release();
    base.save().unwrap();
    assert!(base.set_beat(&beat));
    base.release();
    base.save().unwrap();
    let again = Document::open(&path).unwrap();
    assert_eq!(string(&again, &name).unwrap(), tie);
    assert_eq!(again.build().armature.unwrap().beats(), [beat]);
    assert!(again.build().notices.is_empty());

    assert!(base.delete_plate("shield"));
    base.release();
    base.save().unwrap();
    assert_eq!(string(&base, &name).unwrap().to, tie.to[1..]);
    assert!(base.delete_plate(&second));
    base.release();
    base.save().unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(
        !text.contains("beat1") && !text.contains("string"),
        "{text}"
    );
}

const ARM: &str = "creature arm { anatomy {
    bone limb {
        points = [(0, 0, 0), (0.4, 0, 0), (0.7, 0, 0)]
        radius = [0.07, 0.06, 0.04]
        muscle = [1.2, 0]
    }
    bone twig {
        parent = limb.tip
        points = [(0.1, 0, 0), (0.3, 0, 0)]
        radius = 0.03
    }
} }";

fn straps(document: &Document) -> Vec<Strap> {
    document.build().armature.unwrap().straps().to_vec()
}

fn pieces(document: &Document, name: &str) -> Vec<Vec3> {
    let flesh = document.build().armature.unwrap().compile().unwrap();
    let pieces = flesh.strap(name);
    pieces
        .flat_map(|part| [part.rest.start(), part.rest.end()])
        .collect()
}

#[test]
fn a_muscle_is_strung_reshaped_and_cut_off_in_the_file() {
    let (mut arm, path) = open("straps", &[("arm.flesh", ARM)]);
    let flesh = arm.build().armature.unwrap().compile().unwrap();
    let on = |x: f32| flesh.raycast(Vec3::new(x, 1.0, 0.0), Vec3::NEG_Y).unwrap();
    // On both halves of the bone with a muscle, on the one after, and on the bone that
    // joins a limb to the body.
    for (i, [a, b]) in [[0.05, 0.5], [0.3, 0.6], [0.35, 0.75]]
        .into_iter()
        .enumerate()
    {
        let strap = Strap::between("new", &flesh, [on(a), on(b)]).unwrap();
        let name = arm.add_strap(&strap, Called::Alone).unwrap();
        assert_eq!(name, format!("muscle{}", i + 1));
        arm.release();
        arm.save().unwrap();
        let mut wanted = arm.build().armature.unwrap();
        assert!(wanted.remove_strap(&name));
        wanted.add_strap(Strap {
            name: "new".into(),
            ..strap
        });
        let wanted = wanted.compile().unwrap();
        let wanted: Vec<_> = wanted.strap("new").map(|part| part.rest.start()).collect();
        let found: Vec<_> = pieces(&arm, &name).into_iter().step_by(2).collect();
        assert_eq!(wanted.len(), found.len());
        for (a, b) in wanted.iter().zip(&found) {
            assert!(a.distance(*b) < 5e-4, "{name}: {a} {b}");
        }
    }

    let mut calf = straps(&arm)[0].clone();
    let bulge = calf.bulge_at(0.3);
    calf.set_bulge(
        bulge,
        Bulge {
            at: 0.3,
            radius: 0.05,
        },
    );
    (calf.tone, calf.soft, calf.wide) = (0.8, 0.6, [3.0, 0.5]);
    (calf.taut, calf.free) = (0.7, 0.4);
    let bend = calf.add_bend(0.25);
    calf.bends[bend].aside = 0.2;
    assert!(arm.set_strap(&calf));
    arm.release();
    arm.save().unwrap();
    let again = Document::open(&path).unwrap();
    assert_eq!(straps(&again), straps(&arm));
    assert_eq!(straps(&again)[0].bends, calf.bends);
    // Older files say it with the bulges.
    let text = std::fs::read_to_string(&path).unwrap();
    let lines = text
        .lines()
        .filter(|line| !line.trim().starts_with("bends"));
    let older = lines.collect::<Vec<_>>().join("\n");
    let older = older.replace("(0.3, 0.05)", "(0.3, 0.05, 0.2)");
    std::fs::write(&path, older).unwrap();
    let older = straps(&Document::open(&path).unwrap()).to_vec();
    assert_eq!((older[0].bends[0].at, older[0].bends[0].aside), (0.3, 0.2));
    assert_eq!(older[0].bulges, calf.bulges);
    std::fs::write(&path, text).unwrap();
    assert_eq!((straps(&again)[0].tone, straps(&again)[0].soft), (0.8, 0.6));
    assert_eq!(straps(&again)[0].wide, [3.0, 0.5]);
    // Hard again.
    assert_eq!((straps(&again)[0].taut, straps(&again)[0].free), (0.7, 0.4));
    (calf.soft, calf.taut, calf.free) = (0.0, 0.0, 0.0);
    assert!(arm.set_strap(&calf));
    arm.release();
    arm.save().unwrap();
    let last = &straps(&Document::open(&path).unwrap())[0];
    assert_eq!((last.soft, last.taut, last.free), (0.0, 0.0, 0.0));
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("0.05)"), "{text}");
    assert!(arm.build().notices.is_empty(), "{:?}", arm.build().notices);

    // A limb takes its muscles along when it is cut off.
    assert!(arm.delete("twig.1"));
    assert_eq!(straps(&arm).len(), 2);
    assert!(!arm.text().contains("muscle3"));
    arm.release();
    arm.save().unwrap();
    arm.undo();
    arm.save().unwrap();
    assert_eq!(straps(&arm).len(), 3);
    assert!(arm.delete_strap("muscle1"));
    assert_eq!(straps(&arm).len(), 2);
}

#[test]
fn a_muscle_without_a_place_is_left_out() {
    let source = ARM.replace(
        "bone twig",
        "muscle lost {
        from = limb.points[0.5]
        from_offset = (0, 0, 0.1)
        to = nowhere
        to_offset = (0, 0, 0.1)
    }
    bone twig",
    );
    let (arm, _) = open("lost_strap", &[("arm.flesh", &source)]);
    assert!(straps(&arm).is_empty());
    let notices = arm.build().notices;
    assert!(
        notices[0].to_string().contains("cannot find its end"),
        "{notices:?}"
    );
}

/// An arm with a finger, a plate, a muscle and strings, from before there was a mirror.
const LOPSIDED: &str = "creature lopsided {
  params {
    reach = 0.3 [0.1 .. 0.5]
  }
  anatomy {
    bone body {
      points = [(0, 0, 0)]
      radius = 0.15
    }
    // The good arm.
    bone arm {
      parent = body.points[0]
      points = [(0.1, 0, 0), (reach, 0.1, 0), (0.5, -0.05, 0.02)]
      radius = [0.05, 0.05, 0.04]
      muscle = [0, 1.2]
    }
    bone finger {
      parent = arm.points[2]
      points = [(0, 0, 0), (0.1, 0, -0.01)]
      radius = 0.02
    }
    plate guard {
      parent  = arm.points[1.5]
      outline = [(-0.01, 0, 0.05), (0.02, 0, 0.05), (0.02, 0.05, 0.05)]
    }
    rod rib {
      parent  = body.points[0]
      outline = [(0.05, 0, 0.14), (0.1, 0, 0.1)]
    }
    string tug {
      from = arm.points[1]
      to   = guard
      pull = 0.5
    }
    string breath {
      from = lungs
      to   = [guard, rib]
      pull = 1
    }
    beat lungs {
      every = 3
    }
  }
  react {
    arm.radius[2] += reach * 0.01
  }
}
";

#[test]
fn an_arm_is_copied_to_the_other_side() {
    let (mut document, path) = open("across", &[("lopsided.flesh", LOPSIDED)]);
    let before = document.build();
    assert!(before.notices.is_empty(), "{:?}", before.notices);
    let body = before.armature.unwrap();
    for part in ["arm.2", "arm.0", "finger.1", "guard"] {
        assert_eq!(lone(&body, part).as_deref(), Some("arm"), "{part}");
    }
    assert_eq!(lone(&body, "rib").as_deref(), Some("rib"));
    assert_eq!(lone(&body, "body.0"), None);

    let mut without = LOPSIDED.to_owned();
    without = without.replace("    arm.radius[2] += reach * 0.01\n", "");
    let (mut plain, _) = open("across-plain", &[("lopsided.flesh", &without)]);
    // A line that reacts for one arm only would leave the other one thinner.
    assert!(document.copy_across("arm", Side::Left).is_none());
    document.release();
    document.save().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), LOPSIDED);

    let named = plain.copy_across("arm", Side::Left).unwrap();
    assert_eq!(named["arm"], "arm_left");
    assert_eq!(named.len(), 3);
    plain.release();
    plain.save().unwrap();
    let text = plain.text();
    assert!(text.contains("(-reach, 0.1, 0)"), "{text}");
    let after = plain.build();
    assert!(after.notices.is_empty(), "{:?}", after.notices);
    let body = after.armature.unwrap();
    let ties: Vec<_> = body.ties().iter().collect();
    let to = |name: &str| {
        let tie = ties.iter().find(|tie| &*tie.name == name).unwrap();
        tie.to.iter().map(|to| to.to_string()).collect::<Vec<_>>()
    };
    assert_eq!(to("tug_left"), ["guard_left"]);
    assert_eq!(to("tug_right"), ["guard_right"]);
    assert_eq!(to("breath"), ["guard_left", "rib", "guard_right"]);
    assert_eq!(lone(&body, "finger_right.1"), None);
    let left = at(&plain, "finger_left.1");
    assert_near(at(&plain, "finger_right.1"), mirrored(left));
    assert!(plain.muscle("arm_right.2") == Some(1.2));

    assert!(plain.undo());
    plain.save().unwrap();
    assert_eq!(plain.text(), without);
}

#[test]
fn a_muscle_is_copied_with_its_arm() {
    let source = "creature one { anatomy {
        bone body {
            points = [(0, 0, 0)]
            radius = 0.15
        }
        bone arm {
            parent = body
            points = [(0.1, 0, 0), (0.4, 0, 0), (0.7, 0.05, 0)]
            radius = 0.05
        }
    } }";
    let (mut one, _) = open("across-muscle", &[("one.flesh", source)]);
    let flesh = one.build().armature.unwrap().compile().unwrap();
    let on = |x: f32| flesh.raycast(Vec3::new(x, 0.02, 1.0), Vec3::NEG_Z).unwrap();
    // Within the arm, and from the arm to the body.
    for ends in [[0.2, 0.6], [0.0, 0.3]] {
        let strap = Strap::between("new", &flesh, ends.map(on)).unwrap();
        one.add_strap(&strap, Called::Alone).unwrap();
        one.release();
        one.save().unwrap();
    }
    let named = one.copy_across("arm", Side::Left).unwrap();
    assert_eq!(named.len(), 3, "{named:?}");
    assert_eq!(straps(&one).len(), 4);
    for name in ["muscle1", "muscle2"] {
        let [left, right] = ["_left", "_right"].map(|end| pieces(&one, &format!("{name}{end}")));
        assert_eq!(left.len(), right.len());
        for (a, b) in left.iter().zip(&right) {
            assert_near(mirrored(*a), *b);
        }
    }
}

const TENTACLE: &str = "creature tentacle {
    anatomy {
        bone body {
            points = [(0, 0, 0), (0, 0.4, 0)]
            radius = 0.1
        }
        bone arm {
            parent = body.points[0.5]
            points = [(0.1, 0, 0), (0.3, 0.1, 0), (0.5, 0.05, 0), (0.7, 0, 0.1)]
            radius = [0.05, 0.04, 0.03, 0.02]
            muscle = [0, 1.2]
            tone = 0.6
        }
        bone thorn {
            parent = arm.points[1.5]
            points = [(0, 0.03, 0), (0, 0.1, 0)]
            radius = 0.01
        }
        bone claw {
            parent = arm.points[3]
            points = [(0, 0, 0), (0.1, 0, 0)]
            radius = 0.01
        }
        plate shell {
            parent = arm.points[2.4]
            outline = [(-0.01, -0.02, 0.03), (0.01, -0.02, 0.03), (0, 0.02, 0.03)]
        }
        string pull {
            from = arm.points[3]
            to = shell
        }
    }
}";

/// Where the seats of all plates are at rest, with their corners.
fn corners(document: &Document) -> Vec<Vec3> {
    let armature = document.build().armature.unwrap();
    let flesh = armature.compile().unwrap();
    let plates = armature.plates().iter().flat_map(|plate| {
        let seat = armature.seat_at_rest(&flesh, &plate.home, plate.along);
        let seat = seat.unwrap();
        let corners = plate.outline.iter().map(move |p| seat.outside(*p));
        corners.collect::<Vec<_>>()
    });
    plates.collect()
}

#[test]
fn a_limb_closes_up_around_a_joint_and_keeps_what_is_on_it() {
    let (mut beast, _) = open("dissolve", &[("beast.flesh", TENTACLE)]);
    let (tip, thorn, claw) = (
        at(&beast, "arm.3"),
        at(&beast, "thorn.1"),
        at(&beast, "claw.1"),
    );
    let plates = corners(&beast);
    for joint in ["arm.0", "arm.3", "body.0", "arm.9"] {
        assert_eq!(beast.dissolve(joint), None, "{joint}");
        assert_eq!(beast.text(), TENTACLE);
    }
    let change = beast.dissolve("arm.2").unwrap();
    beast.release();
    assert_eq!(change.name("arm.3").as_deref(), Some("arm.2"));
    assert_eq!(change.name("arm.1").as_deref(), Some("arm.1"));
    assert_eq!(change.name("body.1").as_deref(), Some("body.1"));
    assert_eq!([change.name("arm.2"), change.name("arm.1.3")], [None, None]);
    assert_near(at(&beast, "arm.2"), tip);
    assert_near(at(&beast, "thorn.1"), thorn);
    assert_near(at(&beast, "claw.1"), claw);
    for (a, b) in corners(&beast).into_iter().zip(plates) {
        assert_near(a, b);
    }
    assert_eq!(&*string(&beast, "pull").unwrap().from, "arm.2");
    assert!(beast.text().contains("muscle = [0, 1.2]"));
    beast.undo();
    assert_eq!(beast.text(), TENTACLE);
}

#[test]
fn a_new_joint_changes_nothing_until_it_is_pulled() {
    let (mut beast, _) = open("split", &[("beast.flesh", TENTACLE)]);
    let plates = corners(&beast);
    let (thorn, claw) = (at(&beast, "thorn.1"), at(&beast, "claw.1"));
    let middle = at(&beast, "arm.2").lerp(at(&beast, "arm.3"), 0.25);
    let change = beast.split("arm.3", 0.25).unwrap();
    assert_eq!(change.joint(), "arm.3");
    assert_eq!(change.name("arm.3").as_deref(), Some("arm.4"));
    assert_near(at(&beast, "arm.3"), middle);
    assert_near(at(&beast, "thorn.1"), thorn);
    assert_near(at(&beast, "claw.1"), claw);
    for (a, b) in corners(&beast).into_iter().zip(plates) {
        assert_near(a, b);
    }
    let radii: Vec<_> = beast.build().points.iter().map(|p| p.radius).collect();
    assert!((radii[5] - 0.0275).abs() < 1e-4, "{radii:?}");
}

const BODY: &str = "creature fish {
  anatomy {
    bone body {
      points = [(0, 0, 0), (0, 0.5, 0), (0, 1, 0)]
      radius = 0.1
    }
  }
}
";

fn fan(side: f32) -> Fan {
    let ray = |i: usize| {
        let turn = 0.6 - 0.4 * i as f32;
        let out = |far: f32| Vec3::new(side * far * turn.cos(), 0.7 + far * turn.sin(), 0.0);
        Ray {
            from: "body.1".into(),
            toward: Some(("body.2".into(), 0.4)),
            points: vec![(out(0.08), 0.02), (out(0.3), 0.015), (out(0.5), 0.01)],
        }
    };
    Fan {
        rays: (0..4).map(ray).collect(),
        softness: 0.01,
        skin: Some(FanSkin {
            reach: 0.9,
            thickness: 0.003,
            hollow: 0.25,
        }),
        heads: None,
    }
}

fn webs(document: &Document) -> Vec<Web> {
    document.build().armature.unwrap().webs().to_vec()
}

#[test]
fn a_fan_and_its_skin_live_in_the_file() {
    let (mut fish, path) = open("fan", &[("fish.flesh", BODY)]);
    let none = FanNames::default();
    let names = fish.add_fan(&fan(1.0), FanSide::On(Side::Left), &none);
    let names = names.unwrap();
    assert_eq!(names.rays[0], "ray1_left");
    assert_eq!(names.webs, ["skin1_left", "skin2_left", "skin3_left"]);
    let twins = fish.also(|fish| {
        let side = FanSide::TwinOf(&names);
        fish.add_fan(&fan(-1.0), side, &none).unwrap()
    });
    assert_eq!(twins.webs[2], "skin3_right");
    fish.release();
    fish.save().unwrap();
    let again = Document::open(&path).unwrap();
    assert!(again.build().notices.is_empty());
    assert_eq!(webs(&again), webs(&fish));
    let body = again.build().armature.unwrap();
    let web = webs(&again).remove(0);
    let twin = web.twin(&body).unwrap();
    assert_eq!(twin.sides, webs(&again)[3].sides);
    assert_eq!(*web.sides[0][1].home, *"ray1_left.2");
    assert!((web.sides[0][1].along - 0.8).abs() < 1e-3);

    // The skin can be changed on its own.
    let mut lower = web.clone();
    lower.hollow = 0.7;
    lower.sides[1][1].along = 0.3;
    assert!(fish.set_web(&lower));
    fish.release();
    assert_eq!(webs(&fish)[0].hollow, 0.7);
    assert!((webs(&fish)[0].sides[1][1].along - 0.3).abs() < 1e-3);
    fish.undo();
    assert_eq!(webs(&fish)[0], web);

    // Without the tip of a ray, it ends at what is left, and goes with the whole ray.
    assert!(fish.delete("ray2_left.2"));
    fish.release();
    assert_eq!(webs(&fish).len(), 6);
    assert_eq!(*webs(&fish)[0].sides[1][1].home, *"ray2_left.1");
    assert!(fish.delete("ray2_left.1"));
    fish.release();
    assert_eq!(webs(&fish).len(), 4);
    assert!(!fish.text().contains("skin1_left"));
    assert!(fish.delete_web("skin3_left"));
    fish.release();
    assert_eq!(webs(&fish).len(), 3);
    for _ in 0..4 {
        fish.undo();
    }
    assert_eq!(fish.text(), BODY);
}

#[test]
fn a_fan_is_copied_to_the_other_side_with_its_skin() {
    let (mut fish, _) = open("fan_across", &[("fish.flesh", BODY)]);
    fish.add_fan(&fan(1.0), FanSide::Alone, &FanNames::default())
        .unwrap();
    fish.release();
    // One ray at a time, and skin only once both of its rays are there.
    for i in 1..=4 {
        let ray = format!("ray{i}");
        assert!(fish.copy_across(&ray, Side::Left).is_some(), "{ray}");
        fish.release();
    }
    let body = fish.build().armature.unwrap();
    assert_eq!(body.webs().len(), 6);
    assert!(body.webs().iter().all(|web| web.twin(&body).is_some()));
}

#[test]
fn a_joint_partway_along_a_ray_leaves_the_skin_where_it_is() {
    let (mut fish, _) = open("fan_joint", &[("fish.flesh", BODY)]);
    fish.add_fan(&fan(1.0), FanSide::Alone, &FanNames::default())
        .unwrap();
    fish.release();
    let end = |fish: &Document| {
        let body = fish.build().armature.unwrap();
        let spot = body.webs()[0].sides[0][1].clone();
        let flesh = body.compile().unwrap();
        let bone = &flesh.part(&spot.home).unwrap().rest;
        bone.start().lerp(bone.end(), spot.along)
    };
    let before = end(&fish);
    assert!(fish.split("ray1.1", 0.5).is_some());
    fish.release();
    assert_eq!(webs(&fish).len(), 3);
    assert_near(end(&fish), before);
}

#[test]
fn a_shape_goes_around_formulas_and_traits() {
    let source = "creature beast : lean {
  params { girth = 0.1 [0 .. 1] }
  anatomy {
    bone trunk {
      points = [(0, 0, 0), (0, 0.4, 0), (0, 0.8, 0)]
      radius = [girth, girth * 2, 0.1]
    }
  }
}
trait lean { anatomy { bone trunk { radius *= 0.5 } } }
";
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("shapes");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join("beast.flesh");
    fs::write(&path, source).unwrap();
    let mut beast = Document::open(&path).unwrap();
    let shapes = |document: &Document| -> Vec<(f32, f32)> {
        let points = document.build().points.into_iter();
        points.map(|point| (point.radius, point.aspect)).collect()
    };
    let before = shapes(&beast);
    assert_eq!(before[1], (0.1, 1.0));
    let shape = |radius, aspect| Shape { radius, aspect };
    let set = |beast: &mut Document, width: f32| {
        let goals = [("trunk.0", 0.06), ("trunk.1", 0.13)];
        let goals = goals.map(|(joint, radius)| (joint.to_owned(), shape(radius, width)));
        assert!(beast.set_shape(&goals));
    };
    for width in [1.2, 3.0, 1.75] {
        set(&mut beast, width);
    }
    beast.release();
    let after = shapes(&beast);
    for (now, goal) in after.iter().zip([(0.06, 1.75), (0.13, 1.75), before[2]]) {
        assert!(
            (now.0 - goal.0).abs() < 2e-4 && (now.1 - goal.1).abs() < 2e-4,
            "{now:?}"
        );
    }
    // The slider still works.
    assert!(beast.text().contains("girth * 2"), "{}", beast.text());
    beast.undo();
    assert_eq!(beast.text(), source);
    assert!(!beast.set_shape(&[("nothing.0".to_owned(), shape(0.1, 1.0))]));
}

#[test]
fn a_whole_limb_slides_with_all_that_is_on_it() {
    let (mut base, _) = open(
        "slide",
        &[(
            "beast.flesh",
            "creature beast { anatomy {
                bone body {
                    points = [(0, 0, 0), (0, 0.4, 0), (0, 0.8, 0)]
                    radius = 0.1
                }
                bone finger {
                    parent = arm.points[1.5]
                    points = [(0, 0.05, 0), (0, 0.15, 0)]
                    radius = 0.02
                }
                bone arm {
                    parent = body.points[0.5]
                    points = [(0.1, 0, 0), (0.3, 0, 0), (0.5, 0.1, 0)]
                    radius = 0.04
                }
                plate shield {
                    parent = arm.points[0.5]
                    outline = [(-0.02, -0.02, 0.04), (0.02, -0.02, 0.04), (0, 0.03, 0.04)]
                    thickness = 0.005
                }
            } }",
        )],
    );
    let shield = |document: &Document| -> Vec<Vec3> {
        let armature = document.build().armature.unwrap();
        let flesh = armature.compile().unwrap();
        let plate = &armature.plates()[0];
        let seat = armature.seat_at_rest(&flesh, &plate.home, plate.along);
        let seat = seat.unwrap();
        plate.outline.iter().map(|p| seat.outside(*p)).collect()
    };
    let joints = ["arm.0", "arm.2", "finger.0", "finger.1"];
    let old = joints.map(|joint| at(&base, joint));
    let old_shield = shield(&base);
    let neck = at(&base, "body.2");
    let text = base.text();
    let mut slide = Slide {
        limb: "arm.0",
        home: Some("body.2"),
        along: 0.75,
        from: Vec3::new(0.1, 0.2, 0.0),
        to: Vec3::new(0.0, 0.7, 0.1),
        turn: Quat::from_rotation_y(-1.0),
        size: 1.0,
        length: 1.0,
    };
    assert!(base.slide(&slide));
    // Every move starts over.
    slide.turn = Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2);
    assert!(base.slide(&slide));
    let moved = |p: Vec3| slide.to + slide.turn * (p - slide.from);
    for (joint, old) in joints.iter().zip(old) {
        assert!(at(&base, joint).distance(moved(old)) < 1e-3, "{joint}");
    }
    for (new, old) in shield(&base).into_iter().zip(old_shield) {
        assert!(new.distance(moved(old)) < 2e-3);
    }
    assert_eq!(at(&base, "body.2"), neck);
    assert!(base.text().contains("parent = body.points[1.75]"));

    // A limb cannot sit on itself, and the body has nowhere to go.
    slide.home = Some("finger.1");
    assert!(!base.slide(&slide));
    assert_eq!(base.text(), text);
    slide.limb = "body.0";
    assert!(!base.slide(&slide));
}

#[test]
fn a_fused_limb_is_fused_on_the_other_side_too() {
    let text = LOPSIDED.replace("    arm.radius[2] += reach * 0.01\n", "");
    let (mut document, _) = open("across-fused", &[("lopsided.flesh", &text)]);
    assert!(document.set_fused("arm", "body", true));
    document.release();
    assert!(
        document.text().contains("fuse fuse1"),
        "{}",
        document.text()
    );
    document.copy_across("arm", Side::Left).unwrap();
    document.release();
    let after = document.build();
    assert!(after.notices.is_empty(), "{:?}", after.notices);
    let body = after.armature.unwrap();
    assert_eq!(body.fuses().len(), 2);
    for arm in ["arm_left", "arm_right"] {
        assert!(body.is_fused(arm, "body"));
        assert!(document.set_fused("body", arm, false));
        document.release();
    }
    assert!(!document.text().contains("fuse"));
    assert!(!document.set_fused("arm_left", "nobody", true));
    document.release();
    assert!(!document.text().contains("fuse"));
}

#[test]
fn one_fuse_can_melt_many_limbs() {
    let text = "creature hand { anatomy {
        bone palm {
            points = [(0, 0, 0), (0, 0.1, 0)]
            radius = 0.03
        }
        bone a {
            parent = palm.points[1]
            points = [(0, 0, 0), (-0.05, 0.1, 0)]
            radius = 0.01
        }
        bone b {
            parent = palm.points[1]
            points = [(0, 0, 0), (0.05, 0.1, 0)]
            radius = 0.01
        }
        fuse all {
            parts = [palm, a, b]
        }
    } }";
    let (mut document, _) = open("fuse-many", &[("hand.flesh", text)]);
    let fused = |document: &Document| {
        let body = document.build();
        assert!(body.notices.is_empty(), "{:?}", body.notices);
        let body = body.armature.unwrap();
        [("palm", "a"), ("palm", "b"), ("a", "b")].map(|(x, y)| body.is_fused(x, y))
    };
    assert_eq!(fused(&document), [true; 3]);

    // Two of them part, and the third stays melted with both.
    assert!(document.set_fused("b", "a", false));
    document.release();
    assert_eq!(fused(&document), [true, true, false]);
    assert!(document.undo());

    // A limb that is cut off leaves the others melted.
    assert!(document.delete("b.1"));
    document.release();
    assert!(document.text().contains("parts = [palm, a]"));
    assert!(document.delete("a.1"));
    document.release();
    assert!(!document.text().contains("fuse"), "{}", document.text());
}

#[test]
fn a_plate_keeps_its_holes_in_the_file() {
    let text = "creature beast { anatomy {
        bone body {
            points = [(0, 0, 0), (0, 0.4, 0)]
            radius = 0.1
        }
        plate shell {
            parent = body.points[0.5]
            outline = [(-0.05, -0.05, 0.08), (0.05, -0.05, 0.08), (0.05, 0.05, 0.08), (-0.05, 0.05, 0.08)]
        }
    } }";
    let (mut beast, path) = open("holes", &[("beast.flesh", text)]);
    let plate = |document: &Document| document.build().armature.unwrap().plates()[0].clone();
    let mut shell = plate(&beast);
    let hole: Vec<_> = shell.outline.iter().map(|p| *p * 0.4).collect();
    shell.outline.extend(hole);
    shell.holes = vec![4];
    assert!(beast.set_plate(&shell));
    beast.release();
    beast.save().unwrap();
    let again = Document::open(&path).unwrap();
    assert_eq!(plate(&again).holes, [4]);
    assert_eq!(plate(&again).outline.len(), 8);

    // Two corners go around nothing.
    let bad = again.text().replace("[4]", "[6]");
    let (beast, _) = open("bad-holes", &[("beast.flesh", &bad)]);
    let body = beast.build();
    assert!(body.armature.unwrap().plates().is_empty());
    assert!(
        body.notices[0].to_string().contains("every hole"),
        "{}",
        body.notices[0]
    );
}

#[test]
fn a_flat_limb_keeps_its_flat_side_when_it_slides() {
    // The second one points straight ahead, where its front is anyone's guess.
    for points in [
        "(0.1, 0, 0), (0.3, 0, 0), (0.45, 0.15, 0.05)",
        "(0, 0, 0.1), (0, 0, 0.3), (0, 0, 0.5)",
    ] {
        let text = format!(
            "creature beast {{ anatomy {{
                bone body {{
                    points = [(0, 0, 0), (0, 0.8, 0)]
                    radius = 0.1
                }}
                bone arm_left {{
                    parent = body.points[0.5]
                    points = [{points}]
                    radius = 0.05
                    aspect = 2.5
                    pinch = 0.4
                }}
            }} }}"
        );
        let (mut beast, _) = open("flat", &[("beast.flesh", &text)]);
        let flesh = |beast: &Document| beast.build().armature.unwrap().compile().unwrap();
        let old = flesh(&beast);
        let middle = at(&beast, "arm_left.1");
        let from = middle.with_y(0.4) * Vec3::new(0.3, 1.0, 0.3);
        let slide = |turn: f32, to: Vec3| Slide {
            limb: "arm_left.0",
            home: Some("body.1"),
            along: 0.7,
            from,
            to,
            turn: Quat::from_rotation_y(turn) * Quat::from_rotation_x(0.4),
            size: 1.0,
            length: 1.0,
        };
        let slides = [(0.9, 0.1), (-1.57, 0.0), (3.0, -0.1)];
        for (turn, x) in slides {
            let slide = slide(turn, Vec3::new(x, 0.55, 0.09));
            assert!(beast.slide(&slide));
            let new = flesh(&beast);
            // Out at the arm, where the body has no say.
            for i in 0..60 {
                let (sin, cos) = (i as f32 * 0.7).sin_cos();
                let p = middle + 0.09 * Vec3::new(cos * 0.5, sin, cos);
                let there = slide.to + slide.turn * (p - slide.from);
                let part = |flesh: &flesh_kernel::Field, p| {
                    flesh.part("arm_left.1").unwrap().rest.distance(p).value
                };
                let [a, b] = [part(&old, p), part(&new, there)];
                assert!((a - b).abs() < 1e-3, "{points} {turn}: {a} became {b}");
            }
        }
        beast.release();
        // The copy for the other side is flat the other way around.
        assert!(beast.text().contains("front = ("));
        beast.copy_across("arm_left", Side::Left).unwrap();
        let body = beast.build().armature.unwrap();
        let front = |name: &str| body.bone(body.find(name).unwrap()).unwrap().front;
        assert!(front("arm_right.1").distance(mirrored(front("arm_left.1"))) < 1e-4);
    }
}

#[test]
fn a_shaped_limb_is_mirrored_with_its_skin() {
    let source = "creature one { anatomy {
        bone body {
          points = [(0, 0, 0), (0, 0.4, 0)]
          radius = 0.1
        }
        bone arm {
          parent = body.points[1]
          points = [(0.2, 0, 0), (0.4, 0.3, 0)]
          radius = 0.05
          skin = [[1, 2, 1, 1, 1, 1], [1, 1, 1.5, 1, 1, 0.6]]
        }
      } }";
    let (mut document, _) = open("across-skin", &[("one.flesh", source)]);
    let flat = document.build().armature.unwrap().compile().unwrap();
    // The second number of a row is towards the creature's left.
    let across = Vec3::new(0.3, -0.2, 0.0).normalize();
    let out = |by: f32| {
        flat.distance(Vec3::new(0.25, 0.475, 0.02) + across * by)
            .value
    };
    assert!(out(0.09) < out(-0.09) - 0.01);
    document.copy_across("arm", Side::Left).unwrap();
    document.release();
    let after = document.build();
    assert!(after.notices.is_empty(), "{:?}", after.notices);
    let flesh = after.armature.unwrap().compile().unwrap();
    for i in 0..200 {
        let i = i as f32;
        let p = Vec3::new(
            0.3 + 0.2 * i.sin(),
            0.55 + 0.2 * (i * 1.3).cos(),
            0.1 * (i * 0.7).sin(),
        );
        let [a, b] = [p, mirrored(p)].map(|p| flesh.distance(p).value);
        assert!((a - b).abs() < 1e-4, "{p} {a} {b}");
    }
}

#[test]
fn a_limb_becomes_solid_and_flesh_again() {
    let body = "creature beast {
  anatomy {
    bone trunk {
      points = [(0, 1, 0), (0, 1.5, 0)]
      radius = 0.2
    }
    bone toe_left {
      parent = trunk.points[1]
      points = [(0.1, 0, 0.1), (0.2, 0, 0.3), (0.2, -0.1, 0.5), (0.2, -0.1, 0.6)]
      radius = 0.05
    }
  }
}
";
    let (mut beast, _) = open("solid", &[("beast.flesh", body)]);
    let solids = |beast: &Document| -> Vec<f32> {
        let points = beast.build().points.into_iter();
        let toe = points.filter(|p| p.joint.starts_with("toe_left."));
        toe.map(|p| p.solid).collect()
    };
    let form = Form {
        sharp: 0.9,
        hook: Vec3::new(0.2, -0.4, 0.0),
        color: Vec3::new(1.0, 0.0, 0.2),
        ..Form::default()
    };
    // From the joint on, to the end of the limb.
    assert!(beast.set_solid("toe_left.2", 1.0, &form));
    beast.release();
    assert_eq!(solids(&beast), [0.0, 0.0, 1.0, 1.0]);
    let text = beast.text();
    assert!(
        text.contains("= [0, 0, 1, 1]") && text.contains("= #FF0033"),
        "{text}"
    );
    assert!(!text.contains("width"), "only what is not as usual");
    let flesh = beast.build().armature.unwrap().compile().unwrap();
    assert_eq!(&*flesh.plates()[0].name, "toe_left.2");

    // The whole piece changes, wherever it is taken hold of.
    assert!(beast.set_solid("toe_left.3", 0.5, &form));
    beast.release();
    assert_eq!(solids(&beast), [0.0, 0.0, 0.5, 0.5]);

    // It stays what it is as joints come and go.
    let split = beast.split("toe_left.2", 0.5);
    beast.release();
    assert!(split.is_some());
    assert_eq!(solids(&beast), [0.0, 0.0, 0.5, 0.5, 0.5]);
    assert!(beast.delete("toe_left.4"));
    beast.release();
    assert_eq!(solids(&beast), [0.0, 0.0, 0.5, 0.5]);

    // The copy on the other side hooks the other way.
    assert!(beast.copy_across("toe_left", Side::Left).is_some());
    beast.release();
    let points = beast.build().points;
    let form_of = |joint: &str| points.iter().find(|p| p.joint == joint).unwrap().form;
    let [left, right] = ["toe_left.3", "toe_right.3"].map(form_of);
    assert_eq!(mirrored(left.hook), right.hook);
    assert_eq!(left.sharp, right.sharp);

    assert!(beast.set_solid("toe_left.3", 0.0, &Form::default()));
    beast.release();
    assert_eq!(solids(&beast), [0.0; 4]);
}

#[test]
fn a_limb_stays_out_of_the_exported_skeleton() {
    let body = "creature beast {
  anatomy {
    bone trunk {
      points = [(0, 1, 0), (0, 1.5, 0)]
      radius = 0.2
      export = meat
    }
    bone blade_left {
      parent = trunk.points[1]
      points = [(0.1, 0, 0), (0.3, 0, 0)]
      radius = 0.05
    }
    bone arm_left {
      parent = blade_left.points[1]
      points = [(0.05, 0, 0), (0.1, -0.3, 0)]
      radius = 0.05
    }
  }
}
";
    let (mut beast, _) = open("secondary", &[("beast.flesh", body)]);
    let secondary = |beast: &Document| -> Vec<bool> {
        let built = beast.build();
        assert!(built.notices.is_empty(), "{:?}", built.notices);
        let armature = built.armature.unwrap();
        let joints = ["trunk.1", "blade_left.0", "blade_left.1", "arm_left.0"];
        let joints = joints.map(|joint| armature.find(joint).unwrap());
        joints.map(|joint| armature.is_secondary(joint)).to_vec()
    };
    assert!(beast.set_secondary("blade_left.1", true));
    beast.release();
    assert_eq!(secondary(&beast), [false, true, true, false]);
    assert!(beast.text().contains("secondary = true"));
    assert!(beast.set_secondary("blade_left.0", false));
    beast.release();
    assert_eq!(secondary(&beast), [false; 4]);
    // Everything hangs from the first limb.
    assert!(!beast.set_secondary("trunk.1", true));

    let armature = beast.build().armature.unwrap();
    assert_eq!(armature.export_layer("trunk.0"), Some("meat"));
    assert_eq!(armature.export_layer("arm_left.0"), None);
}

#[test]
fn a_free_shape_stays_where_it_is_when_joints_come_and_go() {
    // A leg with a calf, whose bones are not equally long.
    let rows = (0..13).map(|row| {
        let at = f64::from(row) / 12.0;
        let numbers = (0..12).map(|spoke| {
            let around = f64::from(spoke) / 12.0 * std::f64::consts::TAU;
            let calf = 0.7 * (-((at - 0.6) / 0.12).powi(2)).exp() * (1.0 - around.cos());
            format!("{:.3}", 1.0 + calf + 0.15 * (9.0 * at).sin())
        });
        format!("[{}]", numbers.collect::<Vec<_>>().join(", "))
    });
    let skin = rows.collect::<Vec<_>>().join(", ");
    let text = format!(
        "creature c {{ anatomy {{
            bone hip {{
                points = [(0, 1, 0), (0, 1.2, 0)]
                radius = 0.02
            }}
            bone leg {{
                parent = hip.points[0]
                points = [(0.05, 0, 0), (0.05, -0.3, 0), (0.05, -0.5, 0), (0.05, -0.9, 0)]
                radius = 0.05
                skin = [{skin}]
            }}
        }} }}"
    );
    let (mut document, _) = open("free-shape", &[("c.flesh", &text)]);
    let body = |document: &Document| {
        let armature = document.build().armature.unwrap();
        armature.compile().unwrap()
    };
    let first = body(&document);
    // How far the skin moved at most, between two heights.
    let off = |now: &Field, low: f32, high: f32| {
        let mut most = 0.0f32;
        for i in 0..40 {
            let y = low + (high - low) * i as f32 / 39.0;
            for j in 0..12 {
                let way = Quat::from_rotation_y(j as f32 * TAU / 12.0) * Vec3::Z;
                let middle = Vec3::new(0.05, y, 0.0);
                let skin = |field: &Field| {
                    let mut far = 0.2;
                    for _ in 0..200 {
                        far -= field.distance(middle + way * far).value;
                    }
                    far
                };
                most = most.max((skin(now) - skin(&first)).abs());
            }
        }
        most
    };
    assert_eq!(off(&first, 0.15, 0.9), 0.0);

    let split = document.split("leg.2", 0.5);
    assert!(split.is_some());
    document.release();
    let gap = off(&body(&document), 0.15, 0.9);
    assert!(gap < 2e-3, "a new joint moved the skin by {gap}");
    assert!(document.dissolve("leg.2").is_some());
    document.release();
    let gap = off(&body(&document), 0.15, 0.9);
    assert!(gap < 2e-3, "taking it out moved the skin by {gap}");
    assert!(document.dissolve("leg.1").is_some());
    document.release();
    let gap = off(&body(&document), 0.15, 0.9);
    assert!(gap < 5e-3, "taking a joint out moved the skin by {gap}");
    for _ in 0..3 {
        document.undo();
    }

    let grown = document.grow(&Shoot {
        from: "leg.3",
        toward: None,
        extend: true,
        base: Vec3::new(0.05, 0.1, 0.0),
        through: &[],
        tip: Vec3::new(0.05, -0.2, 0.0),
        radii: [0.05, 0.05],
        softness: 0.0,
        called: Called::Alone,
    });
    assert_eq!(grown.as_deref(), Some("leg.4"));
    let gap = off(&body(&document), 0.25, 0.9);
    assert!(gap < 2e-3, "a longer leg moved the skin by {gap}");
    document.release();
    document.undo();
    assert!(document.delete("leg.3"));
    let gap = off(&body(&document), 0.65, 0.9);
    assert!(gap < 2e-3, "a shorter leg moved the skin by {gap}");
}

#[test]
fn a_hand_that_bends_away_is_shared_out_between_the_halves_of_its_arm() {
    let mut text = "creature c { anatomy {
        bone spine {
        points = [(0, 0, 0), (0, 1, 0)]
        radius = [0.1, 0.1]
        softness = 0.1
        }
        bone arm {
            parent = spine.points[1]
            points = [(0.1, 0, 0), (0.6, 0, 0)]
            radius = [0.05, 0.05]
            softness = 0.002
        }\n"
    .to_owned();
    // Down and to the front, so that every one of them is on the same side of the arm.
    for (i, z) in [0.05, 0.1, 0.15, 0.2].into_iter().enumerate() {
        text += &format!(
            "bone finger{i} {{\nparent = arm.points[1]\n\
             points = [(0, -0.02, {z}), (0, -0.2, {})]\nradius = [0.01, 0.01]\n}}\n",
            1.5 * z
        );
    }
    let (mut document, _) = open("bent-hand", &[("c.flesh", &(text + "} }"))]);
    let across = document.grain("arm.0").unwrap();
    let cleave = Cleave {
        joint: "arm.0",
        across,
        spread: 0.25,
        twin: None,
    };
    document.cleave(&cleave).unwrap();
    document.release();
    let body = document.build();
    let armature = body.armature.unwrap();
    let hangs_on = |arm: &str| {
        let joints = body.points.iter().map(|h| h.joint.as_str());
        let roots = joints.filter(|name| name.starts_with("finger") && name.ends_with(".0"));
        let hosts = roots.filter_map(|root| armature.parent_of(armature.find(root)?));
        hosts.filter(|host| armature.name(*host) == arm).count()
    };
    assert!(hangs_on("arm.1") >= 2 && hangs_on("arm1.1") >= 2);
    // The halves melt into the body, however hard the limb was set against it.
    for arm in ["arm.0", "arm1.0"] {
        let joint = armature.find(arm).unwrap();
        assert!(armature.joint_at_rest(joint).softness >= 0.05, "{arm}");
    }
}

#[test]
fn bones_get_a_thickness_and_segments() {
    let body = "\
creature Beast {
  anatomy {
    spline trunk {
      points = [(0, 1, 0), (0, 1.5, 0), (0, 2, 0)]
      radius = 0.2
      muscle = [1, 0]
    }
  }
}
";
    let (mut beast, _) = open("cores", &[("beast.flesh", body)]);
    let armature = |beast: &Document| {
        let built = beast.build();
        assert!(built.notices.is_empty(), "{:?}", built.notices);
        built.armature.unwrap()
    };
    let core = |beast: &Document, joint: &str| {
        let armature = armature(beast);
        armature.core(armature.find(joint).unwrap())
    };
    assert_eq!(core(&beast, "trunk.1"), Armature::CORE);
    assert!(beast.set_core("trunk.1", 0.7));
    beast.release();
    assert!(beast.set_core_aspect("trunk.2", 2.5));
    beast.release();
    assert!(
        beast.text().contains("core = [0.4, 0.7, 0.4]"),
        "{}",
        beast.text()
    );
    assert!((core(&beast, "trunk.1") - 0.7).abs() < 1e-3);
    assert!((core(&beast, "trunk.2") - 0.4).abs() < 1e-3);

    assert!(beast.set_segments("trunk.0", &[1.0; 6]));
    beast.release();
    assert!(beast.text().contains("segments = 6"));
    assert!(beast.set_segments("trunk.0", &[1.0, 1.5, 0.5]));
    beast.release();
    assert!(beast.text().contains("segments = [1, 1.5, 0.5]"));
    assert_eq!(armature(&beast).segments("trunk"), [1.0, 1.5, 0.5]);
    beast.undo();
    assert_eq!(armature(&beast).segments("trunk").len(), 6);
}

#[test]
fn a_bulge_slides_along_its_bone_and_nothing_on_it_moves() {
    let source = "creature one {
  anatomy {
    bone arm {
      points = [(0, 0, 0), (0.3, 0, 0), (0.6, 0, 0)]
      radius = [0.05, 0.04, 0.03]
      muscle = 1.3
    }
    bone low {
      parent = arm.points[0.3]
      points = [(0, 0.04, 0), (0, 0.2, 0)]
      radius = 0.01
    }
    bone high {
      parent = arm.points[0.7]
      points = [(0, 0.04, 0), (0, 0.2, 0)]
      radius = 0.01
    }
    plate guard {
      parent  = arm.points[1.6]
      outline = [(-0.01, 0, 0.05), (0.02, 0, 0.05), (0.02, 0.05, 0.05)]
    }
  }
}
";
    let (mut one, _) = open("bulge", &[("one.flesh", source)]);
    let origin = |document: &Document| {
        let flesh = document.build().armature.unwrap().compile().unwrap();
        flesh.plate("guard").unwrap().origin
    };
    let belly = |document: &Document, name: &str| {
        let armature = document.build().armature.unwrap();
        let belly = armature.parent_of(armature.find(name).unwrap()).unwrap();
        assert!(armature.is_belly(belly));
        armature.joint_at_rest(belly).position.x
    };
    let before = one.build();
    let guard = origin(&one);
    assert!((belly(&one, "arm.1") - 0.15).abs() < 1e-5);
    for share in [0.3_f32, 0.5, 0.7, 0.2, 0.0, 1.0] {
        for (i, joint) in ["arm.1", "arm.2"].into_iter().enumerate() {
            assert!(one.set_bulge_at(joint, share));
            one.release();
            let place = 0.3 * (i as f32 + share.clamp(0.2, 0.8));
            assert!((belly(&one, joint) - place).abs() < 1e-3, "{joint} {share}");
        }
        for (now, then) in one.build().points.iter().zip(&before.points) {
            assert_near(now.position, then.position);
        }
        // It rides on the skin, which is higher on the bulge.
        let rides = origin(&one);
        assert!(rides.distance(guard) < 0.01, "{rides} {guard}");
        // What is written down for a place is the same place again.
        let armature = one.build().armature.unwrap();
        let plate = armature.plates()[0].clone();
        let text = one.text().to_owned();
        assert!(one.set_plate(&plate));
        one.release();
        assert_near(origin(&one), rides);
        assert!(one.text().contains("arm.points[1."), "{text}");
    }
    let bulges = |document: &Document| -> Vec<_> {
        let points = document.build().points;
        let arm = points.iter().filter(|p| p.joint.starts_with("arm."));
        arm.filter_map(|p| p.bulge_at).collect()
    };
    assert!(one.set_bulge_at("arm.1", 0.3));
    one.release();
    assert_eq!(bulges(&one), [0.3, 0.8]);
    assert!(!one.set_bulge_at("low.1", 0.3));
    one.release();
}
