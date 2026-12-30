//! Brushes that are all TypeScript, and that nothing in here knows about.

use std::{path::Path, time::Instant};

use flesh_cli::plugins::Shelf;
use flesh_creature::Document;
use flesh_kernel::Vec3;
use flesh_plugins::Way;
use flesh_viewport::{
    OrbitCamera, Studio, Tool,
    app::{self, App},
    desk::Action,
    hand::{MouseButton, Point, Sheet},
    shelf::Creature,
};

const SIZE: [f64; 2] = [1200.0, 900.0];

const TENTACLE: &str = "\
creature tentacle {
  anatomy {
    spline arm {
      points = [(0, 0, 0), (0.1, 0.5, 0), (-0.05, 1, 0), (0.1, 1.5, 0)]
      radius = [0.16, 0.13, 0.09, 0.04]
      softness = 0.05
    }
  }
}
";

fn open(text: &str, name: &str) -> App {
    let folder = std::env::temp_dir().join(format!("flesh-brushes-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join(name);
    std::fs::write(&path, text).unwrap();
    let studio = Studio::open(Document::open(&path).unwrap()).unwrap();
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
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/extensions");
    app.plug_in(Box::new(Shelf::open(&[examples], Way::Thread)));
    app
}

fn in_window(app: &App, at: Vec3) -> Point {
    let [x, y] = app.desk().camera.locate(at).map(f64::from);
    Point::new(0.5 * SIZE[0] + x * SIZE[1], (0.5 - y) * SIZE[1])
}

fn settle(app: &mut App) {
    for _ in 0..3 {
        app.go_on_to(Instant::now());
    }
    let start = Instant::now();
    while app.is_plugin_at_work() && start.elapsed().as_secs_f32() < 0.2 {
        app.go_on_to(Instant::now());
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// Draws a line with a tool of the plugin.
fn draw(app: &mut App, tool: &str, way: &[Vec3]) {
    let tools: Vec<_> = app.desk().tools().collect();
    let tool = tools
        .into_iter()
        .find(|it| matches!(it, Tool::Plug(own) if own.about().label == tool))
        .unwrap();
    app.act(Action::Pick(tool));
    let way: Vec<_> = way.iter().map(|at| in_window(app, *at)).collect();
    app.moved(way[0]);
    app.button(MouseButton::Left, true);
    settle(app);
    for ends in way.windows(2) {
        for i in 1..=12 {
            let mix = |a: f64, b: f64| a + (b - a) * f64::from(i) / 12.0;
            app.moved(Point::new(
                mix(ends[0].x, ends[1].x),
                mix(ends[0].y, ends[1].y),
            ));
            settle(app);
        }
    }
    app.button(MouseButton::Left, false);
    while app.is_plugin_at_work() {
        app.go_on_to(Instant::now());
    }
}

#[test]
fn a_brush_nobody_planned_for() {
    let mut app = open(TENTACLE, "tentacle.flesh");
    let before = app.studio().contents().unwrap();
    let way = [0.1, 0.5, 1.0, 1.4].map(|y: f32| Vec3::new(0.05, y, 0.1));
    for (tool, way) in [
        ("Suckers", &way[..]),
        (
            "Melt",
            &[Vec3::new(-0.08, 1.05, 0.05), Vec3::new(0.06, 1.0, 0.1)],
        ),
    ] {
        draw(&mut app, tool, way);
        let said = app.desk().message.map(str::to_owned);
        let after = app.studio().contents().unwrap();
        assert_ne!(after, before, "{tool}: {said:?}");
        let count = app.studio().strokes().len();
        assert_eq!(count, 1, "{tool} is one stroke");
        // It is in the file with all that it does, so the plugin is not needed any more.
        if let Ok(folder) = std::env::var("FLESH_TRY") {
            let text = after.concat();
            std::fs::write(Path::new(&folder).join(format!("{tool}.flesh")), text).unwrap();
        }
        app.act(Action::Undo);
        assert_eq!(app.studio().contents().unwrap(), before, "{tool}");
        app.act(Action::Redo);
        assert_eq!(app.studio().contents().unwrap(), after, "{tool}");
        // It can be picked and made smaller, although the app does not know this brush.
        app.act(Action::Pick(Tool::Sculpt));
        app.act(Action::PickStrokes(true));
        for step in 0..60 {
            let at = way[0].lerp(way[way.len() - 1], step as f32 / 60.0);
            app.moved(in_window(&app, at));
            app.button(MouseButton::Left, true);
            app.button(MouseButton::Left, false);
            if app.studio().has_stroke() {
                break;
            }
        }
        assert!(app.studio().has_stroke(), "{tool}");
        let brushes = app.desk().brushes;
        let smaller = Action::Sculpt(brushes.with(brushes.picked, 0.7 * brushes.width(), 0.5));
        app.answer(vec![smaller], None, false);
        assert_ne!(app.studio().contents().unwrap(), after, "{tool}");
        app.act(Action::Undo);
        assert_eq!(app.studio().contents().unwrap(), after, "{tool}");
        app.act(Action::Undo);
    }
}
