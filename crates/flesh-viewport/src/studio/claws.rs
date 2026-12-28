//! What is sculpted into a solid limb has to stay on it, whatever happens to the limb.

use std::sync::Arc;

use flesh_creature::pieces::{self, What};
use flesh_creature::{Document, Fit, Graft};
use flesh_kernel::{Brush, Clay, Field, Vec2, Vec3, mirrored};

use super::select::{Grip, plus};
use super::{Studio, sculpt::tests::stroke};
use crate::OrbitCamera;

/// The hand of the sample arm in a folder of its own, looking at the back of a claw.
fn open(name: &str) -> (Studio, OrbitCamera, std::path::PathBuf) {
    let folder = std::env::temp_dir().join(format!("flesh-claws-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("arm.flesh");
    let sample = concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/arm.flesh");
    std::fs::copy(sample, &path).unwrap();
    let studio = Studio::open(Document::open(&path).unwrap()).unwrap();
    let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
    let plate = studio.flesh().plate("claw_index.0").unwrap();
    camera.target = plate.limb_spot(0.6, Vec2::ZERO, 0.0);
    camera.distance *= 0.2;
    let out = plate.turn * Vec3::Z;
    camera.pitch = out.y.clamp(-1.0, 1.0).asin();
    camera.yaw = out.x.atan2(out.z);
    (studio, camera, path)
}

/// How high the surface is above the smooth claw at places all over it, for how thick the
/// claw is there.
fn relief(flesh: &Field, claw: &str) -> Vec<f32> {
    let plate = flesh.plate(claw).unwrap_or_else(|| panic!("no {claw}"));
    let mut found = Vec::new();
    for i in 0..18 {
        let along = 0.5 + 0.025 * i as f32;
        let piece = (along * (plate.path.len() - 1) as f32) as usize;
        for j in 0..12 {
            let out = Vec2::from_angle(j as f32 * 0.5236);
            let p = plate.limb_spot(along, out, 0.0);
            found.push(-flesh.distance(p).value / plate.radius_at(piece));
        }
    }
    found
}

/// How alike two reliefs are, 1 for the same.
fn likeness(a: &[f32], b: &[f32]) -> f32 {
    let dot = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>();
    dot(a, b) / (dot(a, a) * dot(b, b)).sqrt().max(1e-12)
}

fn most(a: &[f32]) -> f32 {
    a.iter().fold(0.0, |most, x| most.max(x.abs()))
}

/// Carves a groove along the back of a claw and one across, raises a lump, dents the side with
/// a small brush and pulls the tip off to one side.
fn carve(studio: &mut Studio, camera: &OrbitCamera, claw: &str) {
    let place = |studio: &Studio, along: f32, x: f32| {
        let plate = studio.flesh().plate(claw).unwrap();
        plate.limb_spot(along, Vec2::new(x, (1.0 - x * x).sqrt()), 0.0)
    };
    let mut with = |brush, width: f32, [a, b]: [(f32, f32); 2], digs| {
        let brushes = studio.brushes().with(brush, width, 1.0);
        studio.set_brushes(brushes);
        let [from, to] = [a, b].map(|(along, x)| place(studio, along, x));
        stroke(studio, camera, from, to, digs);
    };
    with(Brush::Crease, 0.004, [(0.55, 0.0), (0.9, 0.0)], false);
    with(Brush::Clay, 0.006, [(0.6, -0.5), (0.7, -0.5)], false);
    with(Brush::Clay, 0.003, [(0.75, 0.6), (0.8, 0.6)], true);
    with(Brush::Move, 0.008, [(0.95, 0.0), (0.93, 0.9)], false);
}

/// Drags a handle of a whole limb. Returns how long the longest step took.
fn drag(studio: &mut Studio, camera: &OrbitCamera, claw: &str, grip: Grip, by: [f32; 2]) -> f32 {
    let first = studio.armature.find(claw).unwrap();
    let from = studio.limb_gizmo(first, camera).unwrap();
    let from = from.place(grip).unwrap();
    assert!(studio.limb_grip_press(first, camera, from, 0.013));
    let mut longest = 0f32;
    for i in 1..=5 {
        let start = std::time::Instant::now();
        studio.limb_drag(camera, plus(from, by.map(|b| b * i as f32 / 5.0)));
        longest = longest.max(start.elapsed().as_secs_f32());
    }
    studio.limb_release();
    longest
}

const DRAGS: [(Grip, [f32; 2]); 5] = [
    (Grip::Turn, [0.06, 0.08]),
    (Grip::Out, [0.0, 0.03]),
    (Grip::Aim, [0.05, 0.05]),
    (Grip::Thick, [0.04, 0.03]),
    (Grip::Hook, [0.03, 0.03]),
];

#[test]
fn sculpting_goes_along_with_a_claw() {
    let (mut studio, camera, path) = open("along");
    let claw = "claw_index.0";
    carve(&mut studio, &camera, claw);
    let carved = relief(studio.flesh(), claw);
    assert!(most(&carved) > 0.2, "{}", most(&carved));
    let check = |studio: &Studio, claw: &str, least: f32, what: &str| {
        let now = relief(studio.flesh(), claw);
        let like = likeness(&carved, &now);
        assert!(like > least, "{what} {claw}: {like}");
        assert!(most(&now) > 0.6 * most(&carved), "{what} {claw}");
    };
    for (grip, by) in DRAGS {
        drag(&mut studio, &camera, claw, grip, by);
        check(&studio, claw, 0.9, &format!("{grip:?}"));
        studio.undo();
        check(&studio, claw, 0.999, "undone");
    }
    // Fingers move, and claws with them.
    let joint = studio.armature.find("index.2").unwrap();
    let turned = studio.armature.joints(&studio.pose);
    let at = turned.iter().find(|(other, _)| *other == joint).unwrap().1;
    let bent = studio.armature.drag(
        &studio.pose,
        joint,
        at + Vec3::Y * 0.03,
        flesh_kernel::Follow::Limb,
    );
    studio.pose = bent;
    studio.repose();
    check(&studio, claw, 0.99, "posed");
    studio.save().unwrap();
    let again = Studio::open(Document::open(&path).unwrap()).unwrap();
    check(&again, claw, 0.999, "opened");
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn one_sculpted_claw_goes_on_every_finger() {
    let (mut studio, camera, path) = open("given");
    carve(&mut studio, &camera, "claw_index.0");
    // What was on another one before is gone with it.
    let brushes = studio.brushes().with(Brush::Clay, 0.01, 1.0);
    studio.set_brushes(brushes);
    let carved = relief(studio.flesh(), "claw_index.0");
    let count = studio.strokes.len();
    let handle = studio.handle_named("claw_index.1").unwrap();
    assert_eq!(studio.alike(handle), 4);
    let deep = |studio: &Studio, finger: &str| {
        let plate = studio.flesh().plate(&format!("claw_{finger}.0")).unwrap();
        let bare = studio.armature.joints(&studio.pose);
        let end = studio.armature.find(&format!("{finger}.3")).unwrap();
        let end = bare.iter().find(|(joint, _)| *joint == end).unwrap().1;
        let radius = studio
            .armature
            .joint_at_rest(studio.armature.find(&format!("{finger}.3")).unwrap())
            .radius;
        plate.limb_spot(0.0, Vec2::ZERO, 0.0).distance(end) / radius
    };
    for _ in 0..2 {
        let handle = studio.handle_named("claw_index.1").unwrap();
        assert_eq!(studio.give_to_alike(handle), Some(4));
        for finger in ["index", "ring", "middle", "pinky", "thumb"] {
            let claw = format!("claw_{finger}.0");
            let now = relief(studio.flesh(), &claw);
            assert!(likeness(&carved, &now) > 0.99, "{claw}");
            // On the same side of its finger, too.
            let off = deep(&studio, finger) - deep(&studio, "index");
            assert!(off.abs() < 0.05, "{finger} {off}");
        }
        assert_eq!(studio.strokes.len(), count);
    }
    studio.save().unwrap();
    let again = Studio::open(Document::open(&path).unwrap()).unwrap();
    let now = relief(again.flesh(), "claw_thumb.0");
    assert!(likeness(&carved, &now) > 0.99);
    studio.undo();
    studio.undo();
    assert!(most(&relief(studio.flesh(), "claw_ring.0")) < 0.1);
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn a_piece_keeps_what_is_sculpted_into_it() {
    let (mut studio, camera, path) = open("kept");
    carve(&mut studio, &camera, "claw_index.0");
    let carved = relief(studio.flesh(), "claw_index.0");
    let handle = studio.handle_named("claw_index.1").unwrap();
    let text = studio.as_piece(handle, "talon").unwrap();
    assert!(text.contains("carving {"), "{text}");
    let What::Parts(piece) = pieces::read("talon", &text).unwrap() else {
        panic!("it is no piece");
    };
    let to = Graft {
        from: "arm.0",
        toward: None,
        at: Vec3::new(-0.46, 0.22, -0.04),
        fit: Fit {
            size: 2.0,
            ..Fit::default()
        },
        side: None,
    };
    let grafted = studio
        .document
        .as_mut()
        .unwrap()
        .graft(&piece, &to)
        .unwrap();
    let limb = format!("{}.0", grafted.limbs[0]);
    let mut flesh = studio
        .document
        .as_ref()
        .unwrap()
        .build()
        .armature
        .unwrap()
        .compile()
        .unwrap();
    let mut clay = Clay::on_plate(flesh.plate(&limb).unwrap());
    clay.follow(&flesh.clone(), &grafted.strokes);
    flesh.set_shells(&[Arc::new(clay)]);
    let now = relief(&flesh, &limb);
    assert!(
        likeness(&carved, &now) > 0.98,
        "{}",
        likeness(&carved, &now)
    );
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn a_sculpted_claw_does_not_hold_up_the_hand() {
    let (mut studio, camera, path) = open("quick");
    studio.in_background = true;
    let claw = "claw_index.0";
    carve(&mut studio, &camera, claw);
    let carved = relief(studio.flesh(), claw);
    let longest = drag(&mut studio, &camera, claw, Grip::Aim, [0.05, 0.05]);
    // It is about 5 ms, and was 180 when every step waited for the clay.
    println!("{longest}");
    assert!(longest < 0.1, "{longest}");
    assert!(studio.is_remaking());
    let start = std::time::Instant::now();
    while studio.plates_remake.is_some() {
        assert!(start.elapsed().as_secs() < 60, "it never came");
        studio.tend_clay();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let shell = studio
        .shells
        .iter()
        .find(|clay| clay.plate().is_some_and(|name| **name == *claw));
    assert!(shell.unwrap().fits(studio.flesh()));
    assert!(likeness(&carved, &relief(studio.flesh(), claw)) > 0.9);
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn both_claws_of_a_pair_are_sculpted() {
    let folder = std::env::temp_dir().join(format!("flesh-claws-pair-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("pair.flesh");
    let horn = |side: &str, x: f32| {
        format!(
            "    bone horn_{side} {{\n      parent = body.points[1]\n      points = [({x}, 0, 0), \
             ({}, 0.2, 0.1)]\n      radius = [0.04, 0.02]\n      solid = 1\n      hook = \
             (0, 0, 0.5)\n    }}\n",
            2.0 * x
        )
    };
    let text = format!(
        "creature pair {{\n  anatomy {{\n    bone body {{\n      points = [(0, 0, 0), (0, 0.3, 0)]\n      \
         radius = 0.1\n    }}\n{}{}  }}\n}}\n",
        horn("left", 0.07),
        horn("right", -0.07)
    );
    std::fs::write(&path, text).unwrap();
    let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
    studio.set_mirror(true);
    let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
    (camera.yaw, camera.pitch) = (0.0, 0.0);
    let brushes = studio.brushes().with(Brush::Crease, 0.02, 1.0);
    studio.set_brushes(brushes);
    let front = |studio: &Studio, along: f32, y: f32| {
        let plate = studio.flesh().plate("horn_left.0").unwrap();
        let p = plate.limb_spot(along, Vec2::ZERO, 0.0) + Vec3::X * y;
        studio.flesh().raycast(p + Vec3::Z * 5.0, -Vec3::Z).unwrap()
    };
    let [from, to] = [front(&studio, 0.55, 0.0), front(&studio, 0.8, 0.01)];
    stroke(&mut studio, &camera, from, to, false);
    let across = |studio: &Studio| {
        let mut most = 0f32;
        for i in 0..24 {
            for j in 0..12 {
                let plate = studio.flesh().plate("horn_left.0").unwrap();
                let out = Vec2::from_angle(j as f32 * 0.5236);
                let p = plate.limb_spot(0.4 + 0.024 * i as f32, out, 0.0);
                let [a, b] = [p, mirrored(p)].map(|p| studio.flesh().distance(p).value);
                assert!((a - b).abs() < 1e-3, "{a} {b}");
                most = most.max(a.abs());
            }
        }
        most
    };
    assert!(across(&studio) > 2e-3);
    for (grip, by) in DRAGS {
        drag(&mut studio, &camera, "horn_left.0", grip, by);
        across(&studio);
    }
    std::fs::remove_dir_all(folder).unwrap();
}
