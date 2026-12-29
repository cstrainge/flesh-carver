//! Working on edit layers, hiding them, and what the file says about that.

use std::fs;
use std::path::PathBuf;

use flesh_creature::{Document, EditLayer};

const BEAST: &str = "creature beast {
  anatomy {
    bone body {
      points = [(0, 0, 0), (0, 0.4, 0), (0, 0.8, 0)]
      radius = [0.2, 0.18, 0.1]
      color = #885533
    }
    bone arm {
      parent = body.points[1]
      points = [(0.15, 0, 0), (0.5, 0, 0), (0.8, 0, 0)]
      radius = [0.07, 0.06, 0.04]
    }
  }
}
";

fn beast(name: &str) -> Document {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("edit-layers");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join(format!("{name}.flesh"));
    fs::write(&path, BEAST).unwrap();
    Document::open(&path).unwrap()
}

fn radius(beast: &Document, joint: &str) -> f32 {
    let points = &beast.body().points;
    points.iter().find(|p| p.joint == joint).unwrap().radius
}

fn thicken(beast: &mut Document, joint: &str, radius: f32) {
    assert!(beast.set_radius(joint, radius));
    beast.release();
}

fn is_near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

fn state(is_hidden: bool, is_locked: bool) -> EditLayer {
    EditLayer {
        is_hidden,
        is_locked,
    }
}

fn hide(beast: &mut Document, name: &str, is_hidden: bool) {
    assert!(beast.set_layer(name, state(is_hidden, false)));
    beast.release();
}

#[test]
fn what_is_done_on_a_layer_hides_with_it() {
    let mut beast = beast("hides");
    let name = beast.add_layer("Big arms").unwrap();
    beast.release();
    let empty = beast.text();
    assert!(beast.pick_layer(Some(&name)));
    thicken(&mut beast, "arm.1", 0.09);
    thicken(&mut beast, "body.0", 0.3);
    // The creature itself is as it was in the file.
    let text = beast.text();
    assert!(text.contains("radius = [0.07, 0.06, 0.04]"), "{text}");
    assert!(text.contains("arm.radius"), "{text}");
    assert!(is_near(radius(&beast, "arm.1"), 0.09));
    assert!(is_near(radius(&beast, "body.0"), 0.3));

    hide(&mut beast, &name, true);
    assert!(is_near(radius(&beast, "arm.1"), 0.06));
    assert!(is_near(radius(&beast, "body.0"), 0.2));
    hide(&mut beast, &name, false);
    assert!(is_near(radius(&beast, "arm.1"), 0.09));
    assert_eq!(beast.text(), text);

    // Each edit is a step of its own.
    for _ in 0..3 {
        assert!(beast.undo());
    }
    assert!(is_near(radius(&beast, "body.0"), 0.2));
    assert!(is_near(radius(&beast, "arm.1"), 0.09));
    assert!(beast.undo());
    assert_eq!(beast.text(), empty);
}

#[test]
fn a_layer_at_half_strength_ends_up_where_the_hand_leaves_it() {
    let mut beast = beast("half");
    let name = beast.add_layer("Big arms").unwrap();
    beast.release();
    beast.tune_sliders(&[(name.clone(), 0.5)]);
    beast.release();
    beast.pick_layer(Some(&name));
    thicken(&mut beast, "arm.1", 0.09);
    assert!(is_near(radius(&beast, "arm.1"), 0.09));
    thicken(&mut beast, "arm.1", 0.12);
    assert!(is_near(radius(&beast, "arm.1"), 0.12));
    beast.tune_sliders(&[(name.clone(), 1.0)]);
    beast.release();
    assert!(is_near(radius(&beast, "arm.1"), 0.24));
}

#[test]
fn layers_and_the_plain_creature_change_on_their_own() {
    let mut beast = beast("alone");
    let one = beast.add_layer("One").unwrap();
    beast.release();
    let two = beast.add_layer("Two").unwrap();
    beast.release();
    beast.pick_layer(Some(&one));
    thicken(&mut beast, "arm.1", 0.12);
    beast.pick_layer(Some(&two));
    thicken(&mut beast, "arm.1", 0.18);
    beast.pick_layer(None);
    thicken(&mut beast, "arm.1", 0.36);
    hide(&mut beast, &one, true);
    assert!(is_near(radius(&beast, "arm.1"), 0.18));
    hide(&mut beast, &two, true);
    assert!(is_near(radius(&beast, "arm.1"), 0.12));
    hide(&mut beast, &one, false);
    hide(&mut beast, &two, false);

    // Merged, copied and turned into a slider, they still do the same.
    let copy = beast.copy_layer(&two).unwrap();
    beast.release();
    assert!(is_near(radius(&beast, "arm.1"), 0.54));
    hide(&mut beast, &copy, true);
    assert!(beast.below_layer(&one).is_err());
    assert_eq!(beast.merge_layer(&two).unwrap().name, one);
    beast.release();
    assert_eq!(beast.edit_layers().len(), 2);
    assert!(is_near(radius(&beast, "arm.1"), 0.36));
    hide(&mut beast, &one, true);
    assert!(is_near(radius(&beast, "arm.1"), 0.12));
    hide(&mut beast, &one, false);
    assert!(beast.turn_layer(&one, false));
    beast.release();
    assert_eq!(beast.edit_layers().len(), 1);
    assert!(is_near(radius(&beast, "arm.1"), 0.36));
    assert!(beast.turn_layer(&one, true));
    beast.release();
    assert!(is_near(radius(&beast, "arm.1"), 0.36));
}

#[test]
fn what_a_layer_cannot_take_goes_on_the_plain_creature_and_says_so() {
    let mut beast = beast("astray");
    let name = beast.add_layer("One").unwrap();
    beast.release();
    beast.pick_layer(Some(&name));
    assert!(beast.take_astray().is_none());
    // Parts.
    let points = beast.body().points.len();
    assert!(beast.delete("arm.2"));
    beast.release();
    assert!(beast.take_astray().is_some());
    assert!(beast.body().points.len() < points);
    // A locked or hidden one.
    for state in [state(true, false), state(false, true)] {
        assert!(beast.set_layer(&name, state));
        beast.release();
        let was = radius(&beast, "body.0");
        thicken(&mut beast, "body.0", was + 0.05);
        assert!(is_near(radius(&beast, "body.0"), was + 0.05));
        assert!(beast.take_astray().unwrap().starts_with("One is"));
    }
    // It is not in hand anymore once it is gone.
    assert!(beast.delete_slider(&name));
    beast.release();
    assert!(beast.layer_in_hand().is_none());
}
