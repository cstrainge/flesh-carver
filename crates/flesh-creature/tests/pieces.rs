//! Ready-made pieces: reading them, putting them on a body and making new ones.

use std::fs;
use std::path::PathBuf;

use flesh_creature::pieces::{self, What};
use flesh_creature::{Document, Fit, Graft, Piece};
use flesh_kernel::{Quat, Side, Vec3, mirrored};

fn open(file: &str, text: &str) -> (Document, PathBuf) {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("pieces");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join(file);
    fs::write(&path, text).unwrap();
    (Document::open(&path).unwrap(), path)
}

fn parts(text: &str) -> std::sync::Arc<Piece> {
    match pieces::read("test", text).unwrap() {
        What::Parts(piece) => piece,
        What::Fan(_) => panic!("that is a fan"),
    }
}

const BODY: &str = "creature body {
  anatomy {
    bone trunk {
      points = [(0, 0, 0), (0, 1, 0), (0, 2, 0)]
      radius = 0.2
    }
  }
}
";

/// A limb with all sorts of things on it, two of which are a pair.
const LIMB: &str = "creature limb {
  params { size = 2 }
  anatomy {
    bone body {
      points = [(0, 0, -1), (0, 0, 0)]
      radius = 0.1
    }
    bone stalk {
      parent = body.points[1]
      points = [(0, 0, 0), (0, 0, 0.5), (0, 0, 0.5 * size)]
      radius = [0.06, 0.04, 0.03]
    }
    bone horn_left {
      parent = stalk.points[2]
      points = [(0, 0, 0), (0.1, 0.1, 0.1)]
      radius = 0.02
      solid = 1
    }
    bone horn_right {
      parent = stalk.points[2]
      points = [(0, 0, 0), (-0.1, 0.1, 0.1)]
      radius = 0.02
      solid = 1
    }
    plate shield {
      parent = stalk.points[1.5]
      outline = [(-0.02, -0.05, 0.03), (0.02, -0.05, 0.03), (0, 0.05, 0.03)]
      thickness = 0.004
    }
    muscle cord {
      from = stalk.points[0.5]
      to = stalk.points[1.5]
      from_offset = (0, 0, 0.05)
      to_offset = (0, 0, 0.04)
      thickness = 0.01
      shape = [(0.5, 0.02)]
    }
    beat pulse { every = 2 }
    string tug {
      from = pulse
      to = shield
      pull = 0.5
    }
    layer fat { amount = 0.5 }
  }
}
";

fn at(document: &Document, joint: &str) -> Vec3 {
    let points = document.build().points;
    points.iter().find(|p| p.joint == joint).unwrap().position
}

#[test]
fn every_piece_that_comes_with_the_app_works() {
    let (all, notices) = pieces::all();
    assert!(notices.is_empty(), "{notices:?}");
    let names: Vec<_> = all.iter().map(|piece| &*piece.name).collect();
    for name in ["claw", "deer", "fin", "hand", "hoof", "paw", "wing"] {
        assert!(names.contains(&name), "{name}");
    }
    for piece in &all {
        let What::Parts(parts) = &piece.what else {
            continue;
        };
        let (mut document, _) = open(&format!("on-{}.flesh", piece.name), BODY);
        let to = Graft {
            from: "trunk.2",
            toward: None,
            at: Vec3::Y * 2.0,
            fit: Fit::default(),
            side: None,
        };
        assert!(document.graft(parts, &to).is_some(), "{}", piece.name);
        assert!(document.build().notices.is_empty());
    }
}

#[test]
fn a_piece_is_turned_and_scaled_with_all_that_is_on_it() {
    let piece = parts(LIMB);
    assert!(piece.arm.distance(Vec3::Z) < 1e-5);
    let (mut document, _) = open("turned.flesh", BODY);
    let to = Graft {
        from: "trunk.0",
        toward: Some(("trunk.1", 0.5)),
        at: Vec3::new(0.0, 0.5, 0.1),
        fit: Fit {
            turn: Quat::from_rotation_arc(Vec3::Z, Vec3::Y),
            size: 0.5,
        },
        side: None,
    };
    let first = document.graft(&piece, &to).unwrap();
    // It starts over at every move of the pointer.
    let grafted = document.graft(&piece, &to).unwrap();
    assert_eq!(first, grafted);
    document.release();
    let body = document.build();
    assert!(body.notices.is_empty(), "{:?}", body.notices);
    assert_eq!(grafted.limbs, ["stalk1"]);
    assert!(at(&document, "stalk1.2").distance(Vec3::new(0.0, 1.0, 0.1)) < 1e-3);
    // Its two horns are still two sides.
    let [left, right] = ["horn1_left.1", "horn1_right.1"].map(|horn| at(&document, horn));
    assert!(left.x > 0.04 && left.distance(mirrored(right)) < 1e-3);

    let armature = body.armature.unwrap();
    assert_eq!(armature.plates().len(), 1);
    assert!((armature.plates()[0].thickness - 0.002).abs() < 1e-5);
    assert_eq!(armature.straps().len(), 1);
    assert_eq!((armature.ties().len(), armature.beats().len()), (1, 1));
    // How fat the piece was is not for the body to be.
    assert!(!document.text().contains("layer fat"));
    assert!(document.undo());
    assert_eq!(document.text(), BODY);
}

#[test]
fn a_piece_on_one_side_gets_a_twin() {
    let piece = parts(LIMB);
    let (mut document, _) = open("twins.flesh", BODY);
    let to = Graft {
        from: "trunk.0",
        toward: Some(("trunk.1", 0.5)),
        at: Vec3::new(0.1, 0.5, 0.0),
        fit: Fit {
            turn: Quat::from_rotation_arc(Vec3::Z, Vec3::X),
            size: 0.5,
        },
        side: Some(Side::Left),
    };
    document.graft(&piece, &to).unwrap();
    document.release();
    let body = document.build();
    assert!(body.notices.is_empty(), "{:?}", body.notices);
    let armature = body.armature.unwrap();
    for handle in &body.points {
        let twin = armature.twin(&handle.joint).unwrap();
        assert!(at(&document, &twin).distance(mirrored(handle.position)) < 1e-3);
    }
    // The trunk, and a stalk and two horns on both sides.
    assert_eq!(body.points.len(), 3 + 2 * (3 + 2 + 2));
    assert_eq!(armature.plates().len(), 2);
    assert_eq!(armature.straps().len(), 2);
}

#[test]
fn a_limb_can_be_kept_as_a_piece_and_put_back() {
    let (mut document, _) = open("kept.flesh", LIMB);
    document.set_slider("size", 3.0);
    let text = document.piece("stalk.1", "my limb").unwrap();
    assert!(text.starts_with("creature my_limb {"), "{text}");
    assert!(document.piece("body.1", "all").is_none());
    let piece = parts(&text);
    assert!(piece.arm.distance(Vec3::Z * 1.5) < 1e-3, "{}", piece.arm);
    let (mut other, _) = open("onto.flesh", BODY);
    let to = Graft {
        from: "trunk.2",
        toward: None,
        at: Vec3::Y * 2.0,
        fit: Fit::default(),
        side: None,
    };
    other.graft(&piece, &to).unwrap();
    let there = other.build();
    assert!(there.notices.is_empty(), "{:?}", there.notices);
    let armature = there.armature.unwrap();
    assert_eq!(there.points.len(), 3 + 3 + 2 + 2);
    assert_eq!((armature.plates().len(), armature.straps().len()), (1, 1));
    assert_eq!(armature.beats().len(), 1);
}

#[test]
fn a_file_that_is_no_piece_says_why() {
    let problem = |text: &str| pieces::read("odd", text).unwrap_err();
    assert!(
        problem(
            "creature a { anatomy { bone a { points = [(0, 0, 0), (0, 1, 0)]\n radius = 0.1 } } }"
        )
        .contains("grows")
    );
    assert!(problem("creature a { anatomy { fan a { bones = true } } }").contains("bones"));
    assert!(problem("creature a {").contains("odd.flesh"));
}
