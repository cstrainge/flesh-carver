//! Scars and poses have to find their bones again, whatever happened to the
//! creature's file in the meantime.

use flesh_creature::{Called, Carving, Document, Draft, LoadError, MaskLabel, SaveError, Shoot};
use flesh_kernel::{
    Brush, Clay, Field, Finish, Gash, Move, PaintBlend, Places, Pose, Quat, Quill, Recipe, Scar,
    Spread, Stance, Tip, Vec2, Vec3, Within,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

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

/// The block at the end of the file, without the indentation in front of its lines.
fn carve(path: &Path) -> String {
    let text = fs::read_to_string(path).unwrap();
    let (_, block) = text.split_once("\ncarving {").unwrap();
    block.replace("\n  ", "\n")
}

/// Edits the creature by hand, above its scars.
fn reshape(path: &Path, creature: &str) {
    let text = fs::read_to_string(path).unwrap();
    let (_, block) = text.split_once("\ncarving {").unwrap();
    fs::write(path, format!("{creature}\ncarving {{{block}")).unwrap();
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
            reshape(&path, &beast(kind, points, &arm));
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
            reshape(&path, &beast(kind, SPINE, ARM));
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
    reshape(&path, &beast("bone", short, ARM));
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
    reshape(&path, &beast("bone", SPINE, ""));
    let mut document = Document::open(&path).unwrap();
    assert_eq!(document.carving().strokes.len(), 1);
    let carving = document.carving().clone();
    document.save_carving(&carving).unwrap();
    assert!(carve(&path) == whole);

    reshape(&path, &beast("bone", SPINE, ARM));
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
    reshape(&path, &beast("bone", SPINE, ""));
    let mut document = Document::open(&path).unwrap();
    let grown = document.grow(&Shoot {
        from: "spine.1",
        toward: None,
        extend: false,
        base: Vec3::Y * 0.4,
        through: &[],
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
    reshape(&path, &beast("bone", SPINE, ARM));
    let mut document = Document::open(&path).unwrap();
    assert!(document.carving().openings.is_empty());
    document.save_carving(&Carving::default()).unwrap();
    reshape(&path, &whole);
    let document = Document::open(&path).unwrap();
    assert_eq!(document.carving().openings, openings);
}

/// Masks keep their order, their names and whether they are exported, also without paint.
/// Their strokes know what they are for.
#[test]
fn masks_come_back_with_their_paint() {
    let path = write("masks", &beast("bone", SPINE, ""));
    let mut document = Document::open(&path).unwrap();
    let flesh = posed(&document, &[]);
    let grimy = Finish {
        metal: 5,
        wears: 40,
        raised: -30,
        light: 45,
        keeps_shine: true,
        spread: Spread {
            contrast: 80,
            ..Spread::default()
        },
        places: Places {
            seams: 10,
            folds: 80,
            patchy: 25,
            ..Places::default()
        },
        ..Finish::SCAR
    };
    let masks: Vec<_> = [("mist-leak", true), ("Glow_2", false), ("empty", true)]
        .map(|(name, exports)| MaskLabel {
            exports,
            strength: if name == "Glow_2" { 35 } else { 100 },
            blend: if name == "Glow_2" {
                PaintBlend::SoftLight
            } else {
                PaintBlend::Normal
            },
            clings: name == "Glow_2",
            is_hidden: name != "mist-leak",
            is_locked: name == "Glow_2",
            finish: match name {
                "empty" => None,
                "mist-leak" => Some(grimy),
                _ => Some(Finish::SCAR),
            },
            ..MaskLabel::new(name)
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
    assert!(
        text.contains(
            "\nmask Glow_2 kept hidden locked strength 0.35 blend softlight clings look #955F57 0.64 0\n"
        ),
        "{text}"
    );
    let line = "\nmask mist-leak look #955F57 0.64 0 metal 0.05 wears 0.4 folds 0.8 seams 0.1 patchy 0.25 contrast 0.8 raised -0.3 light 0.45 shineless\n";
    assert!(text.contains(line), "{text}");
    assert!(text.contains("\nmask empty hidden\n"), "{text}");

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
    reshape(&path, &beast("bone", SPINE, ""));
    let mut document = Document::open(&path).unwrap();
    assert!(document.carving().pins.is_empty());
    document.save_carving(&Carving::default()).unwrap();
    reshape(&path, &beast("bone", SPINE, ARM));
    let document = Document::open(&path).unwrap();
    assert_eq!(document.carving().pins, carving.pins);
}

#[test]
fn hair_comes_back_as_it_was() {
    let path = write("hair", &beast("bone", SPINE, ARM));
    let mut document = Document::open(&path).unwrap();
    let flesh = posed(&document, &[]);
    let root = flesh.raycast(Vec3::new(0.3, 0.6, 1.0), -Vec3::Z).unwrap();
    let run = [
        root,
        root + Vec3::Z * 0.1,
        root + Vec3::new(0.02, -0.1, 0.15),
    ];
    let lock = Scar::lock(0.012, 0.75, &flesh, &run).unwrap();
    let carving = Carving {
        strokes: vec![vec![lock.clone(), lock], paint(&flesh, root, root)],
        ..Carving::default()
    };
    document.save_carving(&carving).unwrap();
    let text = carve(&path);
    assert!(text.contains("\nhair 0.012 0.75\n"), "{text}");
    save_again(&path);
    assert_eq!(carve(&path), text);
    let document = Document::open(&path).unwrap();
    assert_eq!(document.carving_notices(), []);
    let locks = &document.carving().strokes[0];
    assert_eq!(locks.len(), 2);
    for lock in locks {
        assert_close(&lock.run(&flesh), &run, 1e-3);
    }
}

#[test]
fn feathers_come_back_as_they_were() {
    let path = write("feathers", &beast("bone", SPINE, ARM));
    let mut document = Document::open(&path).unwrap();
    let flesh = posed(&document, &[]);
    let root = |x: f32| flesh.raycast(Vec3::new(x, 0.6, 1.0), -Vec3::Z).unwrap();
    let line = [0.2, 0.25, 0.3, 0.35].map(root);
    let ends = [Vec3::new(0.0, -0.3, 0.0), Vec3::new(0.2, -0.2, 0.05)];
    let ends = ends.map(|way| Quill { way, flat: Vec3::Z });
    let row = Scar::feathers(0.012, 0.75, 7, &flesh, &line, ends).unwrap();
    let before = row.plumes(&flesh);
    let carving = Carving {
        strokes: vec![vec![row.clone(), row], paint(&flesh, line[0], line[1])],
        ..Carving::default()
    };
    document.save_carving(&carving).unwrap();
    let text = carve(&path);
    assert!(text.contains("\nfeathers 0.012 0.75\n"), "{text}");
    save_again(&path);
    assert_eq!(carve(&path), text);
    let document = Document::open(&path).unwrap();
    assert_eq!(document.carving_notices(), []);
    let rows = &document.carving().strokes[0];
    assert_eq!(rows.len(), 2);
    for row in rows {
        let after = row.plumes(&flesh);
        assert_eq!(after.len(), 7);
        for (a, b) in before.iter().zip(&after) {
            assert!(a.root.distance(b.root) < 1e-3);
            assert!(a.quill.way.distance(b.quill.way) < 1e-3);
        }
    }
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
    carving.masks.push(MaskLabel::new("slider"));
    carving.strokes = strokes;
    document.save_carving(&carving).unwrap();
    let text = carve(&path);
    assert!(
        text.contains("\nclay 0.02 0.5 eases slider scabs\n"),
        "{text}"
    );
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

#[test]
fn cuts_and_what_they_show_are_kept() {
    let path = scarred("cuts", "bone");
    let mut document = Document::open(&path).unwrap();
    let mut carving = document.carving().clone();
    let count = carving.strokes.len();
    let points = carving.strokes[0][0].points().to_vec();
    let of = |scar: Scar| scar.with_points(points.clone()).with_cut(true);
    let slit = of(Scar::sculpting(Brush::Clay, 0.02, -0.5));
    carving
        .strokes
        .push(vec![slit.with_taper(true), slit.clone()]);
    let charred = Gash {
        ragged: 40,
        burnt: 100,
        ..Gash::default()
    };
    carving.strokes.push(vec![slit.with_gash(charred)]);
    let bare = slit.with_gash(charred).with_stop(true);
    let whole = bare.with_cut(false);
    let scabby = bare.on_slider(Some("scabs".into()));
    carving.strokes.extend([vec![bare, whole], vec![scabby]]);
    carving
        .strokes
        .push(vec![slit.on_slider(Some("scabs".into()))]);
    let splat = Tip {
        seed: 4711,
        is_flipped: true,
        ..Tip::presets()[8].2
    };
    let of = |mask: &str| Scar::painting(mask.into(), 0.02, 1.0).with_points(points.clone());
    // One whose name looks like the start of that.
    carving.masks.push(MaskLabel::new("tip"));
    carving
        .strokes
        .push(vec![of("tip").with_tip(splat), of("tip")]);
    carving.masks.push(MaskLabel {
        exports: false,
        finish: Some(Finish::SCAR),
        inside: Some(Within::Depth(0.0125)),
        ..MaskLabel::new("fat")
    });
    carving.masks.push(MaskLabel {
        inside: Some(Within::Bones),
        ..MaskLabel::new("skull")
    });
    document.save_carving(&carving).unwrap();
    let text = carve(&path);
    for line in [
        "clay 0.02 -0.5 eases tapers cuts",
        "lift 0.02 -0.5 eases cuts",
        "paint tip 0.02 1 tip splatter hard 0.9 apart 0.75 turned 1 sized 0.6 strewn 0.9 fading 0.2 seed 4711 flipped",
        "lift 0.02 1",
        "clay 0.02 -0.5 eases cuts ragged 0.4 burnt 1",
        "clay 0.02 -0.5 eases cuts slider scabs",
        "clay 0.02 -0.5 eases cuts ragged 0.4 burnt 1 stops",
        "lift 0.02 -0.5 eases stops",
        "clay 0.02 -0.5 eases cuts ragged 0.4 burnt 1 stops slider scabs",
        "mask fat kept inside 0.0125 look #955F57 0.64 0",
        "mask skull inside bones",
    ] {
        assert!(text.contains(&format!("\n{line}\n")), "{line}: {text}");
    }
    let again = Document::open(&path).unwrap();
    assert!(again.carving_notices().is_empty());
    assert_eq!(again.carving().masks, carving.masks);
    let read = &again.carving().strokes;
    assert!(read[..count].iter().flatten().all(|scar| !scar.cuts()));
    let paint = &read[read.len() - 1];
    assert_eq!([paint[0].tip(), paint[1].tip()], [splat, Tip::default()]);
    let cut = read[count..read.len() - 1].iter().flatten();
    assert!(cut.clone().count() == 7 && cut.clone().filter(|scar| scar.cuts()).count() == 6);
    assert_eq!(cut.clone().filter(|scar| scar.tapers()).count(), 1);
    assert_eq!(cut.clone().filter(|scar| scar.stops()).count(), 3);
    // How a cut looks is only kept where there is one.
    assert_eq!(cut.filter(|scar| scar.gash() == charred).count(), 3);
}

#[test]
fn strokes_remember_how_thick_their_limb_was() {
    let path = scarred("girth", "bone");
    let mut document = Document::open(&path).unwrap();
    let mut carving = document.carving().clone();
    let count = carving.strokes.len();
    let points = carving.strokes[0][0].points().to_vec();
    let of = |scar: Scar| scar.with_points(points.clone()).with_girth(Some(0.04));
    carving
        .strokes
        .push(vec![of(Scar::sculpting(Brush::Clay, 0.02, 0.5))]);
    carving.strokes.push(vec![
        of(Scar::sculpting(Brush::Inflate, 0.02, 0.5)).on_slider(Some("scabs".into())),
    ]);
    // One from before limbs were measured.
    carving.strokes.push(vec![
        of(Scar::sculpting(Brush::Clay, 0.03, 0.5)).with_girth(None),
    ]);
    document.save_carving(&carving).unwrap();
    let text = carve(&path);
    assert!(text.contains("\nclay 0.02 0.5 0.04 eases\n"), "{text}");
    assert!(
        text.contains(" 0.02 0.5 0.04 eases slider scabs\n"),
        "{text}"
    );
    assert!(text.contains("\nclay 0.03 0.5 eases\n"), "{text}");

    let again = Document::open(&path).unwrap();
    assert!(again.carving_notices().is_empty());
    let read = &again.carving().strokes[count..];
    let girths: Vec<_> = read.iter().map(|stroke| stroke[0].girth()).collect();
    assert_eq!(girths, [Some(0.04), Some(0.04), None]);
    assert!(read[1][0].slider().is_some_and(|s| &**s == "scabs"));
}

/// Saves the creature with its scars and its pose as they are.
fn save_again(path: &Path) {
    let mut document = Document::open(path).unwrap();
    let carving = document.carving().clone();
    document.save_carving(&carving).unwrap();
}

const BY_HAND: &str = "// The beast from the pit.
creature beast {
\tanatomy {
\t\tbone spine { // its back
\t\t\tpoints = [(0, 0, 0), (0, 0.4, 0), (0.1, 0.8, 0), (0.1, 1.2, 0.1)]
\t\t\tradius = 0.1
\t\t}
\t}
}


carving {   // all by hand
\tbone spine (0, 0, 0)  (0, 0.4, 0) (0.1, 0.8, 0) (0.1, 1.2, 0.1)

\t// He looks left.
\tturn   spine.2 (0,  0, 34.38)   // not too far
\tmask glow

\tglow spine.1 7

\t// from the fight with the
\t// other beast
\tclay 0.02  0.5
\t\tspine.1 0.5 0 0
\t\t// the deep end
\t\tspine.1 0.6 0 0

\tclay 0.03 0.5
    spine.2 0.5 10 0 // odd spaces
\tcly 0.03 0.5
\t\tspine.2 0.1 10 0
\tlift 0.03 0.5
\t\tspine.2 0.2 10 0
\tcrease 0.01 0.25
\t\tspine.3 0.5 10 0
\t\tspine.3 0.5 1O 0
\t// The end.
}
";

#[test]
fn what_someone_wrote_stays_as_they_wrote_it() {
    let path = write("by-hand", BY_HAND);
    let read = || fs::read_to_string(&path).unwrap();
    let mut document = Document::open(&path).unwrap();
    let notices: Vec<_> = document.carving_notices().iter().collect();
    let lines: Vec<_> = notices.iter().map(|n| n.position.line).collect();
    assert_eq!(lines, [19, 30, 36], "{notices:?}");
    let opened = document.carving().clone();
    assert_eq!(opened.turns.len(), 1);
    let points: Vec<_> = opened.strokes.iter().map(|s| s[0].points().len()).collect();
    assert_eq!(
        points,
        [2, 1, 1],
        "no stroke takes the points of a broken one"
    );
    document.save_carving(&opened).unwrap();
    assert_eq!(read(), BY_HAND);
    let same = document.contents(&opened);

    // Only what is different is written anew, in the same style.
    let mut carving = opened.clone();
    carving.turns[0].1 = Quat::from_rotation_z(0.5);
    carving.pins = vec!["spine.1".into()];
    let bent = &mut carving.strokes[0][0];
    *bent = Scar::sculpting(bent.brush().unwrap().0, 0.02, 0.75).with_points(bent.points().into());
    let points = carving.strokes[2][0].points().to_vec();
    carving.strokes.push(vec![
        Scar::new(0.01).with_points([points.clone(), points].concat()),
    ]);
    document.save_carving(&carving).unwrap();
    let scar = "\tscar 0.01\n\t\tspine.3 0.5 10 0\n\t\tspine.3 0.5 10 0\n";
    let changed = BY_HAND
        .replace(
            "\tturn   spine.2 (0,  0, 34.38)   // not too far\n",
            "\tturn spine.2 (0, 0, 28.65) // not too far\n\tpin spine.1\n",
        )
        .replace("\tclay 0.02  0.5\n", "\tclay 0.02 0.75 eases\n")
        .replace(
            "\t\t// the deep end\n\t\tspine.1 0.6 0 0\n",
            "\t\tspine.1 0.6 0 0\n\t\t// the deep end\n",
        )
        .replace("1O 0\n", &format!("1O 0\n{scar}"));
    assert_eq!(read(), changed);

    // What goes takes its own comment along and no other. Bringing it back brings that too.
    let mut carving = opened.clone();
    carving.strokes.remove(0);
    carving.turns.clear();
    document.save_carving(&carving).unwrap();
    let text = read();
    assert!(!text.contains("fight") && !text.contains("looks left"));
    assert!(text.contains("glow spine.1 7") && text.contains("// The end."));
    assert!(text.contains("\tclay 0.03 0.5\n    spine.2 0.5 10 0 // odd spaces\n"));
    assert_eq!(document.contents(&opened), same);
    document.save_carving(&opened).unwrap();
    assert_eq!(read(), BY_HAND);
}

#[test]
fn a_block_can_be_written_in_many_ways() {
    let creature = beast("bone", SPINE, "");
    let stroke = "clay 0.02 0.5\nspine.1 0.5 0 0\nspine.1 0.6 0 0\n";
    let block = format!("carving {{\nmirror on\n{stroke}}}\n");
    let windows = format!("{creature}\n{block}").replace('\n', "\r\n");
    let other = "trait other { }\n";
    for (i, text) in [
        format!("{creature}{block}"),
        format!("{block}{creature}{other}"),
        format!("{creature}\n{block}\n{other}"),
        format!("{creature}carving{{\nmirror on\n}}\ncarving {{\n{stroke}}}"),
        format!("{creature}\n  carving  {{\n        mirror   on\n  {stroke}  }}"),
        windows,
    ]
    .iter()
    .enumerate()
    {
        let path = write(&format!("ways-{i}"), text);
        for _ in 0..2 {
            let document = Document::open(&path).unwrap();
            assert_eq!(document.carving_notices(), [], "{text}");
            assert!(document.carving().mirror, "{text}");
            assert_eq!(document.carving().strokes[0][0].points().len(), 2, "{text}");
            save_again(&path);
        }
        let saved = fs::read_to_string(&path).unwrap();
        assert_eq!(saved.contains(other), text.contains(other));
        assert_eq!(saved.contains('\r'), text.contains('\r'));
        assert_eq!(saved.matches("\r\n").count(), saved.matches('\r').count());
        save_again(&path);
        assert_eq!(fs::read_to_string(&path).unwrap(), saved);
    }
}

#[test]
fn a_mistake_is_found_where_it_is() {
    let creature = beast("bone", SPINE, "");
    let block = "carving {\n  clay 0.02 0.5\n    spine.1 0.5 0 0\n}\n";
    let line_of = |text: &str, what: &str| {
        let line = text.lines().position(|line| line.contains(what));
        line.unwrap() + 1
    };
    // A brace that is missing above the block does not make a mess of the block.
    let broken = format!("{}\n{block}", creature.trim_end().trim_end_matches('}'));
    let path = write("no-brace", &broken);
    let Err(LoadError::Syntax(errors)) = Document::open(&path).map(|_| ()) else {
        panic!("it opened");
    };
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(fs::read_to_string(&path).unwrap(), broken);

    // Neither does the block move what is below it.
    let below = format!("{creature}\n{block}\ntrait other {{\n  oops\n}}\n");
    let Err(LoadError::Syntax(errors)) = Document::open(&write("below", &below)).map(|_| ()) else {
        panic!("it opened");
    };
    assert_eq!(errors[0].position.line, line_of(&below, "oops"));

    // Without its own brace it goes up to the next creature.
    let open = format!(
        "{creature}\n{}\ntrait other {{ }}\n",
        block.trim_end_matches("}\n")
    );
    let path = write("open-end", &open);
    let document = Document::open(&path).unwrap();
    assert_eq!(document.carving().strokes.len(), 1);
    let [notice] = document.carving_notices() else {
        panic!("{:?}", document.carving_notices());
    };
    assert_eq!(notice.position.line, line_of(&open, "carving"));
    save_again(&path);
    let document = Document::open(&path).unwrap();
    assert_eq!(document.carving_notices(), []);
    assert!(document.text().contains("trait other"));
}

#[test]
fn two_older_files_become_one() {
    let creature = beast("bone", SPINE, ARM);
    let old = "// Scars and pose. FleshCarver keeps this file up to date.
mirror on
turn spine.2 (0, 0, 34.38)
clay 0.02 0.5
  spine.1 0.5 0 0
  spine.1 0.6 0 0
// mine
glow 7
";
    let path = write("older", &creature);
    let older = path.with_extension("carve");
    fs::write(&older, old).unwrap();
    let mut document = Document::open(&path).unwrap();
    let notices = document.carving_notices();
    assert_eq!(notices.len(), 1);
    assert_eq!(
        (&*notices[0].file, notices[0].position.line),
        (older.to_str().unwrap(), 8)
    );
    let carving = document.carving().clone();
    assert_eq!((carving.strokes.len(), carving.turns.len()), (1, 1));

    // Someone else's work on the older file is not left behind.
    fs::write(&older, "turn spine.1 (0, 0, 10)\n").unwrap();
    let saved = document.save_carving(&carving);
    assert!(matches!(saved, Err(SaveError::ChangedOnDisk(p)) if p == older));
    assert_eq!(fs::read_to_string(&path).unwrap(), creature);

    fs::write(&older, old).unwrap();
    assert_eq!(document.take_merged(), None);
    document.save_carving(&carving).unwrap();
    assert_eq!(document.take_merged(), Some(older.clone()));
    assert_eq!(document.take_merged(), None);
    let block = "
carving { // the pose, the masks and every stroke of sculpting
  mirror on
  turn spine.2 (0, 0, 34.38)
  clay 0.02 0.5
    spine.1 0.5 0 0
    spine.1 0.6 0 0
  // mine
  glow 7
}
";
    // The points of the limb are new, since the older file did not have them.
    let text = fs::read_to_string(&path).unwrap();
    let limb = text
        .lines()
        .find(|line| line.starts_with("  bone spine ("))
        .unwrap();
    let text = text.replace(&format!("{limb}\n"), "");
    assert_eq!(text, format!("{creature}{block}"));
    assert_eq!(fs::read_to_string(&older).unwrap(), old, "it is left alone");

    // The older file does not come back, not even when nothing is left on the creature.
    let mut document = Document::open(&path).unwrap();
    assert_eq!(document.carving().strokes.len(), 1);
    document.save_carving(&Carving::default()).unwrap();
    let document = Document::open(&path).unwrap();
    assert!(document.carving().strokes.is_empty() && !document.carving().mirror);
}

#[test]
fn unsaved_work_from_before_there_was_one_file_comes_back() {
    let creature = beast("bone", SPINE, ARM);
    let path = write("older-draft", &creature);
    let old = "mirror on\nclay 0.02 0.5\n  spine.1 0.5 0 0\n";
    fs::write(path.with_extension("carve"), "mirror on\n").unwrap();
    let draft = Draft {
        texts: [creature.clone(), old.to_owned()],
        saved: [creature, "mirror on\n".to_owned()],
    };
    let mut document = Document::restore(&path, draft).unwrap();
    let carving = document.carving().clone();
    assert!(carving.mirror && carving.strokes.len() == 1);
    document.save_carving(&carving).unwrap();
    assert_eq!(Document::open(&path).unwrap().carving().strokes.len(), 1);
}

#[test]
fn a_base_keeps_its_scars_to_itself() {
    let path = scarred("base", "bone");
    let child = path.with_file_name("child.flesh");
    fs::write(&child, "creature child : beast {\n}\n").unwrap();
    let mut document = Document::open(&child).unwrap();
    assert!(document.build().armature.is_some());
    assert!(document.carving().strokes.is_empty());
    let other = path.with_file_name("other");
    fs::create_dir_all(&other).unwrap();
    document.save_as(&other.join("child.flesh")).unwrap();
    assert_eq!(carve(&other.join("beast.flesh")), carve(&path));
}

#[test]
fn work_on_a_file_that_someone_changed_is_not_saved_over_it() {
    let path = scarred("changed", "bone");
    let mut document = Document::open(&path).unwrap();
    let text = fs::read_to_string(&path).unwrap() + "// mine\n";
    fs::write(&path, &text).unwrap();
    let saved = document.save_carving(&Carving::default());
    assert!(matches!(saved, Err(SaveError::ChangedOnDisk(p)) if p == path));
    assert_eq!(fs::read_to_string(&path).unwrap(), text);
}

#[test]
fn moves_are_kept_key_by_key() {
    let path = scarred("moves", "bone");
    let mut document = Document::open(&path).unwrap();
    let mut wave = Move::new("wave", 45, true);
    wave.set_key(0, Stance::default());
    wave.set_key(
        12,
        Stance {
            turns: vec![("arm.1".into(), Quat::from_rotation_z(0.5))],
            pins: vec!["spine.0".into()],
            shift: Vec3::Y,
            ..Stance::default()
        },
    );
    let carving = Carving {
        moves: vec![wave],
        ..document.carving().clone()
    };
    document.save_carving(&carving).unwrap();
    let block = carve(&path);
    for line in [
        "\naction wave 45 loop\nat wave 0 rest\nat wave 12 turn arm.1 (0, 0, 28.65)\n",
        "\nat wave 12 pin spine.0\nat wave 12 shift (0, 1, 0)\n",
    ] {
        assert!(block.contains(line), "{block}");
    }

    // Reading and writing it changes nothing, and comments stay.
    let text = fs::read_to_string(&path).unwrap();
    let text = text.replace("at wave 0 rest", "at wave 0 rest // starts here");
    fs::write(&path, &text).unwrap();
    let mut document = Document::open(&path).unwrap();
    assert!(document.carving_notices().is_empty());
    let carving = document.carving().clone();
    let keys = carving.moves[0].keys();
    assert_eq!(
        keys.iter().map(|key| key.frame).collect::<Vec<_>>(),
        [0, 12]
    );
    document.save_carving(&carving).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), text);

    // What makes no sense is said, and stays in the file.
    let broken = text.replace("45 loop", "0 loop").replace("(0, 1, 0)", "up");
    fs::write(&path, &broken).unwrap();
    let document = Document::open(&path).unwrap();
    assert_eq!(document.carving_notices().len(), 2);
    assert_eq!(document.carving().moves[0].keys().len(), 2);
}

#[test]
fn moves_follow_joints_that_were_renumbered_by_hand() {
    let path = scarred("moves-by-hand", "bone");
    let mut document = Document::open(&path).unwrap();
    let mut nod = Move::new("nod", 30, false);
    let turns = vec![("spine.2".into(), Quat::from_rotation_z(0.6))];
    nod.set_key(
        5,
        Stance {
            turns,
            ..Stance::default()
        },
    );
    let carving = Carving {
        moves: vec![nod],
        ..document.carving().clone()
    };
    document.save_carving(&carving).unwrap();
    let more = SPINE.replacen("), (", "), (0, 0.1, 0), (", 1);
    reshape(&path, &beast("bone", &more, ARM));
    let document = Document::open(&path).unwrap();
    let carving = document.carving();
    let still = &carving.turns[0].0;
    assert_ne!(still, "spine.2");
    assert_eq!(&carving.moves[0].keys()[0].stance.turns[0].0, still);
}

#[test]
fn a_file_keeps_how_hard_a_pen_pressed() {
    let path = scarred("pressed", "bone");
    let mut document = Document::open(&path).unwrap();
    let mut carving = document.carving().clone();
    let points = carving.strokes[0][0].points().to_vec();
    let mut pressed = Scar::sculpting(Brush::Clay, 0.02, 0.5);
    for (i, anchors) in points.iter().enumerate() {
        pressed.extend_pressed(anchors.clone(), [0.373, 1.0, 0.0][i % 3]);
    }
    let tapered = pressed.with_taper(true).on_slider(Some("scabs".into()));
    // In two stretches, of which each says so.
    carving.strokes = vec![vec![pressed], vec![tapered.clone(), tapered]];
    document.save_carving(&carving).unwrap();
    let text = carve(&path);
    // A full press goes without saying.
    let count = |end: &str| text.lines().filter(|line| line.ends_with(end)).count();
    assert!(
        count(" press 0.37") > 0 && !text.contains("press 1"),
        "{text}"
    );

    let again = Document::open(&path).unwrap();
    assert!(again.carving_notices().is_empty());
    assert_eq!(text.matches(" tapers").count(), 2, "{text}");
    let [read, tapered] = &again.carving().strokes[..] else {
        panic!("{text}");
    };
    assert!(tapered.len() == 2 && tapered.iter().all(Scar::tapers));
    assert_eq!(tapered[0].slider().map(|name| &**name), Some("scabs"));
    let read = &read[0];
    assert!(!read.tapers());
    assert_eq!(read.points().len(), points.len());
    for i in 0..points.len() {
        assert_eq!(read.press(i), [0.37, 1.0, 0.0][i % 3]);
    }
}

#[test]
fn edges_from_before_stay_the_way_they_were() {
    let path = scarred("edges", "bone");
    let mut document = Document::open(&path).unwrap();
    let mut carving = document.carving().clone();
    let count = carving.strokes.len();
    let points = carving.strokes[0][0].points().to_vec();
    let new = Scar::sculpting(Brush::Edge, 0.02, 0.5).with_points(points);
    let old = new.with_spares(false);
    carving.strokes.push(vec![new.clone(), new.clone()]);
    carving.strokes.push(vec![old.clone(), old]);
    document.save_carving(&carving).unwrap();
    let text = carve(&path);
    for line in ["edge 0.02 0.5 spares eases", "lift 0.02 0.5 spares eases"] {
        assert!(text.contains(&format!("\n{line}\n")), "{line}: {text}");
    }
    assert!(text.contains("\nedge 0.02 0.5 eases\n"), "{text}");
    let again = Document::open(&path).unwrap();
    assert!(again.carving_notices().is_empty());
    let read = again.carving().strokes[count..].iter().flatten();
    let read: Vec<_> = read.map(Scar::spares).collect();
    assert_eq!(read, [true, true, false, false]);
}

#[test]
fn strokes_from_before_end_at_limbs_the_way_they_did() {
    let path = scarred("eases", "bone");
    let mut document = Document::open(&path).unwrap();
    let mut carving = document.carving().clone();
    let count = carving.strokes.len();
    let points = carving.strokes[0][0].points().to_vec();
    let new = Scar::sculpting(Brush::Clay, 0.02, 0.5).with_points(points);
    let old = new.with_ease(false);
    carving.strokes.push(vec![new.clone(), new]);
    carving.strokes.push(vec![old.clone(), old]);
    document.save_carving(&carving).unwrap();
    let text = carve(&path);
    for line in [
        "clay 0.02 0.5 eases",
        "lift 0.02 0.5 eases",
        "clay 0.02 0.5",
    ] {
        assert!(text.contains(&format!("\n{line}\n")), "{line}: {text}");
    }
    let again = Document::open(&path).unwrap();
    assert!(again.carving_notices().is_empty());
    let read = again.carving().strokes[count..].iter().flatten();
    let read: Vec<_> = read.map(Scar::eases).collect();
    assert_eq!(read, [true, true, false, false]);
}

/// A brush of a plugin is saved with the creature: what it does once, and with each point the
/// numbers that it brings.
#[test]
fn a_brush_of_its_own_comes_back_from_the_file() {
    let text = "near = fade(away)\nrise = 0.2 * strength * near * cos(side * waves)";
    let recipe = Arc::new(Recipe::new("ripples", text, &["waves", "turn"]).unwrap());
    let path = write("own-brush", &beast("bone", SPINE, ARM));
    let mut document = Document::open(&path).unwrap();
    let clay = Clay::new(posed(&document, &[]));
    let anchor = |t: f32| clay.bind(Vec3::new(0.0, 0.1 + t, 0.1));
    let mut scar = Scar::own(recipe.clone(), 0.02, -0.5);
    let mut other = Scar::own(recipe, 0.02, -0.5).with_flip(true);
    for i in 0..4 {
        let t = 0.2 * i as f32;
        scar.extend_with(anchor(t), 0.5, &[20.0 + i as f32, -12.5]);
        other.extend_with(anchor(t), 1.0, &[0.125, 0.0]);
    }
    let carving = Carving {
        strokes: vec![vec![scar, other]],
        ..Carving::default()
    };
    document.save_carving(&carving).unwrap();
    let saved = carve(&path);
    assert!(
        saved.contains("brush ripples waves turn: near = fade(away); rise ="),
        "{saved}"
    );
    assert!(saved.contains("press 0.5 with 21 -12.5"), "{saved}");
    let mut document = Document::open(&path).unwrap();
    assert!(
        document.carving_notices().is_empty(),
        "{:?}",
        document.carving_notices()
    );
    let [back] = &document.carving().strokes[..] else {
        panic!("{saved}");
    };
    for (scar, back) in carving.strokes[0].iter().zip(back) {
        assert_eq!(back.recipe(), scar.recipe());
        assert_eq!(back.is_flipped(), scar.is_flipped());
        for i in 0..4 {
            assert_eq!(back.numbers(i), scar.numbers(i));
            assert_eq!(back.press(i), scar.press(i));
        }
    }
    let carving = document.carving().clone();
    document.save_carving(&carving).unwrap();
    assert_eq!(carve(&path), saved);

    // A stroke whose brush is gone stays in the file.
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, text.replace("brush ripples", "// brush ripples")).unwrap();
    let document = Document::open(&path).unwrap();
    assert!(document.carving().strokes.is_empty());
    assert!(!document.carving_notices().is_empty());
}
