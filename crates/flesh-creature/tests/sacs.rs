//! Guts and the like, in files and through edits.

use flesh_creature::{Called, Document};
use flesh_kernel::{Sac, Side, Vec3};

const TRUNK: &str = "creature Trunk {
  anatomy {
    spline body {
      points = [(0, 0, 0), (0, 0.25, 0), (0, 0.5, 0)]
      radius = [0.12, 0.1, 0.12]
    }
    sac guts {
      parent = body.points[1]
      at = (0, 0, 0.5)
      size = (0.9, 1, 0.8)
    }
  }
}
";

fn open(name: &str, text: &str) -> Document {
    let path = std::env::temp_dir().join(format!("sac-{}-{name}.flesh", std::process::id()));
    std::fs::write(&path, text).unwrap();
    let document = Document::open(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    document
}

fn sacs(document: &Document) -> Vec<Sac> {
    let body = document.build();
    assert!(body.notices.is_empty(), "{:?}", body.notices);
    body.armature.unwrap().sacs().to_vec()
}

#[test]
fn guts_come_from_the_file_and_can_change() {
    let mut document = open("back", TRUNK);
    let [guts] = &sacs(&document)[..] else {
        panic!("there is one")
    };
    assert_eq!((guts.at, guts.full), (Vec3::new(0.0, 0.0, 0.5), 1.0));
    let mut guts = guts.clone();
    (guts.full, guts.at) = (0.25, Vec3::new(0.125, 0.0, 0.5));
    assert!(document.set_sac(&guts));
    document.release();
    assert_eq!(sacs(&document), [guts.clone()]);

    let twin = Sac {
        at: Vec3::new(-0.125, 0.0, 0.5),
        ..guts.clone()
    };
    let name = document.add_sac(&twin, Called::On(Side::Right)).unwrap();
    document.release();
    assert_eq!(sacs(&document).len(), 2);
    assert!(document.delete_sac(&name));
    document.release();
    assert_eq!(sacs(&document), [guts]);
}

#[test]
fn a_mistake_is_told_and_nothing_else_breaks() {
    let document = open("bad", &TRUNK.replace("size = (0.9, 1, 0.8)", "size = 3"));
    let body = document.build();
    assert_eq!(body.notices.len(), 1);
    assert!(body.armature.unwrap().sacs().is_empty());
}
