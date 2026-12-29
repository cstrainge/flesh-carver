use super::*;
use crate::{
    Tool,
    app::{Picked, tests::table},
    desk::Action,
    hand::{Key, Modifiers, MouseButton, Point},
};

/// Does what a window does for an image.
fn image(app: &mut App) {
    app.go_on_to(Instant::now());
    let brush = app.desk().ring.map(|ring| ring.at);
    app.set_brush(brush);
    app.answer(Vec::new(), None, false);
    app.frame();
    app.changed();
    app.next_change(Instant::now());
    app.drawn();
}

fn ask(app: &mut App, action: Action) {
    app.answer(vec![action], None, false);
    image(app);
    app.wait_for_creature();
}

fn drag(app: &mut App, from: [f64; 2], to: [f64; 2]) {
    app.moved(Point::new(from[0], from[1]));
    image(app);
    app.button(MouseButton::Left, true);
    for step in 1..=6 {
        let at = [0, 1].map(|i| from[i] + f64::from(step) / 6.0 * (to[i] - from[i]));
        app.moved(Point::new(at[0], at[1]));
        image(app);
    }
    app.button(MouseButton::Left, false);
    image(app);
}

fn press(app: &mut App, key: &str, control: bool) {
    app.set_modifiers(Modifiers {
        control,
        ..Modifiers::default()
    });
    app.key(Key::Character(key.into()));
    app.set_modifiers(Modifiers::default());
    image(app);
}

/// A new creature, and a folder for its trips.
fn begin() -> (App, Folder) {
    let place = Folder::new().unwrap();
    let mut app = table();
    app.set_trips(&place.0);
    (app, place)
}

/// Goes on the whole trip. Returns where it went astray.
fn go(replay: &mut Replay) -> Vec<[String; 2]> {
    let mut strayed = Vec::new();
    while let Some(went) = replay.step() {
        strayed.extend(went.unwrap().strayed);
    }
    strayed
}

fn texts(app: &App) -> [String; 2] {
    app.studio().contents().unwrap()
}

/// Where a joint is in the window.
fn joint(app: &mut App, handle: usize) -> [f64; 2] {
    let frame = app.frame().0;
    let [x, y] = frame.camera.locate(app.studio().handles()[handle].position);
    let [width, height] = frame.size.map(f64::from);
    [
        0.5 * width + f64::from(x) * height,
        (0.5 - f64::from(y)) * height,
    ]
}

/// Drags from a joint by so many pixels, which has to do something.
fn pull(app: &mut App, handle: usize, by: [f64; 2]) {
    let before = texts(app);
    let from = joint(app, handle);
    drag(app, from, [from[0] + by[0], from[1] + by[1]]);
    assert_ne!(texts(app), before, "it did nothing");
}

#[test]
fn a_trip_ends_with_the_same_creature() {
    let (mut app, _place) = begin();
    // What was done before is only known by what came of it.
    app.act(Action::Pick(Tool::Stretch));
    pull(&mut app, 3, [0.0, -40.0]);
    app.act(Action::Record(true));
    assert_eq!(app.desk().records, Some(0));

    ask(&mut app, Action::Pick(Tool::Stretch));
    pull(&mut app, 2, [0.0, 25.0]);
    ask(&mut app, Action::Pick(Tool::Sculpt));
    pull(&mut app, 1, [40.0, 20.0]);
    // Turns the view.
    drag(&mut app, [100.0, 100.0], [300.0, 140.0]);
    press(&mut app, "t", false);
    assert_eq!(app.desk().records, Some(1));
    press(&mut app, "t", false);
    assert_eq!(app.desk().asks_why, Some(1));
    ask(&mut app, Action::SayWhy("it jumps".into()));
    assert_eq!(app.desk().asks_why, None);
    ask(&mut app, Action::Pick(Tool::Pose));
    pull(&mut app, 3, [60.0, 20.0]);
    press(&mut app, "z", true);
    ask(&mut app, Action::Pick(Tool::Scar));
    pull(&mut app, 2, [20.0, 60.0]);
    let text = texts(&app);
    let camera = app.frame().0.camera;
    let path = app.finish_trip();

    let mut replay = Replay::open(&path).unwrap();
    assert_ne!(replay.start.table.texts, text);
    let strayed = go(&mut replay);
    assert!(strayed.is_empty(), "{strayed:?}");
    assert_eq!(texts(&replay.app), text);
    assert_eq!(replay.app.frame().0.camera, camera);
    assert!(fs::read_to_string(&path).unwrap().contains("it jumps"));
}

#[test]
fn undoing_what_came_before_is_noticed_and_made_good() {
    let (mut app, _place) = begin();
    app.act(Action::Pick(Tool::Scar));
    pull(&mut app, 1, [40.0, 20.0]);
    let before = texts(&app);
    app.act(Action::Record(true));
    press(&mut app, "z", true);
    assert_ne!(texts(&app), before);
    pull(&mut app, 2, [40.0, 20.0]);
    let last = texts(&app);
    let path = app.finish_trip();

    let mut replay = Replay::open(&path).unwrap();
    assert_eq!(go(&mut replay).len(), 1);
    assert_eq!(difference(&last, &texts(&replay.app)), None);
}

#[test]
fn another_creature_comes_along_and_nothing_is_written() {
    let (mut app, place) = begin();
    let own = place.0.join("fang.flesh");
    app.pick_up(Picked::SaveAs(own.clone()));
    app.act(Action::Record(true));
    ask(&mut app, Action::New(flesh_creature::Clay::Ball));
    ask(&mut app, Action::Pick(Tool::Stretch));
    pull(&mut app, 0, [100.0, -150.0]);
    ask(&mut app, Action::New(flesh_creature::Clay::Torso));
    assert!(app.asks_to_save());
    ask(&mut app, Action::Discard);
    ask(&mut app, Action::Open(own.clone()));
    ask(&mut app, Action::Pick(Tool::Sculpt));
    pull(&mut app, 1, [40.0, 20.0]);
    ask(&mut app, Action::Save);
    assert!(!app.is_unsaved());
    let text = texts(&app);
    let path = app.finish_trip();
    let all = fs::read_to_string(&path).unwrap();
    let parent = place.0.to_string_lossy().into_owned();
    assert!(!all.contains(&parent), "where files are is private");

    fs::write(&own, "mine").unwrap();
    let mut replay = Replay::open(&path).unwrap();
    let strayed = go(&mut replay);
    assert!(strayed.is_empty(), "{strayed:?}");
    assert_eq!(texts(&replay.app), text);
    assert!(!replay.app.asks_to_save() && !replay.app.is_unsaved());
    assert_eq!(fs::read_to_string(&own).unwrap(), "mine");
}

#[test]
fn a_mark_starts_a_recording_and_one_that_was_cut_off_can_be_read() {
    let (mut app, _place) = begin();
    app.act(Action::Pick(Tool::Stretch));
    let [x, y] = joint(&mut app, 1);
    app.moved(Point::new(x, y));
    app.button(MouseButton::Left, true);
    app.moved(Point::new(x + 40.0, y));
    press(&mut app, "t", false);
    assert_eq!(app.desk().records, Some(1));
    assert!(app.shutter().is_some() && app.shutter().is_none());
    let path = app.finish_trip();
    // As if the power had gone in the middle of a line.
    let all = fs::read(&path).unwrap();
    fs::write(&path, &all[..all.len() - 5]).unwrap();
    let mut replay = Replay::open(&path).unwrap();
    let steps: Vec<_> = std::iter::from_fn(|| replay.step()).collect();
    assert!(steps.last().unwrap().is_err());
    let is_mark = |went: &&Went| matches!(went.line.step, Step::Marked(1));
    assert_eq!(steps.iter().flatten().filter(is_mark).count(), 1);
}

#[test]
fn a_mark_in_the_middle_of_a_drag_leaves_it_alone() {
    let (mut app, _place) = begin();
    app.act(Action::Record(true));
    ask(&mut app, Action::Pick(Tool::Stretch));
    let [x, y] = joint(&mut app, 1);
    app.moved(Point::new(x, y));
    app.button(MouseButton::Left, true);
    app.moved(Point::new(x + 40.0, y));
    press(&mut app, "t", false);
    assert!(app.is_dragging() && app.desk().records == Some(1));
    let path = app.finish_trip();
    let mut replay = Replay::open(&path).unwrap();
    assert!(go(&mut replay).is_empty());
    assert!(replay.app.is_dragging());
}

#[test]
fn rounding_is_no_difference_and_anything_else_is() {
    assert!(is_alike("bone a (0.123, -4)", "bone a (0.1231, -4)"));
    assert!(!is_alike("bone a (0.123, -4)", "bone a (0.133, -4)"));
    assert!(!is_alike("bone a (0.123, -4)", "bone b (0.123, -4)"));
    assert!(!is_alike("bone a", "bone a 1"));
}

/// Recording must not be felt. This prints what it costs.
#[test]
#[ignore = "it measures"]
fn how_long_it_takes_to_hear_a_move() {
    for is_recorded in [false, true] {
        let (mut app, _place) = begin();
        if is_recorded {
            app.act(Action::Record(true));
        }
        // Beside the creature, so that it only turns the view.
        app.moved(Point::new(5.0, 5.0));
        app.button(MouseButton::Left, true);
        let began = Instant::now();
        for i in 0..100_000 {
            app.moved(Point::new(f64::from(i % 700), 5.0));
        }
        let each = began.elapsed() / 100_000;
        eprintln!("each move takes {each:?}, recorded: {is_recorded}");
    }
}
