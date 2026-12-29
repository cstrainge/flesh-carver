//! Numbers that do not creep. What the sliders and edit layers do is taken out of the numbers
//! of a creature when it is saved and put back in when it is opened, and that must never leave
//! a trace, however often it happens.
//!
//! `FLESH_STEADY` names another creature to try, besides the sample arm.

use std::fs;
use std::path::{Path, PathBuf};

use flesh_creature::{Carving, Document};
use flesh_kernel::{Quat, Vec3};

const ROUNDS: usize = 100;

/// The creatures to try, each in a folder of its own.
fn creatures(test: &str) -> Vec<PathBuf> {
    let arm = Path::new(env!("CARGO_MANIFEST_DIR")).join("../flesh-viewport/samples/arm.flesh");
    let other = std::env::var_os("FLESH_STEADY").map(PathBuf::from);
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("steady")
        .join(test);
    fs::create_dir_all(&folder).unwrap();
    let copy = |from: PathBuf| {
        let to = folder.join(from.file_name().unwrap());
        fs::write(&to, with_odd_sliders(&from)).unwrap();
        to
    };
    std::iter::once(arm).chain(other).map(copy).collect()
}

/// Limbs with a few points of their own, by name.
fn limbs(document: &Document) -> Vec<String> {
    let points = &document.body().points;
    let limbs = points.iter().filter_map(|p| p.joint.strip_suffix(".2"));
    let limbs: Vec<_> = limbs.map(str::to_owned).take(4).collect();
    assert_eq!(limbs.len(), 4);
    limbs
}

/// The creature with sliders and edit layers that are at odd places and share limbs.
fn with_odd_sliders(path: &Path) -> String {
    let text = fs::read_to_string(path).unwrap();
    let [a, b, c, d] = limbs(&Document::open(path).unwrap()).try_into().unwrap();
    let sliders = format!(
        "  sliders {{
    odd {{
      value = 0.37
      {a}.radius *= 1.37
      {b}.stretch *= [1.1, 1.3]
      {c}.turn += [(0, 0, 0), (0, 0, 11deg)]
    }}
    under {{
      value = -0.83
      {a}.turn += [(0, 0, 0), (7deg, 0, 13deg)]
      {b}.radius *= [1.21, 0.9]
      {d}.radius += 0.0013
    }}
    faint {{
      value = 0.0001
      {a}.radius *= 0.7
      {d}.stretch *= 1.9
    }}
    edits_1 {{
      layer = true
      value = 0.37
      range = [0, 1]
      {a}.turn += [(0, 0, 0), (0, 17deg, 0)]
      {a}.radius *= [0.9, 1.13, 1.07]
      {c}.stretch *= 1.17
    }}
    edits_2 {{
      layer = true
      hidden = true
      value = 0.91
      range = [0, 1]
      {b}.radius *= 3
    }}
  }}
"
    );
    // At the end of the creature, which comes before its strokes.
    let end = text.find("\n}").unwrap() + 1;
    format!("{}\n{sliders}{}", &text[..end], &text[end..])
}

/// A pose at odd angles, and strokes that belong to a slider and to a layer.
fn odd_carving(document: &Document) -> Carving {
    let mut carving = document.carving().clone();
    for (i, limb) in limbs(document).iter().enumerate() {
        let axis = Vec3::new(0.3, 1.0, -0.7 * i as f32).normalize();
        let turn = Quat::from_axis_angle(axis, 0.1234567 * (i + 1) as f32);
        let joint = format!("{limb}.1");
        carving.turns.retain(|(name, _)| *name != joint);
        carving.turns.push((joint, turn));
    }
    carving.shift = Vec3::new(0.012_345_67, -1.0 / 3.0, 1e-5);
    let strokes = carving.strokes.iter_mut().filter(|s| !s.is_empty());
    for (stroke, slider) in strokes.zip(["odd", "edits_1", "under"]) {
        for scar in stroke {
            *scar = scar.on_slider(Some(slider.into()));
        }
    }
    carving
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

/// Opens a creature, does something to it, and saves it with its pose and strokes.
fn visit(path: &Path, edit: impl FnOnce(&mut Document)) {
    let mut document = Document::open(path).unwrap();
    edit(&mut document);
    let carving = document.carving().clone();
    document.save_carving(&carving).unwrap();
}

/// Saves it once with everything in it.
fn first_save(path: &Path) -> String {
    let mut document = Document::open(path).unwrap();
    assert_eq!(document.body().notices, []);
    let carving = odd_carving(&document);
    document.save_carving(&carving).unwrap();
    read(path)
}

/// The lines that are not the same.
fn changes(before: &str, now: &str) -> Vec<String> {
    assert_eq!(before.lines().count(), now.lines().count());
    let lines = before.lines().zip(now.lines()).filter(|(a, b)| a != b);
    lines.map(|(a, b)| format!("{a} -> {b}")).collect()
}

#[test]
fn saving_and_opening_again_changes_nothing() {
    for path in creatures("untouched") {
        let source = read(&path);
        let first = first_save(&path);
        // The numbers of the creature itself are as they were from the start.
        let body = |text: &str| text.split("\ncarving").next().unwrap().to_owned();
        assert!(
            body(&source) == body(&first),
            "{:?}",
            changes(&body(&source), &body(&first))
        );
        for round in 0..ROUNDS {
            visit(&path, |_| ());
            let now = read(&path);
            assert!(now == first, "{round}: {:?}", changes(&first, &now));
        }
    }
}

#[test]
fn a_slider_that_goes_away_and_back_leaves_no_trace() {
    for path in creatures("sliders") {
        let first = first_save(&path);
        let places = [
            ("odd", 0.37),
            ("under", -0.83),
            ("faint", 0.0001),
            ("edits_1", 0.37),
        ];
        for round in 0..ROUNDS {
            let (name, home) = places[round % places.len()];
            let away = [1.0, -1.0, 0.0, 0.123, 0.4][round % 5];
            let away = if name.starts_with("edits") {
                f64::abs(away)
            } else {
                away
            };
            // Every other time it is saved and closed in between.
            let is_split = round % 2 == 0;
            visit(&path, |document| {
                assert!(document.tune_sliders(&[(name.to_owned(), away)]));
                document.release();
                if !is_split {
                    assert!(document.tune_sliders(&[(name.to_owned(), home)]));
                    document.release();
                }
            });
            if is_split {
                let away = changes(&first, &read(&path));
                // The strokes know where the limbs were that they are on.
                let is_right =
                    |line: &String| line.contains("value =") || line.starts_with("  bone ");
                assert!(away.iter().all(is_right), "{away:?}");
                visit(&path, |document| assert!(document.set_slider(name, home)));
            }
            let now = read(&path);
            assert!(now == first, "{round} {name}: {:?}", changes(&first, &now));
        }
    }
}

/// The same size is set again and again on a limb that three sliders and a layer work on, on
/// the plain creature and on that layer.
#[test]
fn a_size_that_is_set_stays_as_it_was_set() {
    let sizes = [0.0225, 0.0371];
    again_and_again(
        "sizes",
        |document, joint, _, round| {
            assert!(document.set_radius(joint, sizes[round % 2]));
        },
        |document, joint, _, round| {
            let points = &document.body().points;
            let now = points.iter().find(|p| p.joint == joint).unwrap().radius;
            let to = sizes[round % 2];
            assert!((now - to).abs() < 2e-7, "{round}: {now} and not {to}");
        },
    );
}

/// The same with a joint that is dragged to and fro.
#[test]
fn a_joint_that_goes_to_and_fro_does_not_wander() {
    let to = |home: Vec3, round: usize| {
        home + [Vec3::ZERO, Vec3::new(0.0123, 0.0045, -0.0067)][round % 2]
    };
    again_and_again(
        "joints",
        |document, joint, home, round| {
            assert!(document.drag(joint, to(home, round), false));
        },
        |document, joint, home, round| {
            let points = &document.body().points;
            let now = points.iter().find(|p| p.joint == joint).unwrap().position;
            let off = now.distance(to(home, round));
            assert!(off < 2e-4, "{round}: {off} away");
        },
    );
}

/// Goes back and forth between two states of a joint, saving and opening each time. The file
/// has to be the same each time that it is in the same state.
fn again_and_again(
    test: &str,
    edit: impl Fn(&mut Document, &str, Vec3, usize),
    check: impl Fn(&Document, &str, Vec3, usize),
) {
    for layer in [None, Some("edits_1")] {
        for path in creatures(&format!("{test}-{}", layer.unwrap_or("plain"))) {
            first_save(&path);
            let document = Document::open(&path).unwrap();
            let joint = format!("{}.1", limbs(&document)[0]);
            let points = &document.body().points;
            let home = points.iter().find(|p| p.joint == joint).unwrap().position;
            let mut texts: [Option<String>; 2] = [None, None];
            for round in 0..ROUNDS {
                visit(&path, |document| {
                    assert!(document.pick_layer(layer));
                    edit(document, &joint, home, round);
                    document.release();
                    assert_eq!(document.take_astray(), None);
                    check(document, &joint, home, round);
                });
                check(&Document::open(&path).unwrap(), &joint, home, round);
                let now = read(&path);
                // It may take one time there and back until the numbers are round.
                if round < 2 {
                    continue;
                }
                let before = texts[round % 2].get_or_insert_with(|| now.clone());
                let changes = changes(before, &now);
                // The last digit of a layer's own angle may flicker, because it is worked out
                // anew. That never adds up: how the creature looks is checked above.
                let is_right =
                    |line: &String| layer.is_some() && line.matches(".turn +=").count() == 2;
                assert!(
                    changes.iter().all(is_right),
                    "{layer:?} {round}: {changes:?}"
                );
            }
        }
    }
}

/// With sliders on a limb, what is rounded off must not add up from drag to drag.
#[test]
fn many_drags_do_not_push_other_joints_along() {
    for path in creatures("creep") {
        first_save(&path);
        let mut document = Document::open(&path).unwrap();
        let joint = format!("{}.1", limbs(&document)[0]);
        let places = |document: &Document| -> Vec<(String, Vec3)> {
            let points = document.body().points.iter();
            points.map(|p| (p.joint.clone(), p.position)).collect()
        };
        let there_and_back = |document: &mut Document, home: Vec3, i: usize| {
            let by = Vec3::new(0.0123, 0.0045, -0.0067) * (1 + i % 4) as f32;
            for to in [home + by, home] {
                assert!(document.drag(&joint, to, false));
                document.release();
            }
        };
        let home = places(&document)
            .into_iter()
            .find(|p| p.0 == joint)
            .unwrap()
            .1;
        // A drag ends on a tenth of a millimeter, and the first one brings the joint there.
        there_and_back(&mut document, home, 0);
        let first = places(&document);
        for i in 0..50 {
            there_and_back(&mut document, home, i);
        }
        assert!(places(&document) == first);
    }
}
