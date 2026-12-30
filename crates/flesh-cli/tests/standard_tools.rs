//! The standard tools in TypeScript, side by side with what the app does without them.

use std::{
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};

use flesh_cli::plugins::Shelf;
use flesh_creature::Document;
use flesh_kernel::{Brush, Meeting, Recipe, Vec3};
use flesh_plugins::Way;
use flesh_viewport::{
    Brushes, OrbitCamera, Studio, Tool,
    app::{self, App},
    desk::Action,
    hand::{Modifiers, MouseButton, Pen, Point, Sheet},
    shelf::Creature,
};

/// Two arms along a body, so that there is something to fuse, to fatten and to cut.
const HUG: &str = "\
creature hug {
  anatomy {
    bone body {
      points   = [(0, 0, 0), (0, 0.5, 0)]
      radius   = 0.15
      softness = 0.05
    }
    bone arm_left {
      parent   = body.points[1]
      points   = [(0.14, 0, 0), (0.18, -0.25, 0), (0.14, -0.5, 0)]
      radius   = 0.06
      softness = 0.04
    }
    bone arm_right {
      parent   = body.points[1]
      points   = [(-0.14, 0, 0), (-0.18, -0.25, 0), (-0.14, -0.5, 0)]
      radius   = 0.06
      softness = 0.04
    }
  }
}
";

const SIZE: [f64; 2] = [1200.0, 900.0];

fn open(has_plugins: bool) -> App {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let own = [
        std::process::id() as usize,
        COUNT.fetch_add(1, Ordering::Relaxed),
    ];
    let folder = std::env::temp_dir().join(format!("flesh-tools-{}-{}", own[0], own[1]));
    std::fs::create_dir_all(&folder).unwrap();
    let path: PathBuf = folder.join("hug.flesh");
    std::fs::write(&path, HUG).unwrap();
    let studio = Studio::open(Document::open(&path).unwrap()).unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
    let creature = Creature {
        studio,
        path: Some(path),
        is_new: false,
        notices: Vec::new(),
        is_sample: false,
    };
    let mut app = app::start_in(None, creature, camera, true);
    app.set_sheet(Sheet {
        size: SIZE.map(|n| n as u32),
        scale: 1.0,
    });
    if has_plugins {
        app.plug_in(Box::new(Shelf::standard(Way::Thread)));
    }
    app
}

/// Lets the plugin catch up.
fn settle(app: &mut App) {
    app.go_on_to(Instant::now());
    while app.is_plugin_at_work() {
        app.go_on_to(Instant::now());
    }
}

/// All that someone could tell apart.
fn state(app: &App) -> (Option<[String; 2]>, OrbitCamera, bool, bool, Option<String>) {
    let desk = app.desk();
    let (undo, redo) = (desk.can_undo, desk.can_redo);
    let message = desk.message.map(str::to_owned);
    (
        app.studio().contents(),
        app.desk().camera,
        undo,
        redo,
        message,
    )
}

/// The same with the plugins and without, at each of these places.
#[track_caller]
fn same(name: &str, before: &[Action], from: &[Point], by: [f64; 2]) -> usize {
    let none = Modifiers::default();
    let held = [
        none,
        Modifiers {
            control: true,
            ..none
        },
        Modifiers {
            shift: true,
            ..none
        },
        Modifiers { alt: true, ..none },
    ];
    let mut changed = 0;
    for (place, held) in from.iter().flat_map(|at| held.map(|held| (*at, held))) {
        let run = |has_plugins| {
            let mut app = open(has_plugins);
            for action in before {
                app.act(action.clone());
            }
            let start = app.studio().contents();
            app.set_modifiers(held);
            app.moved(place);
            app.go_on_to(Instant::now());
            app.button(MouseButton::Left, true);
            settle_pressed(&mut app);
            for step in 1..=3 {
                let share = f64::from(step) / 3.0;
                app.moved(Point::new(place.x + by[0] * share, place.y + by[1] * share));
                settle_pressed(&mut app);
            }
            app.button(MouseButton::Left, false);
            settle(&mut app);
            app.set_modifiers(none);
            let after = state(&app);
            app.act(Action::Undo);
            let undone = state(&app);
            app.act(Action::Redo);
            (start, after, undone, state(&app))
        };
        let (with, without) = (run(true), run(false));
        assert!(
            with.1.0 == without.1.0,
            "{name} at {place:?}, {held:?}: the creature\n{:?}\n{:?}",
            with.1.0,
            without.1.0
        );
        assert_eq!(with, without, "{name} at {place:?}, {held:?}");
        changed += usize::from(with.0 != with.1.0);
    }
    changed
}

/// Some images go by, as they do while a hand moves.
fn settle_pressed(app: &mut App) {
    for _ in 0..30 {
        app.go_on_to(Instant::now());
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

fn in_window(app: &App, at: Vec3) -> Point {
    let [x, y] = app.desk().camera.locate(at).map(f64::from);
    Point::new(0.5 * SIZE[0] + x * SIZE[1], (0.5 - y) * SIZE[1])
}

fn grid() -> Vec<Point> {
    let app = open(false);
    let joints = app.studio().handles().iter();
    let mut places: Vec<_> = joints
        .map(|joint| in_window(&app, joint.position))
        .collect();
    let middle = in_window(&app, Vec3::new(0.05, 0.3, 0.0));
    places.push(middle);
    places.push(Point::new(80.0, 200.0));
    places
}

#[test]
fn every_standard_tool_is_there() {
    use flesh_viewport::plugged::Plugs;
    let list = Shelf::standard(Way::Thread).list();
    for tool in [Tool::Fat, Tool::Fuse, Tool::Cut] {
        assert!(list.iter().any(|one| one.drives == Some(tool)), "{tool:?}");
    }
}

#[test]
fn fat_all_over() {
    let changed = same("fat", &[Action::Pick(Tool::Fat)], &grid(), [60.0, -20.0]);
    assert!(changed > 0);
}

#[test]
fn fat_in_one_place() {
    let actions = [Action::Pick(Tool::Fat), Action::FattenSpot(true)];
    assert!(same("spot", &actions, &grid(), [60.0, -20.0]) > 0);
}

#[test]
fn guts_stay_as_they_are() {
    let actions = [Action::Pick(Tool::Fat), Action::Stuff(true)];
    let places = &grid()[..2];
    assert!(same("guts", &actions, places, [0.0, 0.0]) > 0);
}

#[test]
fn fuse() {
    let app = open(false);
    let marks = app.studio().meetings();
    let mut places: Vec<_> = marks
        .iter()
        .map(|it: &Meeting| in_window(&app, it.at))
        .collect();
    assert!(!places.is_empty());
    places.push(Point::new(80.0, 200.0));
    assert!(same("fuse", &[Action::Pick(Tool::Fuse)], &places, [0.0, 0.0]) > 0);
}

#[test]
fn cut() {
    assert!(same("cut", &[Action::Pick(Tool::Cut)], &grid(), [0.0, 0.0]) > 0);
}

/// Draws a line down the body and another one over it. Returns the app with both, and how many
/// milliseconds each move of the second one took.
fn sculpt(has_plugins: bool, brush: Brush, strength: f32, has_pen: bool) -> (App, f64) {
    sculpt_in(open(has_plugins), brush, strength, has_pen)
}

fn sculpt_in(mut app: App, brush: Brush, strength: f32, has_pen: bool) -> (App, f64) {
    app.act(Action::Pick(Tool::Sculpt));
    let mut each = 0.0;
    for (brush, strength) in [(Brush::Clay, 1.0), (brush, strength)] {
        let mut brushes = Brushes::default().with(brush, 0.05, strength);
        brushes.tapers = has_pen;
        app.act(Action::Sculpt(brushes));
        // It presses hardest in the middle.
        let pen = |i: usize| {
            has_pen.then(|| Pen {
                pressure: Some(0.1 + 0.8 * (i as f32 * 0.08).sin()),
                is_eraser: false,
            })
        };
        let way = (0..40).map(|i| {
            let along = i as f32 / 40.0;
            let at = Vec3::new(0.06 * (9.0 * along).sin(), 0.45 - 0.35 * along, 0.15);
            in_window(&app, at)
        });
        let way: Vec<_> = way.collect();
        app.set_pen(pen(0));
        app.moved(way[0]);
        app.button(MouseButton::Left, true);
        let start = Instant::now();
        for (i, at) in way.iter().enumerate().skip(1) {
            app.set_pen(pen(i));
            app.moved(*at);
            app.go_on_to(Instant::now());
        }
        app.button(MouseButton::Left, false);
        settle(&mut app);
        each = start.elapsed().as_secs_f64() * 1e3 / way.len() as f64;
    }
    (app, each)
}

/// How far out the skin is at many places.
fn skin(app: &App) -> Vec<f32> {
    let flesh = app.studio().flesh();
    let from = |i: usize| {
        let (x, y) = ((i % 80) as f32 / 80.0 - 0.5, (i / 80) as f32 / 80.0);
        Vec3::new(0.26 * x, 0.02 + 0.46 * y, 1.0)
    };
    (0..6400)
        .map(|i| {
            let hit = flesh.raycast(from(i), -Vec3::Z);
            hit.map_or(0.0, |hit| hit.z)
        })
        .collect()
}

#[test]
fn sculpting() {
    let runs = match std::env::var("FLESH_TIMES") {
        Ok(_) => 4,
        Err(_) => 1,
    };
    for (brush, strength) in [
        (Brush::Clay, 0.6),
        (Brush::Clay, -0.6),
        (Brush::Inflate, 0.8),
        (Brush::Flat, 0.8),
        (Brush::Flat, -0.8),
        (Brush::Crease, 0.8),
        (Brush::Pinch, 0.8),
        (Brush::Smooth, 1.0),
        (Brush::Folds, 0.8),
        (Brush::Bone, 0.8),
    ] {
        // The name of one brush, or "all".
        let only = std::env::var("FLESH_TIMES").unwrap_or("all".into());
        if only != "all" && only != format!("{brush:?}") {
            continue;
        }
        let mut times = [f64::INFINITY; 2];
        let mut apps = [true, false].map(|_| None);
        for _ in 0..runs {
            for (i, has_plugins) in [true, false].into_iter().enumerate() {
                let (app, time) = sculpt(has_plugins, brush, strength, false);
                times[i] = times[i].min(time);
                apps[i] = Some(app);
            }
        }
        let [with, without] = apps.map(Option::unwrap);
        let mut own = with.studio().strokes().iter().flatten();
        // Knuckles are in a row, so the brush for them holds back from no finger.
        let is_right = |recipe: &Recipe| {
            let is_bone = &**recipe.name() == "sculpt-bone";
            recipe.manner().spares != is_bone
        };
        assert!(
            own.all(|scar| scar.recipe().is_some_and(|own| is_right(own))),
            "{brush:?}"
        );
        let both = skin(&with).into_iter().zip(skin(&without));
        let off = both.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        let [time, rust] = times;
        println!("{brush:?} {strength}: {off:.5} off, {time:.2} ms a move, {rust:.2} in Rust");
        assert!(off < 1e-4, "{brush:?} {strength}");
    }
}

/// A stroke can be picked and changed afterward, whoever made it.
#[test]
fn strokes_are_changed_as_before() {
    let apps = [true, false].map(|has_plugins| {
        let (mut app, _) = sculpt(has_plugins, Brush::Inflate, 0.8, false);
        app.act(Action::PickStrokes(true));
        let at = in_window(&app, Vec3::new(0.0, 0.2, 0.15));
        app.moved(at);
        app.button(MouseButton::Left, true);
        app.button(MouseButton::Left, false);
        settle(&mut app);
        assert!(app.studio().has_stroke());
        let mut skins = Vec::new();
        let look = app.desk().brushes;
        // The one below it is as near.
        assert!(matches!(look.picked, Brush::Inflate | Brush::Clay));
        for brushes in [
            look.with(Brush::Inflate, 0.06, 0.5),
            look.with(Brush::Clay, 0.05, -0.4),
            look.with(Brush::Pinch, 0.05, 0.4),
        ] {
            app.act(Action::Sculpt(brushes));
            settle(&mut app);
            let look = app.desk().brushes;
            assert_eq!(look.picked, brushes.picked);
            assert!((look.width() - brushes.width()).abs() < 1e-3);
            skins.push(skin(&app));
        }
        skins
    });
    let [with, without] = apps.map(|skins| skins.concat());
    let both = with.iter().zip(&without);
    let off = both.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(off < 1e-4, "{off}");
}

#[test]
fn a_pen_that_presses_less_makes_less() {
    for brush in [Brush::Clay, Brush::Crease] {
        let [with, without] = [true, false].map(|it| skin(&sculpt(it, brush, 0.8, true).0));
        let hard = skin(&sculpt(false, brush, 0.8, false).0);
        let far = |a: &[f32], b: &[f32]| {
            let both = a.iter().zip(b).map(|(a, b)| (a - b).abs());
            both.fold(0.0, f32::max)
        };
        assert!(far(&with, &hard) > 2e-3, "{brush:?}");
        let off = far(&with, &without);
        println!("{brush:?}: {off:.5} off");
        assert!(off < 1e-4, "{brush:?}: {off}");
    }
}

#[test]
fn the_other_side_gets_the_same() {
    for is_on in [true, false] {
        let [with, without] = [true, false].map(|has_plugins| {
            let mut app = open(has_plugins);
            app.act(Action::Mirror(is_on));
            skin(&sculpt_in(app, Brush::Inflate, 0.8, false).0)
        });
        let both = with.iter().zip(&without);
        let off = both.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(off < 1e-4, "{is_on}: {off}");
        // Rows of 80 places from left to right.
        let sides = with
            .chunks(80)
            .flat_map(|row| (1..40).map(|i| (row[40 - i], row[40 + i])));
        let uneven = sides.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert_eq!(uneven < 1e-3, is_on, "{uneven}");
    }
}
