//! Scars and poses have to find their bones again, whatever happened to the
//! creature's file in the meantime.

use flesh_creature::{Called, Carving, Document, MaskLabel, SaveError, Shoot};
use flesh_kernel::{Brush, Field, Pose, Quat, Scar, Vec2, Vec3};
use std::fs;
use std::path::PathBuf;

const SPINE: &str = "points = [(0, 0, 0), (0, 0.4, 0), (0.1, 0.8, 0), (0.1, 1.2, 0.1)]";

fn beast(kind: &str, points: &str, arm: &str) -> String {
    format!(
        "creature beast {{
  anatomy {{
    {kind} spine {{
      {points}
      radius = 0.1
      softness = 0.05
    }}
    {arm}
  }}
}}
"
    )
}

const ARM: &str = "bone arm {
      parent = spine.points[1.5]
      points = [(0, 0, 0), (0.4, 0, 0)]
      radius = 0.05
    }";

fn write(folder: &str, text: &str) -> PathBuf {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("carving")
        .join(folder);
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join("beast.flesh");
    fs::write(&path, text).unwrap();
    path
}

fn posed(document: &Document, turns: &[(String, Quat)]) -> Field {
    let armature = document.build().armature.unwrap();
    let mut pose = Pose::default();
    for (joint, turn) in turns {
        pose.bend(armature.find(joint).unwrap(), *turn);
    }
    armature.compile_posed(&pose).unwrap()
}

/// A scar that runs up the front of the spine, or along the arm.
fn paint(flesh: &Field, from: Vec3, to: Vec3) -> Vec<Scar> {
    let mut scar = Scar::new(0.0065);
    for i in 0..=40 {
        scar.push(flesh, from.lerp(to, i as f32 / 40.0));
    }
    vec![scar]
}

fn trace(document: &Document) -> Vec<Vec<Vec3>> {
    let flesh = posed(document, &document.carving().turns);
    let strokes = document.carving().strokes.iter();
    strokes
        .map(|stroke| {
            let strands = stroke.iter().map(|scar| scar.strand(&flesh));
            strands
                .flat_map(|s| s.points().iter().map(|p| p.position).collect::<Vec<_>>())
                .collect()
        })
        .collect()
}

/// A beast with a scar on its spine and one on its arm, and a turned neck.
fn scarred(folder: &str, kind: &str) -> PathBuf {
    let path = write(folder, &beast(kind, SPINE, ARM));
    let mut document = Document::open(&path).unwrap();
    let flesh = posed(&document, &[]);
    let front = Vec3::Z * 0.12;
    let carving = Carving {
        mirror: false,
        turns: vec![("spine.2".into(), Quat::from_rotation_z(0.6))],
        glides: vec![("arm.0".to_owned(), Vec2::new(0.03, -0.05))],
        strokes: vec![
            paint(
                &flesh,
                Vec3::Y * 0.3 + front,
                Vec3::new(0.1, 1.0, 0.0) + front,
            ),
            paint(&flesh, Vec3::new(0.2, 0.6, 0.05), Vec3::new(0.4, 0.6, 0.05)),
        ],
        ..Carving::default()
    };
    document.save_carving(&carving).unwrap();
    path
}

fn carve(path: &std::path::Path) -> String {
    fs::read_to_string(path.with_extension("carve")).unwrap()
}

#[track_caller]
fn assert_close(a: &[Vec3], b: &[Vec3], by: f32) {
    assert_eq!(a.len(), b.len());
    let worst = a
        .iter()
        .zip(b)
        .map(|(a, b)| a.distance(*b))
        .fold(0.0, f32::max);
    assert!(worst < by, "{worst} apart");
}

#[test]
fn saving_again_changes_nothing() {
    for kind in ["spline", "bone"] {
        let path = scarred(&format!("again-{kind}"), kind);
        let text = carve(&path);
        assert!(text.contains("\nturn spine.2 (0, 0, 34.38)\n"), "{text}");
        assert!(text.contains("\nglide arm.0 0.03 -0.05\n"), "{text}");
        let mut document = Document::open(&path).unwrap();
        assert_eq!(document.carving_notices(), []);
        let carving = document.carving().clone();
        assert_eq!(
            carving.glides,
            [("arm.0".to_owned(), Vec2::new(0.03, -0.05))]
        );
        document.save_carving(&carving).unwrap();
        assert!(carve(&path) == text);
    }
}

#[test]
fn a_point_put_in_between_moves_no_scars() {
    for kind in ["spline", "bone"] {
        let path = scarred(&format!("insert-{kind}"), kind);
        let before = trace(&Document::open(&path).unwrap());
        // Halfway up the neck, below it, and under the feet. The arm has to be told
        // where it is now, or it moves by itself.
        for (points, seat) in [
            (
                "points = [(0, 0, 0), (0, 0.4, 0), (0.1, 0.8, 0), (0.1, 1, 0.05), (0.1, 1.2, 0.1)]",
                "1.5",
            ),
            (
                "points = [(0, 0, 0), (0, 0.2, 0), (0, 0.4, 0), (0.1, 0.8, 0), (0.1, 1.2, 0.1)]",
                "2.5",
            ),
            (
                "points = [(0, -0.4, 0), (0, 0, 0), (0, 0.4, 0), (0.1, 0.8, 0), (0.1, 1.2, 0.1)]",
                "2.5",
            ),
        ] {
            let arm = ARM.replace("1.5", seat);
            fs::write(&path, beast(kind, points, &arm)).unwrap();
            let mut document = Document::open(&path).unwrap();
            assert_eq!(document.carving_notices(), []);
            let after = trace(&document);
            // The curve itself changes a little when it goes through a new point.
            for (a, b) in before.iter().zip(&after) {
                let by = if kind == "bone" { 3e-3 } else { 0.015 };
                assert_close(a, b, by);
            }
            // The new numbers hold from the next save on.
            let carving = document.carving().clone();
            document.save_carving(&carving).unwrap();
            let again = trace(&Document::open(&path).unwrap());
            for (a, b) in after.iter().zip(&again) {
                assert_close(a, b, 5e-4);
            }
            // Back to how it was, which takes a point out.
            fs::write(&path, beast(kind, SPINE, ARM)).unwrap();
            let mut document = Document::open(&path).unwrap();
            for (a, b) in before.iter().zip(&trace(&document)) {
                assert_close(a, b, 2e-3);
            }
            let carving = document.carving().clone();
            document.save_carving(&carving).unwrap();
        }
    }
}

#[test]
fn a_shorter_limb_loses_only_the_scars_on_its_end() {
    let path = scarred("shorter", "bone");
    let short = "points = [(0, 0, 0), (0, 0.4, 0), (0.1, 0.8, 0)]";
    let before = trace(&Document::open(&path).unwrap());
    fs::write(&path, beast("bone", short, ARM)).unwrap();
    let document = Document::open(&path).unwrap();
    assert_eq!(document.carving_notices().len(), 1);
    let after = trace(&document);
    assert_close(&before[1], &after[1], 5e-4);
    assert!(after[0].len() > 15 && after[0].len() < before[0].len());
}

#[test]
fn scars_of_a_missing_limb_wait_for_it() {
    let path = scarred("missing", "bone");
    let whole = carve(&path);
    let before = trace(&Document::open(&path).unwrap());
    fs::write(&path, beast("bone", SPINE, "")).unwrap();
    let mut document = Document::open(&path).unwrap();
    assert_eq!(document.carving().strokes.len(), 1);
    let carving = document.carving().clone();
    document.save_carving(&carving).unwrap();
    assert!(carve(&path) == whole);

    fs::write(&path, beast("bone", SPINE, ARM)).unwrap();
    let after = trace(&Document::open(&path).unwrap());
    assert_close(&before[1], &after[1], 5e-4);
}

#[test]
fn a_new_limb_does_not_take_the_scars_of_one_that_is_gone() {
    let limb = ARM.replace("bone arm", "bone limb");
    let path = write("reuse", &beast("bone", SPINE, &limb));
    let mut document = Document::open(&path).unwrap();
    let flesh = posed(&document, &[]);
    let scar = paint(&flesh, Vec3::new(0.2, 0.6, 0.05), Vec3::new(0.4, 0.6, 0.05));
    let carving = Carving {
        strokes: vec![scar],
        ..Carving::default()
    };
    document.save_carving(&carving).unwrap();
    fs::write(&path, beast("bone", SPINE, "")).unwrap();
    let mut document = Document::open(&path).unwrap();
    let grown = document.grow(&Shoot {
        from: "spine.1",
        toward: None,
        extend: false,
        base: Vec3::Y * 0.4,
        tip: Vec3::new(-0.4, 0.4, 0.0),
        radii: [0.05, 0.04],
        softness: 0.03,
        called: Called::Alone,
    });
    assert_eq!(grown.as_deref(), Some("limb2.1"));
}

#[test]
fn an_open_jaw_is_kept_until_its_head_is_back() {
    let head = "head face {\n parent = arm.points[1]\n mouth_open = 0.1\n }";
    let whole = beast("bone", SPINE, &format!("{ARM}\n{head}"));
    let path = write("jaw", &whole);
    let mut document = Document::open(&path).unwrap();
    assert!(document.build().armature.unwrap().opens("face"));
    let openings = vec![("face".to_owned(), 0.75)];
    let carving = Carving {
        openings: openings.clone(),
        ..Carving::default()
    };
    document.save_carving(&carving).unwrap();
    assert!(carve(&path).contains("open face 0.75\n"));
    fs::write(&path, beast("bone", SPINE, ARM)).unwrap();
    let mut document = Document::open(&path).unwrap();
    assert!(document.carving().openings.is_empty());
    document.save_carving(&Carving::default()).unwrap();
    fs::write(&path, whole).unwrap();
    let document = Document::open(&path).unwrap();
    assert_eq!(document.carving().openings, openings);
}

#[test]
fn what_makes_no_sense_is_kept() {
    let path = scarred("nonsense", "bone");
    let file = path.with_extension("carve");
    let odd = "// my favorite scar\nglow spine.1 7\n";
    fs::write(&file, carve(&path) + odd + "scar -3\n  spine.1 nan 0 0\n").unwrap();
    let mut document = Document::open(&path).unwrap();
    let notices = document.carving_notices();
    assert_eq!(notices.len(), 3, "{notices:?}");
    assert_eq!(document.carving().strokes.len(), 2);
    let carving = document.carving().clone();
    document.save_carving(&carving).unwrap();
    assert!(carve(&path).contains(odd));

    // Another program's work is not overwritten.
    fs::write(&file, "// all gone\n").unwrap();
    let saved = document.save_carving(&Carving::default());
    assert!(matches!(saved, Err(SaveError::ChangedOnDisk(p)) if p == file));
    assert_eq!(carve(&path), "// all gone\n");
}

/// Masks keep their order, their names and whether they are exported, also without paint.
/// Their strokes know what they are for.
#[test]
fn masks_come_back_with_their_paint() {
    let path = write("masks", &beast("bone", SPINE, ""));
    let mut document = Document::open(&path).unwrap();
    let flesh = posed(&document, &[]);
    let masks: Vec<_> = [("mist-leak", true), ("Glow_2", false), ("empty", true)]
        .map(|(name, exports)| MaskLabel {
            name: name.into(),
            exports,
        })
        .into();
    let mut strokes = Vec::new();
    for (mask, strength) in [(1, 0.75), (0, 1.0), (1, -0.5)] {
        let mut scar = Scar::painting(masks[mask].name.clone(), 0.03, strength);
        for i in 0..20 {
            scar.push(&flesh, Vec3::new(0.0, 0.2 + 0.02 * i as f32, 0.1));
        }
        strokes.push(vec![scar]);
    }
    document
        .save_carving(&Carving {
            strokes: strokes.clone(),
            masks: masks.clone(),
            ..Carving::default()
        })
        .unwrap();
    let text = carve(&path);
    assert!(text.contains("\nmask Glow_2 kept\n"), "{text}");

    let mut again = Document::open(&path).unwrap();
    assert_eq!(again.carving().masks, masks);
    let kinds = |strokes: &[Vec<Scar>]| -> Vec<_> {
        let scars = strokes.iter().flatten();
        scars
            .map(|scar| (scar.brush(), scar.mask().cloned(), scar.width()))
            .collect()
    };
    assert_eq!(kinds(&again.carving().strokes), kinds(&strokes));
    let same = again.carving().clone();
    again.save_carving(&same).unwrap();
    assert_eq!(carve(&path), text);
}

#[test]
fn a_forced_pose_is_kept_line_by_line() {
    let path = write("forced", &beast("bone", SPINE, ARM));
    let mut document = Document::open(&path).unwrap();
    let carving = Carving {
        stretches: vec![("spine.1".to_owned(), 1.35)],
        broken: vec!["spine.1".to_owned()],
        pins: vec!["arm.1".to_owned()],
        shift: Vec3::new(0.0, -0.12, 0.05),
        ..Carving::default()
    };
    document.save_carving(&carving).unwrap();
    let text = carve(&path);
    for line in [
        "stretch spine.1 1.35",
        "broken spine.1",
        "pin arm.1",
        "shift (0, -0.12, 0.05)",
    ] {
        assert!(text.lines().any(|other| other == line), "{line}: {text}");
    }
    let document = Document::open(&path).unwrap();
    let read = document.carving();
    assert_eq!(read.stretches, carving.stretches);
    assert_eq!(read.broken, carving.broken);
    assert_eq!(read.pins, carving.pins);
    assert_eq!(read.shift, carving.shift);
    // The arm comes back with its pin.
    fs::write(&path, beast("bone", SPINE, "")).unwrap();
    let mut document = Document::open(&path).unwrap();
    assert!(document.carving().pins.is_empty());
    document.save_carving(&Carving::default()).unwrap();
    fs::write(&path, beast("bone", SPINE, ARM)).unwrap();
    let document = Document::open(&path).unwrap();
    assert_eq!(document.carving().pins, carving.pins);
}

#[test]
fn strokes_stay_with_their_slider() {
    let path = scarred("on-slider", "bone");
    let mut document = Document::open(&path).unwrap();
    let mut strokes: Vec<Vec<Scar>> = document.carving().strokes.clone();
    let count = strokes.len();
    let points = strokes[0][0].points().to_vec();
    let of = |scar: Scar| scar.with_points(points.clone());
    // Two stretches of one stroke, and paint on a mask that is called like the word itself.
    strokes.push(vec![of(Scar::sculpting(Brush::Clay, 0.02, 0.5)); 2]);
    strokes.push(vec![of(Scar::painting("slider".into(), 0.02, 1.0))]);
    for scar in strokes.iter_mut().skip(count).flatten() {
        *scar = scar.on_slider(Some("scabs".into()));
    }
    let mut carving = document.carving().clone();
    carving.masks.push(MaskLabel {
        name: "slider".into(),
        exports: true,
    });
    carving.strokes = strokes;
    document.save_carving(&carving).unwrap();
    let text = carve(&path);
    assert!(text.contains("\nclay 0.02 0.5 slider scabs\n"), "{text}");
    assert!(
        text.contains("\npaint slider 0.02 1 slider scabs\n"),
        "{text}"
    );

    let again = Document::open(&path).unwrap();
    assert!(again.carving_notices().is_empty());
    let read = &again.carving().strokes;
    assert!(
        read[..count]
            .iter()
            .flatten()
            .all(|scar| scar.slider().is_none())
    );
    let mut on = read[count..].iter().flatten();
    assert!(
        on.clone().count() == 3 && on.all(|scar| scar.slider().is_some_and(|s| &**s == "scabs"))
    );
    assert_eq!(read[count].len(), 2);
}
