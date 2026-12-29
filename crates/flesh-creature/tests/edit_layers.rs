//! Working on edit layers, hiding them, and what the file says about that.

use std::fs;
use std::path::PathBuf;

use flesh_creature::{Called, Document, EditLayer, Shoot};
use flesh_kernel::Vec3;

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

fn horned(name: &str) -> (Document, String, String) {
    let mut beast = beast(name);
    let layer = beast.add_layer("Horns").unwrap();
    beast.release();
    assert!(beast.pick_layer(Some(&layer)));
    let horn = beast
        .grow(&Shoot {
            from: "body.2",
            toward: None,
            extend: false,
            base: Vec3::Y * 0.8,
            through: &[],
            tip: Vec3::Y * 1.1,
            radii: [0.04, 0.03],
            softness: 0.02,
            called: Called::Alone,
        })
        .unwrap();
    beast.release();
    assert_eq!(beast.take_astray(), None);
    let limb = horn.split('.').next().unwrap().to_owned();
    (beast, layer, limb)
}

#[test]
fn a_new_part_hides_with_its_layer() {
    let (mut beast, layer, horn) = horned("part");
    let text = beast.text();
    assert!(text.contains(&format!("edit = {layer}")), "{text}");
    assert!(beast.shown().is_none());
    // What is done to it on another layer hides with it and comes back with it.
    let other = beast.add_layer("Fat").unwrap();
    beast.release();
    assert!(beast.pick_layer(Some(&other)));
    let tip = format!("{horn}.1");
    thicken(&mut beast, &tip, 0.05);
    assert!(beast.text().contains(&format!("{horn}.radius")));
    hide(&mut beast, &layer, true);
    let shown = beast.shown().unwrap();
    assert!(shown.find(&tip).is_none() && shown.find("arm.2").is_some());
    assert!(is_near(radius(&beast, &tip), 0.05), "it is still there");
    hide(&mut beast, &layer, false);
    assert!(beast.shown().is_none());
    assert!(is_near(radius(&beast, &tip), 0.05));

    // With its own layer in hand it is an ordinary part.
    assert!(beast.pick_layer(Some(&layer)));
    let before = beast.text();
    let block = |text: &str| text.split("sliders").next().unwrap().to_owned();
    thicken(&mut beast, &tip, 0.06);
    assert_ne!(block(&beast.text()), block(&before));
    assert_eq!(beast.take_astray(), None);
}

#[test]
fn layers_with_parts_can_be_merged_and_deleted() {
    let (mut beast, layer, horn) = horned("merge");
    let has = |beast: &Document| beast.text().contains(&format!("bone {horn}"));
    let copy = beast.copy_layer(&layer).unwrap();
    beast.release();
    assert!(beast.parts_on_layer(&copy).is_empty());
    let under = beast.merge_layer(&copy).unwrap();
    beast.release();
    assert_eq!(under.name, layer);
    let top = beast.add_layer("Top").unwrap();
    beast.release();
    assert!(beast.merge_layer(&top).is_ok());
    beast.release();
    assert_eq!(beast.parts_on_layer(&layer), [&*horn]);

    let before = beast.text();
    assert!(beast.turn_layer(&layer, false));
    beast.release();
    assert!(has(&beast) && !beast.text().contains("edit ="));
    assert!(beast.undo());
    assert!(beast.delete_slider(&layer));
    beast.release();
    assert!(!has(&beast) && beast.body().notices.is_empty());
    assert!(beast.undo());
    assert_eq!(beast.text(), before);
}

/// Several layers turn the same limb about different axes, and it stays where the hand leaves
/// it, whichever of them is in hand.
#[test]
fn layers_that_turn_the_same_limb_leave_it_where_it_is_put() {
    let mut beast = beast("turns");
    let layers = ["One", "Two", "Three"].map(|label| {
        let name = beast.add_layer(label).unwrap();
        beast.release();
        name
    });
    assert!(beast.set_slider(&layers[1], 0.6));
    beast.release();
    let place = |beast: &Document, joint: &str| {
        let points = &beast.body().points;
        points.iter().find(|p| p.joint == joint).unwrap().position
    };
    let spots = [
        Vec3::new(0.3, 0.8, 0.2),
        Vec3::new(-0.2, 0.6, 0.5),
        Vec3::new(0.1, 0.1, -0.4),
        Vec3::new(0.5, 0.3, 0.3),
        Vec3::new(-0.4, 0.9, -0.1),
    ];
    let mut astray = 0;
    for step in 0..30 {
        let layer = [Some(&layers[step % 3]), None][usize::from(step % 7 == 6)];
        assert!(beast.pick_layer(layer.map(|name| &**name)));
        let joint = ["arm.1", "arm.2", "arm.0"][step / 3 % 3];
        // Some of these are right on another joint, which squeezes a bone to nothing.
        let off = Vec3::new(0.02, -0.013, 0.007) * (step - step % 4) as f32;
        let at = spots[step % 5] + off;
        let others = ["body.0", "body.1", "body.2"].map(|joint| place(&beast, joint));
        assert!(beast.drag(joint, at, false));
        let there = ["arm.0", "arm.1", "arm.2"].map(|joint| place(&beast, joint));
        beast.release();
        astray += usize::from(beast.take_astray().is_some());
        let now = ["arm.0", "arm.1", "arm.2"].map(|joint| place(&beast, joint));
        for (a, b) in there.iter().zip(now) {
            assert!(a.distance(b) < 3e-3, "{step}: {a} is now {b}");
        }
        assert_eq!(others[1], place(&beast, "body.1"));
    }
    assert!(astray < 8, "{astray}");
}

/// Duplicating a limb reshapes others and adds parts to them at once.
#[test]
fn new_parts_and_a_new_shape_go_on_the_layer_together() {
    let mut beast = beast("both");
    let text = |beast: &Document| beast.text().split("sliders").next().unwrap().to_owned();
    let plain = text(&beast);
    let layer = beast.add_layer("Copy").unwrap();
    beast.release();
    assert!(beast.pick_layer(Some(&layer)));
    for size in [0.09, 0.12] {
        beast.start_over();
        assert!(beast.also(|beast| beast.set_radius("arm.1", size)));
        if size < 0.1 {
            let shoot = Shoot {
                from: "arm.2",
                toward: None,
                extend: false,
                base: Vec3::new(0.8, 0.4, 0.0),
                through: &[],
                tip: Vec3::new(1.0, 0.4, 0.0),
                radii: [0.03, 0.01],
                softness: 0.0,
                called: Called::Alone,
            };
            assert!(beast.also(|beast| beast.grow(&shoot)).is_some());
        } else {
            let claw = format!("{}.1", beast.parts_on_layer(&layer)[0]);
            assert!(beast.also(|beast| beast.set_radius(&claw, 0.02)));
        }
        beast.release();
        assert_eq!(beast.take_astray(), None);
        let claws = beast.parts_on_layer(&layer);
        assert_eq!(claws.len(), 1);
        let claw = format!("{}.1", claws[0]);
        let claw_size = if size < 0.1 { 0.01 } else { 0.02 };
        assert!(is_near(radius(&beast, "arm.1"), size));
        assert!(is_near(radius(&beast, &claw), claw_size));
        assert!(!beast.text().contains(&format!("{}.radius", claws[0])));
        hide(&mut beast, &layer, true);
        assert!(is_near(radius(&beast, "arm.1"), 0.06));
        assert!(beast.shown().unwrap().find(&claw).is_none());
        hide(&mut beast, &layer, false);
        assert!(is_near(radius(&beast, "arm.1"), size));
    }
    assert!(beast.delete_slider(&layer));
    beast.release();
    // The last brace is after the sliders, if there are any.
    let body = |text: &str| text.trim_end_matches(['}', '\n', ' ']).to_owned();
    assert_eq!(body(&text(&beast)), body(&plain));
}
