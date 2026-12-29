//! What faces can do, in files and through edits.

use flesh_creature::{Called, Document};
use flesh_kernel::{Expression, Pose, Quat, Side, Tug, Vec3};

const FACE: &str = "creature Face {
  anatomy {
    spline neck {
      points = [(0, 0, 0), (0, 0.3, 0.1), (0, 0.28, 0.35)]
      radius = [0.07, 0.045, 0.02]
    }
    spline ear {
      parent = neck.points[1]
      points = [(0.03, 0.03, 0), (0.08, 0.1, 0)]
      radius = [0.01, 0.005]
    }
    eye eye1 {
      parent = neck.points[1.5]
      toward = (1, 0, 0)
      size = 0.01
    }
  }
}
";

fn open(name: &str) -> Document {
    let path = std::env::temp_dir().join(format!("face-{}-{name}.flesh", std::process::id()));
    std::fs::write(&path, FACE).unwrap();
    let document = Document::open(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    document
}

fn snarl() -> Expression {
    Expression {
        name: "noseSneer".into(),
        openings: vec![("eye1".into(), 0.25), ("eye1.lid2".into(), 0.0)],
        bends: vec![("ear.1".into(), Quat::from_rotation_y(0.5))],
    }
}

fn tug() -> Tug {
    Tug {
        name: "any".into(),
        of: "noseSneer".into(),
        home: "neck.2".into(),
        along: 0.5,
        at: Vec3::new(0.5, 0.25, 1.0),
        reach: 1.5,
        pull: Vec3::new(0.0, 0.25, 0.125),
    }
}

#[test]
fn an_expression_comes_back_from_the_file() {
    let mut document = open("back");
    assert!(document.set_expression(&snarl()));
    document.release();
    let name = document.add_tug(&tug(), Called::Alone).unwrap();
    document.release();
    let body = document.build();
    assert!(body.notices.is_empty(), "{:?}", body.notices);
    let body = body.armature.unwrap();
    let own = body.expression("noseSneer").unwrap();
    assert_eq!(own.openings, snarl().openings);
    assert_eq!(own.bends[0].0, snarl().bends[0].0);
    assert!(own.bends[0].1.angle_between(snarl().bends[0].1) < 1e-3);
    let mut same = tug();
    same.name = name.as_str().into();
    // Where a bone is has a few digits.
    same.along = body.tugs()[0].along;
    assert!((same.along - tug().along).abs() < 1e-3);
    assert_eq!(body.tugs(), [same.clone()]);
    let mut pose = Pose::default();
    pose.express("noseSneer", 1.0);
    assert_eq!(body.compile_posed(&pose).unwrap().tugs().len(), 1);

    // It can change, and it can go, with all of it.
    same.pull *= 0.5;
    assert!(document.set_tug(&same));
    document.release();
    assert_eq!(document.build().armature.unwrap().tugs(), [same]);
    assert!(document.delete_expression("noseSneer"));
    document.release();
    let gone = document.build().armature.unwrap();
    assert!(gone.expressions().is_empty() && gone.tugs().is_empty());
    assert!(!document.delete_expression("noseSneer"));
    while document.undo() {}
    assert_eq!(document.text(), FACE);
}

#[test]
fn a_name_must_be_free_and_a_name() {
    let mut document = open("name");
    for name in ["neck", "eye1", "17 eyes", "", "é"] {
        let named = Expression {
            name: name.into(),
            ..snarl()
        };
        assert!(!document.set_expression(&named), "{name}");
        document.cancel();
        assert_eq!(document.text(), FACE);
    }
}

#[test]
fn what_is_gone_does_nothing() {
    let mut document = open("gone");
    assert!(document.set_expression(&snarl()));
    document.release();
    assert!(document.delete_eye("eye1"));
    document.release();
    let body = document.build();
    assert!(body.notices.is_empty(), "{:?}", body.notices);
    let mut pose = Pose::default();
    pose.express("noseSneer", 1.0);
    body.armature.unwrap().compile_posed(&pose).unwrap();
}

#[test]
fn a_copy_on_the_other_side_joins_in() {
    let mut document = open("copy");
    assert!(document.set_expression(&snarl()));
    document.release();
    assert!(document.copy_across("ear", Side::Left).is_some());
    document.release();
    let body = document.build();
    assert!(body.notices.is_empty(), "{:?}", body.notices);
    let body = body.armature.unwrap();
    let own = body.expression("noseSneer").unwrap();
    let bends: Vec<_> = own.bends.iter().map(|(name, _)| &**name).collect();
    assert_eq!(bends, ["ear_left.1", "ear_right.1"]);
    assert!(own.bends[1].1.angle_between(Quat::from_rotation_y(-0.5)) < 1e-3);
}
