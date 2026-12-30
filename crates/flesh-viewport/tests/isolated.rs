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
        // With nothing new, which must not get in the way of the next change.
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

/// Skin that bends as one piece goes along with all bones around it.
#[test]
fn one_skin_goes_along() {
    let row = |out: f32| format!("[{}]", [out; 6].map(|n| n.to_string()).join(", "));
    let skin = [1.0, 1.2, 0.9, 1.1, 1.0].map(row).join(", ");
    let text = format!(
        "creature arm {{ anatomy {{ bone arm {{
            points = [(0, 0, 0), (0.4, 0, 0), (0.8, 0, 0), (1.1, 0, 0)]
            radius = [0.1, 0.08, 0.06, 0.05]
            skin = [{skin}]
        }} }} }}"
    );
    let path = std::env::temp_dir().join(format!("one-skin-{}.flesh", std::process::id()));
    std::fs::write(&path, text).unwrap();
    let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
    std::fs::remove_file(&path).unwrap();
    let mut pair = Pair::new(&studio);
    pull_around(&mut studio, &mut pair);
    assert!(studio.flesh().one_skin().is_some());

    // One that does not wait draws the same in the end.
    let mut hasty = Renderer::hasty(&pair.gpu, SNAPSHOT, &studio);
    assert!(hasty.waits_for_more());
    while hasty.waits_for_more() {
        assert!(pixels(&pair.gpu, &hasty, &pair.frame).is_ok());
        std::thread::sleep(std::time::Duration::from_millis(50));
        if hasty.has_more_come() {
            hasty.load(&pair.gpu, &studio);
        }
    }
    pair.old = hasty;
    pair.check(&studio, "getting ready");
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

/// Rough skin leaves rays little room all around a limb that bends as one piece. They must not
/// take that for the skin itself.
#[test]
fn rays_only_stop_at_skin() {
    let studio = fixture("tests/fixtures/rough_limb.flesh");
    assert!(studio.flesh().one_skin().is_some());
    let mut pair = Pair::new(&studio);
    pair.frame.size = [120, 120];
    let [width, height] = pair.frame.size.map(|n| n as usize);
    let seen = pixels(&pair.gpu, &pair.old, &pair.frame).unwrap();
    let eye = pair.frame.camera.eye();
    let (mut hits, mut wrong) = (0, 0);
    for (i, pixel) in seen.as_chunks::<4>().0.iter().enumerate() {
        let x = ((i % width) as f32 + 0.5) / height as f32 - 0.5;
        let y = 0.5 - ((i / width) as f32 + 0.5) / height as f32;
        let is_hit = studio
            .flesh()
            .raycast(eye, pair.frame.camera.ray(x, y))
            .is_some();
        // Flesh is red, and what is behind it is not.
        let is_flesh = pixel[0] > pixel[2].saturating_add(14);
        hits += usize::from(is_hit);
        wrong += usize::from(is_hit != is_flesh);
    }
    assert!(hits > 1000, "{hits}");
    assert!(20 * wrong < hits, "{wrong} of {hits}");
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
            let is_other = |(a, b): &(&u8, &u8)| a.abs_diff(**b) > 12;
            let count = whole.iter().zip(&now).filter(is_other).count();
            assert!(count < 60, "{count} numbers are different while it waits");
        }
        looks += 1;
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    pair.check(&studio, "waiting for the floor");
    assert!(!pair.old.waits_for_more());
    assert_ne!(whole, see(&pair, &pair.old), "it is not flat");

    // Off the floor and on it again, it does not have to wait.
    assert!(studio.lay_flat());
    pair.check(&studio, "lifting it");
    assert!(studio.press_flat());
    pair.old.load(&pair.gpu, &studio);
    assert!(!pair.old.waits_for_more());
    pair.check(&studio, "putting it down");
}

/// The cheeks of a big creature are thinner than what is between two samples of the map. No ray
/// may end on the far side of them, or show the teeth behind shut lips.
#[test]
fn nothing_shows_through_shut_lips() {
    let rows = (0..12).map(|i| {
        let along = i as f32 / 11.0;
        let wide = 0.3 - 0.17 * along;
        let row = (0..9).map(|k| {
            // Flat on both sides, like a snout that was pinched.
            let around = k as f32 / 8.0 * std::f32::consts::PI;
            format!("{:.4}", wide * (1.0 - 0.35 * around.sin().powi(2)))
        });
        format!("[{}]", row.collect::<Vec<_>>().join(", "))
    });
    let text = format!(
        "creature big {{
  anatomy {{
    bone body {{
      points = [(0, -1, 0), (0, 0.8, 0), (0, 1.5, 0)]
      radius = [0.2, 0.14, 0.06]
    }}
    bone snout {{
      parent = body.points[2]
      points = [(0, 0, 0), (0, 0, 0.17)]
      radius = [0.02, 0.01]
    }}
    head face {{
      parent = snout.points[1]
      skin = [{}]
      ends = [0.2, 0.1]
      mouth_hinge = [0.2, -0.02]
      mouth_line = 0
      mouth_corner = 0.4
      mouth_cheeks = 0.2
      mouth_gums = 0.018
      mouth_folds = 0.6
      mouth_throat = 1
      mouth_gullet = 1
      mouth_open = 0
      mouth_color = #00ff00
      teeth_count = 14
      teeth_length = 0.035
      teeth_fangs = 0
      teeth_color = #00ff00
    }}
  }}
}}
",
        rows.collect::<Vec<_>>().join(", ")
    );
    let document = Document::create_with(Path::new("big.flesh"), &text).unwrap();
    let studio = Studio::open(document).unwrap();
    let head = &studio.flesh().heads()[0];
    let mut pair = Pair::new(&studio);
    pair.frame.size = [240, 180];
    pair.frame.camera = OrbitCamera::framing((Vec3::new(0.0, 1.5, 0.1), 0.09));
    for yaw in [1.2, 1.4, 1.6, 1.8] {
        pair.frame.camera.yaw = yaw;
        let seen = pixels(&pair.gpu, &pair.old, &pair.frame).unwrap();
        let colors = seen.as_chunks::<4>().0;
        let flesh = colors.iter().filter(|c| c[0] > c[2].saturating_add(14));
        assert!(flesh.count() > 10_000);
        let green = colors.iter().enumerate().filter(|(i, c)| {
            let x = ((i % 240) as f32 + 0.5) / 180.0 - 240.0 / 360.0;
            let y = 0.5 - ((i / 240) as f32 + 0.5) / 180.0;
            let eye = pair.frame.camera.eye();
            let hit = studio.flesh().raycast(eye, pair.frame.camera.ray(x, y));
            // Between the lips it may show.
            let is_lip = |p| (head.inside(p).y + 0.02).abs() < 0.03;
            c[1] > c[0].max(c[2]).saturating_add(10) && !hit.is_some_and(is_lip)
        });
        assert!(green.count() < 5, "from {yaw}");
    }
}
