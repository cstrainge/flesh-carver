//! A pull at a creature only updates what it changes. Whatever is drawn after that has to look
//! the same as if all of it had been made anew.

use std::path::Path;

use flesh_creature::Document;
use flesh_kernel::{Follow, Vec3};
use flesh_viewport::{
    Frame, Gpu, Light, OrbitCamera, Renderer, SNAPSHOT, Studio, Tool, clawed_arm, pixels,
};

struct Pair {
    gpu: Gpu,
    /// Has been there from the start.
    old: Renderer,
    /// Starts over each time.
    new: Renderer,
    frame: Frame,
}

impl Pair {
    fn new(studio: &Studio) -> Self {
        let gpu = Gpu::open(&wgpu::Instance::default(), None).unwrap();
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        Self {
            old: Renderer::new(&gpu, SNAPSHOT, studio),
            new: Renderer::new(&gpu, SNAPSHOT, studio),
            gpu,
            frame: Frame {
                camera,
                size: [160, 100],
                samples: 1,
                show_bones: false,
                bone_strength: 1.0,
                lit_bone: None,
                hot_handle: None,
                tool: Tool::Pose,
                ground: None,
                light: Light::default(),
            },
        }
    }

    fn check(&mut self, studio: &Studio, what: &str) {
        self.old.load(&self.gpu, studio);
        self.new.load_anew(&self.gpu, studio);
        let [a, b] = [&self.old, &self.new]
            .map(|renderer| pixels(&self.gpu, renderer, &self.frame).unwrap());
        let is_other = |(a, b): &(&u8, &u8)| a.abs_diff(**b) > 12;
        let count = a.iter().zip(&b).filter(is_other).count();
        // The two do not have their cells in the same places, so an outline may differ.
        assert!(count < 60, "{count} numbers are different after {what}");
    }
}

/// Pulls at joints all over the creature, a bit and a lot.
fn pull_around(studio: &mut Studio, pair: &mut Pair) {
    let camera = pair.frame.camera;
    let eye = camera.eye();
    let count = studio.handles().len();
    for handle in [count - 1, count / 2, count / 4] {
        let position = studio.handles()[handle].position;
        let toward = |to: Vec3| (to - eye).normalize();
        studio.grab(handle, &camera, toward(position), Tool::Pose);
        for reach in [0.01, 0.02, 0.25] {
            let [right, up, _] = camera.axes();
            let to = position + (right + up) * reach;
            studio.pull(eye, toward(to), Follow::Limb);
            pair.check(studio, &format!("pulling joint {handle} by {reach}"));
        }
        studio.drop_joint();
    }
}

fn fixture(name: &str) -> Studio {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(name);
    Studio::open(Document::open(&path).unwrap()).unwrap()
}

#[test]
fn a_pull_leaves_nothing_behind() {
    let mut studio = Studio::new(clawed_arm());
    let mut pair = Pair::new(&studio);
    pull_around(&mut studio, &mut pair);
}

#[test]
fn a_big_creature_is_no_different() {
    let mut studio = fixture("tests/fixtures/beast.flesh");
    let mut pair = Pair::new(&studio);
    pull_around(&mut studio, &mut pair);
}

#[test]
fn expressions_leave_nothing_behind() {
    let mut studio = fixture("../flesh-creature/pieces/deer.flesh");
    let mut pair = Pair::new(&studio);
    let mut camera = pair.frame.camera;
    camera.yaw = std::f32::consts::FRAC_PI_2;
    camera.pitch = 0.0;
    pair.frame.camera = camera;
    assert!(studio.new_expression("noseSneer"));
    let place = studio.flesh().heads()[0].posed;
    let at = |up: f32| {
        let p = place.origin + place.turn * Vec3::new(0.0, up, 0.75) * place.length;
        let [x, y] = camera.locate(p);
        camera.ray(x, y)
    };
    assert!(studio.tug_press(&camera, at(0.08)));
    for up in [0.09, 0.1, 0.14] {
        studio.tug_drag(camera.eye(), at(up));
        pair.check(&studio, &format!("pulling skin up to {up}"));
    }
    studio.tug_release();
    studio.finish_expression();
    for share in [0.7, 0.2, 0.0, 1.0] {
        studio.express("noseSneer", share);
        pair.check(&studio, &format!("{share} of an expression"));
    }
}

#[test]
fn clay_goes_along() {
    let mut studio = fixture("../flesh-creature/pieces/claw.flesh");
    let mut pair = Pair::new(&studio);
    let camera = pair.frame.camera;
    let ray = |x: f32| camera.ray(x, 0.0);
    let spots = (-20..=20).map(|i| 0.04 * i as f32);
    let on_skin = |x: &f32| {
        let hit = studio.flesh().raycast(camera.eye(), ray(*x));
        hit.is_some_and(|hit| !studio.flesh().is_hard_at(hit))
    };
    let start = spots.into_iter().find(on_skin).unwrap();
    assert!(studio.sculpt_press(&camera, ray(start + 0.01), false, false));
    for i in 1..8 {
        studio.sculpt_drag(camera.eye(), ray(start + 0.01 + 0.01 * i as f32));
        if i % 3 == 0 {
            pair.check(&studio, &format!("dab {i}"));
        }
    }
    studio.sculpt_release();
    pair.check(&studio, "the stroke");
    pull_around(&mut studio, &mut pair);
    studio.undo();
    pair.check(&studio, "taking a pull back");
}

#[test]
fn loose_flesh_leaves_nothing_behind() {
    let mut studio = Studio::new(clawed_arm());
    studio.set_jiggle(1.0);
    studio.release_fat();
    let mut pair = Pair::new(&studio);
    let camera = pair.frame.camera;
    let eye = camera.eye();
    let handle = 1;
    let at = studio.handles()[handle].position;
    studio.grab(handle, &camera, (at - eye).normalize(), Tool::Pose);
    for i in 0..5 {
        let to = at + Vec3::Y * 0.02 * i as f32;
        studio.pull(eye, (to - eye).normalize(), Follow::Limb);
        studio.wobble(1.0 / 60.0);
        pair.check(&studio, &format!("wobble {i}"));
    }
    assert!(
        studio
            .flesh()
            .drift()
            .is_some_and(|drift| drift.most() > 0.003)
    );
    studio.drop_joint();
    for i in 0..12 {
        for _ in 0..1 + i * i {
            studio.wobble(1.0 / 60.0);
        }
        pair.check(&studio, &format!("swinging on, {i}"));
    }
    studio.lay_flat();
    pair.check(&studio, "lying flat");
}

#[test]
fn flesh_on_the_floor_leaves_nothing_behind() {
    let mut studio = Studio::new(clawed_arm());
    let mut pair = Pair::new(&studio);
    let camera = pair.frame.camera;
    let eye = camera.eye();
    let mut floor = studio.standing_on();
    floor.height += 0.04;
    studio.set_floor(floor);
    studio.release_floor();
    assert!(studio.press_flat());
    pair.check(&studio, "standing");
    let handle = studio.handles().len() - 1;
    let at = studio.handles()[handle].position;
    studio.grab(handle, &camera, (at - eye).normalize(), Tool::Pose);
    // Slowly first, and then through the floor and out of it again.
    for (i, down) in [0.002, 0.004, 0.006, 0.008, 0.2, 0.4, 0.41, 0.42, 0.1, -0.1]
        .into_iter()
        .enumerate()
    {
        let to = at - Vec3::Y * down;
        studio.pull(eye, (to - eye).normalize(), Follow::Limb);
        studio.press_flat();
        pair.check(&studio, &format!("step {i}"));
    }
    studio.drop_joint();
    for i in 0..12 {
        floor.height += if i < 9 { 0.0015 } else { -0.04 };
        floor.tilt[0] += 0.004;
        studio.set_floor(floor);
        studio.press_flat();
        pair.check(&studio, &format!("moving the floor, {i}"));
    }
    studio.release_floor();
    studio.lay_flat();
    pair.check(&studio, "standing up");
}

#[test]
fn flesh_goes_flat_as_soon_as_the_card_can_draw_it() {
    let mut studio = fixture("tests/fixtures/foot.flesh");
    studio.finish_clay();
    let mut pair = Pair::new(&studio);
    let see = |pair: &Pair, renderer: &Renderer| pixels(&pair.gpu, renderer, &pair.frame).unwrap();
    let whole = see(&pair, &pair.old);
    assert!(!pair.old.waits_for_more());

    // A window does not hang until it can, and draws all of the foot until then.
    pair.old.hurry();
    assert!(studio.press_flat());
    pair.old.load(&pair.gpu, &studio);
    let mut looks = 0;
    while !pair.old.has_more_come() {
        assert!(pair.old.waits_for_more());
        if looks == 0 && !pair.old.has_more_come() {
            let now = see(&pair, &pair.old);
            // The map has room for the floor to spread it, so its cells are bigger and the shade
            // is a bit softer. A flat foot has more than 90 that are this far off, see below.
            let is_other = |(a, b): &(&u8, &u8)| a.abs_diff(**b) > 24;
            let count = whole.iter().zip(&now).filter(is_other).count();
            assert!(count < 90, "{count} numbers are different while it waits");
        }
        looks += 1;
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    pair.check(&studio, "waiting for the floor");
    assert!(!pair.old.waits_for_more());
    let flat = see(&pair, &pair.old);
    let is_other = |(a, b): &(&u8, &u8)| a.abs_diff(**b) > 24;
    let count = whole.iter().zip(&flat).filter(is_other).count();
    assert!(
        count > 90,
        "it is not flat, only {count} numbers are different"
    );

    // Off the floor and on it again, it does not have to wait.
    assert!(studio.lay_flat());
    pair.check(&studio, "lifting it");
    assert!(studio.press_flat());
    pair.old.load(&pair.gpu, &studio);
    assert!(!pair.old.waits_for_more());
    pair.check(&studio, "putting it down");
}

/// A bunch of feelers on something big, each thinner than the samples in the map are apart. A
/// ray must not step over one.
#[test]
fn rays_do_not_slip_past_thin_limbs() {
    let mut text = String::from("creature bug {\n  anatomy {\n");
    text += "    bone body {\n      points = [(0, -1.9, -0.3), (0, 1.9, -0.3)]\n";
    text += "      radius = 0.05\n    }\n";
    let mut limb = |name: String, to: Vec3, radius: f32| {
        let Vec3 { x, y, z } = to;
        text += &format!(
            "    bone {name} {{\n      parent = body.points[0.5]\n      points = [(0, 0, 0), \
             ({x:.4}, {y:.4}, {z:.4})]\n      radius = {radius}\n      solid = 1\n    }}\n"
        );
    };
    // So big to all sides that the samples are far apart.
    for (i, to) in [1.9 * Vec3::X, -1.9 * Vec3::X, -3.6 * Vec3::Z]
        .into_iter()
        .enumerate()
    {
        limb(format!("bar{i}"), to, 0.05);
    }
    for i in 0..30 {
        let (turn, out) = (2.4 * i as f32, 0.03 * (i as f32 + 0.5).sqrt());
        let to = Vec3::new(
            out * turn.cos(),
            out * turn.sin(),
            0.3 + 0.017 * (i % 7) as f32,
        );
        limb(format!("feeler{i}"), to, 0.003);
    }
    text += "  }\n}\n";
    let path = std::env::temp_dir().join(format!("thin_limbs_{}.flesh", std::process::id()));
    std::fs::write(&path, text).unwrap();
    let document = Document::open(&path);
    std::fs::remove_file(&path).unwrap();
    let studio = Studio::open(document.unwrap()).unwrap();
    let mut pair = Pair::new(&studio);
    let size = 220;
    pair.frame.size = [size; 2];
    let flesh = studio.flesh();
    for (yaw, pitch) in [(80.0_f32, -10.0_f32), (-60.0, 35.0)] {
        let camera = OrbitCamera {
            target: Vec3::new(0.021, 0.0, 0.0),
            yaw: yaw.to_radians(),
            pitch: pitch.to_radians(),
            distance: 0.12 / OrbitCamera::HALF_HEIGHT,
        };
        pair.frame.camera = camera;
        let seen = pixels(&pair.gpu, &pair.old, &pair.frame).unwrap();
        let hits: Vec<bool> = (0..size * size)
            .map(|i| {
                let [x, y] = [i % size, i / size].map(|n| (n as f32 + 0.5) / size as f32 - 0.5);
                flesh.raycast(camera.eye(), camera.ray(x, -y)).is_some()
            })
            .collect();
        let mut missing = 0;
        for i in size as usize..hits.len() - size as usize {
            // Not at an outline, where a hair decides.
            let around = [i, i - 1, i + 1, i - size as usize, i + size as usize];
            let color = &seen[4 * i..][..3];
            // Only what is behind everything is blue.
            let is_empty = color[2] > color[0].saturating_add(9);
            missing += i32::from(is_empty && around.iter().all(|i| hits[*i]));
        }
        assert!(
            missing < 25,
            "{missing} rays from {yaw}, {pitch} miss a feeler"
        );
    }
}
