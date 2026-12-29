//! Making limbs like another one.

use std::fs;
use std::path::PathBuf;

use flesh_creature::Document;
use flesh_kernel::{Armature, Vec3, mirrored};

fn open(file: &str, text: &str) -> Document {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("duplicates");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join(file);
    fs::write(&path, text).unwrap();
    Document::open(&path).unwrap()
}

/// A body with six legs. All that was done is on the first one on the left.
fn insect(extra: &str) -> String {
    let leg = |name: &str, seat: usize, x: f32, size: f32, more: &str| {
        let [a, b, c] = [0.2, 0.6, 1.0].map(|out| x * out * size);
        let [knee, low] = [0.1 * size, -0.8 * size];
        format!(
            "    bone {name} {{
      parent = trunk.points[{seat}]
      points = [({a}, 0, 0), ({b}, {knee}, 0), ({c}, {low}, 0)]
      radius = [{}, {}, {}]
{more}    }}\n",
            0.08 * size,
            0.06 * size,
            0.04 * size,
        )
    };
    let made = "      aspect = [1, 1.5, 1.2]\n      muscle = [1.4, 0.5]\n      softness = 0.03\n";
    let mut text = String::from(
        "creature insect {\n  anatomy {\n    bone trunk {
      points = [(0, 0, 1), (0, 0, 0), (0, 0, -1)]
      radius = 0.2
    }\n",
    );
    text += &leg("front_left", 0, 1.0, 1.0, made);
    text += &leg("front_right", 0, -1.0, 1.0, "");
    text += &leg("mid_left", 1, 1.0, 0.5, "");
    text += &leg("mid_right", 1, -1.0, 0.5, "");
    text += &leg("back_left", 2, 1.0, 2.0, "");
    text += &leg("back_right", 2, -1.0, 2.0, "");
    text += extra;
    text + "  }\n}\n"
}

const THINGS: &str = "    bone claw_left {
      parent = front_left.points[2]
      points = [(0, 0, 0), (0.05, -0.1, 0.02)]
      radius = [0.03, 0.01]
      solid = 1
      turns = lock
      hook = (0.2, 0, 0.1)
    }
    plate shield {
      parent = front_left.points[0.5]
      outline = [(0.02, -0.03, 0.05), (-0.02, -0.03, 0.05), (0, 0.03, 0.05)]
      thickness = 0.01
      depth = 1.5
    }
    muscle calf {
      from = front_left.points[0.2]
      from_offset = (0.01, 0, 0.07)
      to = front_left.points[1.5]
      to_offset = (0.01, 0, 0.05)
      thickness = 0.01
      shape = [(0.5, 0.03)]
    }
    muscle hip {
      from = trunk.points[0.25]
      from_offset = (0.1, 0, 0.15)
      to = front_left.points[0.5]
      to_offset = (0, 0, 0.07)
      thickness = 0.02
    }
";

#[test]
fn a_leg_gets_what_was_made_of_another_and_keeps_its_own_size() {
    let mut document = open("legs.flesh", &insect(THINGS));
    let before = document.build();
    let works = document
        .duplicate("front_left", &["mid_left", "back_left"], true)
        .unwrap();
    document.release();
    let after = document.build();
    assert!(after.notices.is_empty(), "{:?}", after.notices);
    let limbs: Vec<_> = works.iter().map(|work| &*work.limbs[0][1]).collect();
    assert_eq!(limbs, ["mid_left", "mid_right", "back_left", "back_right"]);

    // Where the legs are and how thick they are is as before.
    for old in &before.points {
        let new = after.points.iter().find(|new| new.joint == old.joint);
        let new = new.unwrap();
        assert_eq!((new.position, new.radius), (old.position, old.radius));
        let is_done = ["mid", "back"].iter().any(|leg| old.joint.starts_with(leg));
        if is_done && old.joint.ends_with(".1") {
            assert_eq!((new.aspect, new.muscle), (1.5, Some(1.4)), "{}", old.joint);
        }
    }

    // Everything on them is there for each, to scale.
    let body = after.armature.unwrap();
    assert_eq!(body.plates().len(), 5);
    assert_eq!(body.straps().len(), 10);
    let thick = |i: usize| works[i].parts.len();
    assert_eq!([0, 1, 2, 3].map(thick), [4; 4]);
    let claw = |work: usize| {
        let claw = works[work]
            .parts
            .iter()
            .find(|part| part.kind == "bone")
            .unwrap();
        let place = |i: usize| {
            let joint = body.find(&format!("{}.{i}", claw.name)).unwrap();
            body.joint_at_rest(joint).position
        };
        place(1) - place(0)
    };
    let own = Vec3::new(0.05, -0.1, 0.02);
    assert!((claw(0) - 0.5 * own).length() < 1e-3, "{}", claw(0));
    assert!(
        (claw(1) - 0.5 * mirrored(own)).length() < 1e-3,
        "{}",
        claw(1)
    );
    assert!((claw(2) - 2.0 * own).length() < 1e-3, "{}", claw(2));
    assert!(
        (claw(3) - 2.0 * mirrored(own)).length() < 1e-3,
        "{}",
        claw(3)
    );
}

#[test]
fn the_muscle_of_the_hip_holds_on_beside_the_other_leg() {
    let mut document = open("hip.flesh", &insect(THINGS));
    let works = document
        .duplicate("front_left", &["mid_left"], true)
        .unwrap();
    let ends: Vec<_> = works
        .iter()
        .flat_map(|work| &work.parts)
        .flat_map(|part| &part.lines)
        .filter(|[_, text]| text.starts_with("trunk"))
        .map(|[_, text]| &**text)
        .collect();
    assert_eq!(ends, ["trunk.points[1.25]"; 2]);
}

#[test]
fn a_leg_with_more_joints_gets_it_as_far_along() {
    let text = insect(THINGS).replace(
        "    bone claw_left",
        "    bone tail {
      parent = trunk.points[2]
      points = [(0, 0, -0.1), (0, 0, -0.4), (0, 0, -0.7), (0, 0, -1), (0, 0, -1.3)]
      radius = [0.1, 0.09, 0.08, 0.07, 0.06]
    }
    bone claw_left",
    );
    let mut document = open("tail.flesh", &text);
    let works = document.duplicate("front_left", &["tail"], true).unwrap();
    assert_eq!(works.len(), 1);
    let after = document.build();
    let aspects = after.points.iter().filter(|p| p.joint.starts_with("tail."));
    let aspects: Vec<_> = aspects.map(|point| point.aspect).collect();
    assert_eq!(aspects, [1.0, 1.25, 1.5, 1.35, 1.2]);
    let claw = works[0]
        .parts
        .iter()
        .find(|part| part.kind == "bone")
        .unwrap();
    assert_eq!(claw.lines[0], ["parent", "tail.points[4]"]);
}

#[test]
fn a_claw_that_is_there_is_changed_and_not_doubled() {
    let there = "    bone claw_mid_left {
      parent = mid_left.points[2]
      points = [(0, 0, 0), (0.02, -0.08, 0)]
      radius = [0.02, 0.01]
    }\n";
    let text = insect(&(THINGS.to_owned() + there)).replace("claw_left", "claw1_left");
    let text = text.replace("claw_mid_left", "claw2_left");
    let mut document = open("claws.flesh", &text);
    let works = document
        .duplicate("front_left", &["mid_left"], false)
        .unwrap();
    assert_eq!(works[0].limbs[1], ["claw1_left", "claw2_left"]);
    assert!(works[0].parts.iter().all(|part| part.kind != "bone"));
    let after = document.build();
    let claw = after.points.iter().find(|p| p.joint == "claw2_left.1");
    let claw = claw.unwrap();
    assert_eq!((claw.solid, claw.radius), (1.0, 0.01));
}

#[test]
fn a_limb_on_the_other_cannot_be_made_like_it() {
    let mut document = open("nested.flesh", &insect(THINGS));
    let before = document.text();
    assert!(
        document
            .duplicate("front_left", &["claw_left"], true)
            .is_none()
    );
    assert!(
        document
            .duplicate("front_left", &["nothing"], true)
            .is_none()
    );
    assert!(
        document
            .duplicate("front_left", &["front_right"], true)
            .is_none()
    );
    assert_eq!(document.text(), before);
}

#[test]
fn doing_it_again_brings_what_is_new_and_doubles_nothing() {
    let mut document = open("again.flesh", &insect(THINGS));
    document
        .duplicate("front_left", &["mid_left"], true)
        .unwrap();
    document.release();
    let first = document.text();
    let works = document
        .duplicate("front_left", &["mid_left"], true)
        .unwrap();
    document.release();
    assert!(works.iter().all(|work| work.parts.is_empty()));
    assert_eq!(document.text(), first);

    // The calf gets thicker, and so do the copies.
    let calf = document.build().armature.unwrap();
    let calf = calf
        .straps()
        .iter()
        .find(|strap| &*strap.name == "calf")
        .unwrap();
    let mut thicker = calf.clone();
    thicker.thickness *= 2.0;
    assert!(document.set_strap(&thicker));
    document.release();
    document
        .duplicate("front_left", &["mid_left"], true)
        .unwrap();
    let body = document.build().armature.unwrap();
    assert_eq!(body.straps().len(), 6);
    let thick = body
        .straps()
        .iter()
        .filter(|strap| strap.thickness > 0.009 && strap.thickness < 0.011);
    assert_eq!(thick.count(), 2 + 2);
}

/// The insect with its claw and shield on an edit layer.
fn layered(is_hidden: bool) -> String {
    let edit = "\n      edit = edits_1";
    let things = THINGS
        .replace("claw_left {", &format!("claw_left {{{edit}"))
        .replace("shield {", &format!("shield {{{edit}"));
    let layer = format!(
        "creature insect {{\n  sliders {{\n    edits_1 {{\n      layer = true\n      value = 1\n      range = [0, 1]\n      hidden = {is_hidden}\n    }}\n  }}\n"
    );
    insect(&things).replacen("creature insect {\n", &layer, 1)
}

#[test]
fn copies_of_parts_on_a_layer_are_on_it_too_and_hide_with_it() {
    for is_hidden in [false, true] {
        let mut document = open("layered.flesh", &layered(is_hidden));
        let works = document.duplicate("front_left", &["mid_left"], false);
        let works = works.expect("nothing is in the way");
        document.release();
        let new = |kind: &str| {
            let mut parts = works[0].parts.iter();
            &parts.find(|part| part.kind == kind).unwrap().name
        };
        let [claw, shield] = ["bone", "plate"].map(new);
        let has_both = |body: &Armature| {
            let has_shield = body.plates().iter().any(|plate| *plate.name == **shield);
            [body.find(&format!("{claw}.1")).is_some(), has_shield]
        };
        let body = document.build();
        assert!(body.notices.is_empty(), "{:?}", body.notices);
        let whole = body.armature.unwrap();
        assert_eq!(has_both(&whole), [true; 2]);
        let shown = document.shown().unwrap_or(&whole);
        assert_eq!(has_both(shown), [!is_hidden; 2]);
    }
}

fn muscle(document: &Document, joint: &str) -> f32 {
    let body = document.build();
    let point = body.points.iter().find(|point| point.joint == joint);
    point.unwrap().muscle.unwrap_or(1.0)
}

#[test]
fn own_touches_stay_when_a_leg_is_copied_again() {
    let mut document = open("touches.flesh", &insect(THINGS));
    let copy = |document: &mut Document, onto: &str, starts_over: bool| {
        document.duplicate_under("front_left", &[onto], true, starts_over)
    };
    let first = document.text();
    let done = copy(&mut document, "mid_left", false).expect("nothing is in the way");
    assert!(done.is_changed && done.parts.contains("mid_right"));
    assert_eq!(document.copied_limbs(), ["mid_left", "mid_right"]);
    assert_eq!(muscle(&document, "mid_left.1"), 1.4);
    assert_eq!(document.edit_layers().len(), 2);
    assert!(document.layer_in_hand().is_none());
    assert!(document.build().notices.is_empty());
    let steps = document.steps();
    // The same again is nothing new.
    let again = copy(&mut document, "mid_left", false).unwrap();
    assert!(!again.is_changed, "{}", document.text());
    assert_eq!(document.steps(), steps);

    // A touch of its own, without a word about layers.
    assert!(document.set_muscle("mid_left.1", 1.9));
    document.release();
    assert!(document.take_astray().is_none());
    assert!((muscle(&document, "mid_left.1") - 1.9).abs() < 1e-3);
    // Then the first one gets better. That is no touch.
    assert!(document.set_muscle("front_left.1", 1.6));
    document.release();
    copy(&mut document, "mid_left", false).unwrap();
    let both = ["mid_left.1", "mid_right.1"].map(|joint| muscle(&document, joint));
    assert!((both[0] - 2.1).abs() < 2e-3, "{both:?}");
    assert!((both[1] - 1.6).abs() < 2e-3, "{both:?}");

    // Another pair leaves these alone.
    assert!(document.set_muscle("front_left.1", 1.2));
    document.release();
    copy(&mut document, "back_left", false).unwrap();
    assert!((muscle(&document, "back_left.1") - 1.2).abs() < 2e-3);
    assert!((muscle(&document, "mid_left.1") - 2.1).abs() < 2e-3);
    assert_eq!(document.edit_layers().len(), 2);

    copy(&mut document, "mid_left", true).unwrap();
    assert!((muscle(&document, "mid_left.1") - 1.2).abs() < 2e-3);

    // Each was one step.
    for _ in 0..7 {
        assert!(document.undo());
    }
    assert_eq!(document.text(), first);
}

#[test]
fn a_claw_that_the_first_leg_lost_goes_from_the_copy_too() {
    let mut document = open("lost.flesh", &insect(THINGS));
    let copy = |document: &mut Document| {
        document.duplicate_under("front_left", &["mid_left"], false, false)
    };
    let count = |document: &Document| {
        let body = document.build();
        let points = body.points.iter();
        points
            .filter(|p| p.joint.contains("claw") && p.joint.ends_with(".1"))
            .count()
    };
    copy(&mut document).unwrap();
    assert_eq!(count(&document), 2);
    assert!(document.delete("claw_left.0"));
    document.release();
    assert_eq!(count(&document), 1);
    copy(&mut document).unwrap();
    assert_eq!(count(&document), 0);
    let body = document.build();
    assert_eq!(body.armature.unwrap().plates().len(), 2);
    assert!(body.notices.is_empty(), "{:?}", body.notices);
}
