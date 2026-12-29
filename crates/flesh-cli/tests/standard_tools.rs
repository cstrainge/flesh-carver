//! The standard tools in TypeScript, side by side with what the app does without them.

use std::{
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};

use flesh_cli::plugins::Shelf;
use flesh_creature::Document;
use flesh_kernel::Meeting;
use flesh_plugins::Way;
use flesh_viewport::{
    OrbitCamera, Studio, Tool,
    app::{self, App},
    desk::Action,
    hand::{Modifiers, MouseButton, Point, Sheet},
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

fn in_window(app: &App, at: flesh_kernel::Vec3) -> Point {
    let [x, y] = app.desk().camera.locate(at).map(f64::from);
    Point::new(0.5 * SIZE[0] + x * SIZE[1], (0.5 - y) * SIZE[1])
}

fn grid() -> Vec<Point> {
    let app = open(false);
    let joints = app.studio().handles().iter();
    let mut places: Vec<_> = joints
        .map(|joint| in_window(&app, joint.position))
        .collect();
    let middle = in_window(&app, flesh_kernel::Vec3::new(0.05, 0.3, 0.0));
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
