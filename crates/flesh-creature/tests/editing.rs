use flesh_creature::{Document, SaveError};
use flesh_kernel::Vec3;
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
    stalker.release().unwrap();
    let edited = STALKER.replace(
        "(0, 1.35, -0.08 * spine_hunch)",
        "(0.1, 1.35, -0.08 * spine_hunch - 0.05)",
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), edited);

    // The slider still bends the back.
    stalker.set_slider("spine_hunch", 1.0);
    assert_near(at(&stalker, "spine.1"), Vec3::new(0.1, 1.35, -0.13));

    assert!(stalker.undo().unwrap());
    assert_eq!(fs::read_to_string(&path).unwrap(), STALKER);
    assert!(!stalker.undo().unwrap());
    assert!(stalker.redo().unwrap());
    assert_eq!(fs::read_to_string(&path).unwrap(), edited);
    assert!(!stalker.redo().unwrap());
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
    kid.release().unwrap();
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
    kid.release().unwrap();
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
    c.release().unwrap();
    assert_eq!(fs::read_to_string(path).unwrap(), pinned);
    assert!(!c.undo().unwrap());
}

#[test]
fn another_programs_changes_are_not_erased() {
    let (mut c, path) = open("changed", &[("c.flesh", LIMBS)]);
    fs::write(&path, "// mine\n").unwrap();
    assert!(c.drag("spine.0", Vec3::X, true));
    assert!(matches!(c.release(), Err(SaveError::ChangedOnDisk(_))));
    assert_eq!(fs::read_to_string(&path).unwrap(), "// mine\n");
    // The edit is still there once the file is back.
    fs::write(&path, LIMBS).unwrap();
    c.save().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), c.text());
    assert_ne!(c.text(), LIMBS);
}
