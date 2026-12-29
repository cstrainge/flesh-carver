//! Sliders that reshape a creature, and how the artist makes them.

use flesh_creature::{Document, Library, Mismatch, Shape, Unit};
use flesh_kernel::{Scar, Side, Vec3};
use std::fs;
use std::path::PathBuf;

const ARM: &str = r#"creature arm {
  sliders {
    bulky {
      label = "Bulky"
      value = 0
      range = [-1, 1]
      arm.radius *= [1.2, 1.5, 1]
      arm.muscle *= 1.2
    }

    long {
      value = 0
      arm.stretch *= [1, 1.4, 1.2]
      hand.start += (0, 0.01, 0)
    }

    bent {
      value = 0
      arm.turn += [(0, 0, 0), (0, 0, 0), (0, 0, 50deg)]
      arm.tone += 0.2
      hand.parent += -0.5
    }
  }

  anatomy {
    bone arm { // the arm itself
      points = [(0, 0, 0), (0.3, 0, 0), (0.6, 0.05, 0)]
      radius = [0.08, 0.06, 0.04]
      muscle = [1.5, 1.2]
    }

    bone hand {
      parent = arm.points[2]
      points = [(0, 0, 0), (0.1, 0, 0)]
      radius = 0.03
    }
  }
}
"#;

fn open(name: &str, files: &[(&str, &str)]) -> Document {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("sliders");
    let folder = folder.join(name);
    fs::create_dir_all(&folder).unwrap();
    for (name, text) in files {
        fs::write(folder.join(name), text).unwrap();
    }
    Document::open(&folder.join(files[0].0)).unwrap()
}

fn arm(name: &str) -> Document {
    open(name, &[("arm.flesh", ARM)])
}

/// Where every point is and how thick it is.
fn shape(document: &Document) -> Vec<(Vec3, f32)> {
    let body = document.build();
    assert_eq!(body.notices, []);
    assert!(body.armature.unwrap().compile().is_ok());
    body.points.iter().map(|p| (p.position, p.radius)).collect()
}

#[track_caller]
fn assert_same(a: &[(Vec3, f32)], b: &[(Vec3, f32)], by: f32) {
    assert_eq!(a.len(), b.len());
    for (a, b) in a.iter().zip(b) {
        assert!(
            a.0.distance(b.0) < by && (a.1 - b.1).abs() < by,
            "{a:?} {b:?}"
        );
    }
}

fn point(document: &Document, joint: &str) -> (Vec3, f32) {
    let points = document.build().points;
    let point = points.iter().find(|p| p.joint == joint).unwrap();
    (point.position, point.radius)
}

#[test]
fn a_slider_does_what_it_says_and_only_its_place_is_saved() {
    let mut arm = arm("says");
    assert!(arm.set_slider("bulky", 1.0));
    assert!((point(&arm, "arm.1").1 - 0.09).abs() < 1e-6);
    // Halfway there and halfway more is the whole way.
    assert!(arm.set_slider("bulky", 0.5));
    assert!((point(&arm, "arm.1").1 - 0.06 * 1.5f32.sqrt()).abs() < 1e-6);
    // Below 0 it is the opposite.
    assert!(arm.set_slider("bulky", -1.0));
    assert!((point(&arm, "arm.1").1 - 0.04).abs() < 1e-6);
    assert_eq!(arm.text(), ARM.replacen("value = 0", "value = -1", 1));
    // The end of its range is the end.
    assert!(arm.set_slider("bulky", 7.0));
    assert!((point(&arm, "arm.1").1 - 0.09).abs() < 1e-6);
    assert!(!arm.set_slider("wings", 1.0));
    arm.set_slider("bulky", 0.0);
    assert_eq!(arm.text(), ARM);
}

#[test]
fn a_file_looks_the_same_wherever_it_is_opened() {
    let moved = ARM.replace("value = 0", "value = 0.7");
    let document = open("same", &[("arm.flesh", &moved)]);
    let mut library = Library::default();
    library.add("arm", &moved).unwrap();
    let body = library.creature("arm").unwrap().build();
    let points: Vec<_> = body.points.iter().map(|p| (p.position, p.radius)).collect();
    assert_same(&shape(&document), &points, 1e-6);
    assert_eq!(document.text(), moved);
    // Another creature that starts from it has places of its own.
    let child = "creature mine : arm {\n  sliders {\n    long {\n      value = -1\n    }\n  }\n}\n";
    let mut mine = open("child", &[("mine.flesh", child), ("arm.flesh", ARM)]);
    let (at, _) = point(&mine, "arm.1");
    assert!((at.x - 0.3 / 1.4).abs() < 1e-5, "{at}");
    assert!(mine.set_slider("bulky", 1.0));
    assert!((point(&mine, "arm.1").1 - 0.09).abs() < 1e-6);
    let text = mine.text();
    assert!(text.contains("bulky {\n      value = 1\n    }"), "{text}");
}

#[test]
fn sliders_can_be_moved_in_any_order() {
    let mut a = arm("order-a");
    let mut b = arm("order-b");
    for (slider, at) in [("bulky", 0.8), ("long", -0.6), ("bent", 1.0)] {
        a.set_slider(slider, at);
    }
    for (slider, at) in [
        ("bent", -1.0),
        ("long", -0.6),
        ("bent", 1.0),
        ("bulky", 0.8),
    ] {
        b.set_slider(slider, at);
    }
    assert_same(&shape(&a), &shape(&b), 1e-6);
    assert_eq!(a.text(), b.text());
}

#[test]
fn tools_work_on_what_is_on_the_screen() {
    let mut arm = arm("tools");
    for slider in ["bulky", "long", "bent"] {
        arm.set_slider(slider, 0.9);
    }
    // A joint lands where the pointer is, however much the sliders turn it.
    let to = point(&arm, "arm.2").0 + Vec3::new(-0.1, 0.12, 0.03);
    assert!(arm.drag("arm.2", to, true));
    arm.release();
    assert!(point(&arm, "arm.2").0.distance(to) < 3e-4);
    let thick = Shape {
        radius: 0.11,
        aspect: 1.3,
    };
    assert!(arm.set_shape(&[("arm.1".to_owned(), thick)]));
    arm.release();
    assert!(arm.set_muscle("arm.1", 2.0));
    arm.release();
    assert!(arm.set_tone("arm.1", 0.4));
    arm.release();
    assert!((point(&arm, "arm.1").1 - 0.11).abs() < 2e-4);
    assert_eq!(
        arm.muscle("arm.1").map(|m| (m * 100.0).round()),
        Some(200.0)
    );

    // It is still there after saving, and the sliders still go both ways.
    let seen = shape(&arm);
    let text = arm.text();
    let mut again = open("tools-again", &[("arm.flesh", &text)]);
    assert_same(&seen, &shape(&again), 3e-4);
    for slider in ["bulky", "long", "bent"] {
        again.set_slider(slider, 0.0);
    }
    assert!((point(&again, "arm.1").1 - 0.11 / 1.5f32.powf(0.9)).abs() < 3e-4);
    for slider in ["long", "bent", "bulky"] {
        again.set_slider(slider, 0.9);
    }
    assert_same(&seen, &shape(&again), 3e-4);
    // Lines that nobody touched are as they were.
    assert!(text.contains("bone arm { // the arm itself"));
    assert!(text.contains("parent = arm.points[2]\n"));
    // Undo goes all the way back.
    while arm.undo() {}
    for slider in ["bulky", "long", "bent"] {
        arm.set_slider(slider, 0.0);
    }
    assert_eq!(arm.text(), ARM);
}

#[test]
fn a_moved_slider_is_one_step_to_undo() {
    let mut arm = arm("undo");
    let before = shape(&arm);
    for i in 1..=10 {
        assert!(arm.tune_sliders(&[("long".to_owned(), f64::from(i) / 10.0)]));
    }
    arm.release();
    let after = shape(&arm);
    assert!(arm.undo());
    assert_eq!(arm.text(), ARM);
    assert_same(&before, &shape(&arm), 1e-6);
    assert!(arm.redo());
    assert_same(&after, &shape(&arm), 1e-6);
    // One that is dropped leaves nothing.
    arm.tune_sliders(&[("long".to_owned(), 0.0)]);
    arm.cancel();
    assert_same(&after, &shape(&arm), 1e-6);
}

#[test]
fn reshaping_makes_a_slider() {
    let mut arm = arm("make");
    arm.set_slider("bulky", 0.5);
    let start = shape(&arm);
    let text = arm.text();
    assert!(arm.start_shaping(None));
    assert_eq!(
        arm.finish_shaping("Nothing", "", false),
        Err(Mismatch::Same)
    );
    let to = point(&arm, "arm.2").0 + Vec3::new(0.2, -0.3, 0.1);
    assert!(arm.drag("arm.2", to, true));
    arm.release();
    assert!(arm.set_radius("hand.1", 0.05));
    arm.release();
    let reached = shape(&arm);
    let made = arm.finish_shaping("Long \"claw\" hand", "", false).unwrap();
    assert_eq!(made.name, "long__claw__hand");
    assert_eq!(made.left_out, Vec::<String>::new());
    assert_same(&reached, &shape(&arm), 3e-4);
    arm.set_slider(&made.name, 0.0);
    assert_same(&start, &shape(&arm), 1e-5);
    arm.set_slider(&made.name, 1.0);

    // It can be given another shape, and keeps its place among the others.
    assert!(arm.start_shaping(Some(&made.name)));
    assert_eq!(arm.shaped_slider().unwrap().label, "Long  claw  hand");
    assert_same(&reached, &shape(&arm), 3e-4);
    assert!(arm.set_radius("hand.1", 0.09));
    arm.release();
    let bigger = shape(&arm);
    let made = arm.finish_shaping("Meaty", "", false).unwrap();
    assert_same(&bigger, &shape(&arm), 3e-4);
    let label = |arm: &Document| arm.slider_settings().pop().unwrap().label;
    assert_eq!(label(&arm), "Meaty");
    arm.set_slider(&made.name, 0.0);
    assert_same(&start, &shape(&arm), 1e-4);

    // Making it was one step to undo, and so was changing it.
    assert!(arm.undo());
    assert_eq!(label(&arm), "Long  claw  hand");
    assert!(arm.undo());
    assert_eq!(arm.text(), text);
    assert!(!arm.undo());

    // Changing one's mind puts it all back.
    assert!(arm.start_shaping(Some("bent")));
    assert!(arm.set_radius("hand.1", 0.09));
    arm.release();
    arm.cancel_shaping();
    assert_eq!(arm.text(), text);
    assert_same(&start, &shape(&arm), 1e-6);
}

#[test]
fn a_slider_cannot_add_parts_and_says_so() {
    let mut arm = arm("parts");
    assert!(arm.start_shaping(None));
    assert!(arm.delete("hand.1"));
    arm.release();
    let gone = arm.finish_shaping("x", "", false);
    assert_eq!(gone, Err(Mismatch::Gone("hand".to_owned())));
    assert!(arm.is_shaping());
    arm.undo();
    assert!(arm.split("arm.1", 0.5).is_some());
    arm.release();
    let joints = arm.finish_shaping("x", "", false);
    assert_eq!(joints, Err(Mismatch::Joints("arm".to_owned())));
}

#[test]
fn fat_can_go_into_a_slider() {
    let mut arm = arm("fat");
    let before = arm.text();
    assert!(arm.start_shaping(None));
    assert!(arm.set_fat(0.8));
    arm.release();
    let made = arm.finish_shaping("Fatter", "", false).unwrap();
    let fat = |arm: &Document| arm.build().armature.unwrap().fat();
    assert!((fat(&arm) - 0.8).abs() < 1e-4);
    arm.set_slider(&made.name, 0.5);
    assert!((fat(&arm) - 0.4).abs() < 1e-4);
    assert!(!arm.text().contains("layer fat"), "{}", arm.text());
    // With fat of its own the slider goes on top.
    assert!(arm.set_fat(0.6));
    arm.release();
    arm.set_slider(&made.name, 0.0);
    assert!((fat(&arm) - 0.2).abs() < 1e-4);
    assert!(arm.delete_slider(&made.name));
    arm.release();
    assert!((fat(&arm) - 0.2).abs() < 1e-4);
    while arm.undo() {}
    assert_eq!(arm.text(), before);
}

#[test]
fn sliders_survive_new_joints_and_go_to_the_other_side() {
    let mut arm = arm("joints");
    for slider in ["bulky", "long", "bent"] {
        arm.set_slider(slider, 1.0);
    }
    let tip = point(&arm, "arm.2").0;
    assert!(arm.split("arm.1", 0.5).is_some());
    arm.release();
    assert!(point(&arm, "arm.3").0.distance(tip) < 1e-3);
    for slider in ["bulky", "long", "bent"] {
        arm.set_slider(slider, 0.0);
    }
    let tip = point(&arm, "arm.3").0;
    assert!(tip.distance(Vec3::new(0.6, 0.05, 0.0)) < 2e-3, "{tip}");

    assert!(arm.copy_across("hand", Side::Left).is_some());
    arm.release();
    for slider in ["bulky", "long", "bent"] {
        arm.set_slider(slider, 1.0);
    }
    let [left, right] = ["hand_left.1", "hand_right.1"].map(|joint| point(&arm, joint).0);
    let host = point(&arm, "hand_left.0").0;
    let twin = point(&arm, "hand_right.0").0;
    let (left, right) = (left - host, right - twin);
    assert!(left.distance(right * Vec3::new(-1.0, 1.0, 1.0)) < 1e-4);

    // What is cut off takes its lines along.
    assert!(arm.delete("hand_right.1"));
    arm.release();
    assert!(!arm.text().contains("hand_right"), "{}", arm.text());
}

#[test]
fn a_slider_can_be_nothing_but_strokes() {
    let mut arm = arm("strokes");
    let before = arm.text();
    assert!(arm.start_shaping(None));
    let made = arm.finish_shaping("Scabs", "Skin", true).unwrap();
    assert_eq!(made.name, "scabs");
    assert!(arm.is_own_slider("scabs"));
    let mut strokes = vec![
        vec![Scar::new(0.01).on_slider(Some("scabs".into()))],
        vec![Scar::new(0.01)],
    ];
    let doses = |arm: &mut Document, strokes: &mut Vec<Vec<Scar>>| {
        arm.dose_strokes(strokes, |_| true);
        [strokes[0][0].dose(), strokes[1][0].dose()]
    };
    assert_eq!(doses(&mut arm, &mut strokes), [1.0, 1.0]);
    assert!(arm.set_slider("scabs", 0.25));
    assert_eq!(doses(&mut arm, &mut strokes), [0.25, 1.0]);
    // While it is being changed, all of it shows.
    assert!(arm.start_shaping(Some("scabs")));
    assert_eq!(doses(&mut arm, &mut strokes), [1.0, 1.0]);
    arm.cancel_shaping();
    assert!(arm.delete_slider("scabs"));
    arm.release();
    assert_eq!(arm.text(), before);
}

#[test]
fn one_number_stretches_all_of_a_limb() {
    let text = ARM.replace("arm.stretch *= [1, 1.4, 1.2]", "arm.stretch *= 2");
    assert_ne!(text, ARM);
    let mut arm = open("stretch", &[("arm.flesh", &text)]);
    let [before, after] = [0.0, 1.0].map(|at| {
        assert!(arm.set_slider("long", at));
        ["arm.0", "arm.1", "arm.2"].map(|joint| point(&arm, joint).0)
    });
    for (a, b) in before.windows(2).zip(after.windows(2)) {
        assert!((b[1].distance(b[0]) - 2.0 * a[1].distance(a[0])).abs() < 1e-5);
    }
}

#[test]
fn all_variants_come_from_the_same_original() {
    let mut arm = arm("original");
    let place = |document: &Document| {
        let armature = document.original().unwrap();
        let joints = armature.joints(&Default::default()).into_iter();
        let joints = joints.map(|(id, p)| (p, armature.joint_at_rest(id).radius));
        joints.collect::<Vec<_>>()
    };
    let before = place(&arm);
    for value in [1.0, -1.0] {
        arm.set_slider("bulky", value);
        arm.set_slider("long", value);
        assert_same(&place(&arm), &before, 1e-6);
    }
}

#[test]
fn a_real_size_is_one_line_in_the_file() {
    let mut arm = arm("size");
    let before = shape(&arm);
    assert_eq!((arm.scale(), arm.unit()), (1.0, None));
    assert!(arm.set_scale(0.0075401));
    arm.release();
    assert!(arm.set_unit(Some(Unit::Feet)));
    arm.release();
    let text = arm.text();
    assert!(
        text.contains("  size {\n    scale = 0.0075401\n    unit = \"ft\"\n  }"),
        "{text}"
    );
    assert_eq!((arm.scale(), arm.unit()), (0.0075401, Some(Unit::Feet)));
    // Nothing that is sculpted knows about it.
    assert_same(&shape(&arm), &before, 1e-9);
    assert!(arm.set_unit(None));
    assert_eq!(arm.unit(), None);
    assert!(!arm.set_scale(-1.0));
    // Another creature that starts from it is as large.
    let mine = "creature mine : arm {\n}\n";
    let mine = open("sized", &[("mine.flesh", mine), ("arm.flesh", &arm.text())]);
    assert_eq!(mine.scale(), 0.0075401);
}

#[test]
fn a_limb_can_have_more_numbers_than_joints() {
    let fine = "radius = [0.08, 0.09, 0.05, 0.06, 0.07, 0.03, 0.04]\n      crease = [0, 0.4, 0]";
    let text = ARM.replace("radius = [0.08, 0.06, 0.04]", fine);
    let text = text.replace(
        "arm.muscle *= 1.2\n",
        "arm.radius *= [1, 1, 1, 2, 1, 1, 1]\n      arm.crease *= 1.5\n",
    );
    let mut arm = open("fine", &[("arm.flesh", &text)]);
    let before = arm.text();
    assert!(arm.set_slider("bulky", 1.0));
    // The three factors are spread over all seven, and the middle one gets twice as big too.
    for (joint, thick) in [("arm.0", 0.096), ("arm.1", 0.18), ("arm.2", 0.04)] {
        let (_, radius) = point(&arm, joint);
        assert!((radius - thick).abs() < 1e-4, "{radius} at {joint}");
    }
    assert_eq!(arm.build().notices, []);
    arm.release();
    assert_eq!(arm.text(), before.replacen("value = 0", "value = 1", 1));
    assert!(arm.set_slider("bulky", 0.0));
    arm.release();
    assert_eq!(arm.text(), before);
}
