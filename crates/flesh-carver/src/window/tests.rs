use gpui::{Entity, FileDropEvent, TestAppContext, TouchPhase, VisualTestContext, point};
use gpui_component::input::InputState;

use flesh_creature::Clay;
use flesh_viewport::{
    Anatomy, HairWay, Tool, base_clay,
    keymap::{Cap, Keymap, Keys, Role},
    place::Panels,
    prefs::{self, Choices, Folders, Preference},
    settings::About,
};

use super::*;

/// The window without a screen: everything but the creature's picture is real.
fn open(cx: &mut TestAppContext) -> (Entity<Shell>, &mut VisualTestContext) {
    cx.update(set_look);
    let creature = Creature::demo();
    let camera = app::first_view(&creature.studio, false);
    let app = app::start_in(None, creature, camera, true);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(app, window, cx));
    cx.simulate_resize(size(px(1280.0), px(800.0)));
    (shell, cx)
}

fn stroke(key: &str, typed: Option<&str>, held: gpui::Modifiers) -> Keystroke {
    Keystroke {
        modifiers: held,
        key: key.into(),
        key_char: typed.map(str::to_owned),
    }
}

#[test]
fn keys_say_what_they_type() {
    let none = gpui::Modifiers::default();
    let shift = gpui::Modifiers {
        shift: true,
        ..none
    };
    let command = gpui::Modifiers {
        platform: true,
        ..none
    };
    let both = gpui::Modifiers {
        platform: true,
        ..shift
    };
    let character = |text: &str| Some(Key::Character(text.into()));
    assert_eq!(key(&stroke("b", Some("b"), none)), character("b"));
    assert_eq!(key(&stroke("/", Some("?"), shift)), character("?"));
    assert_eq!(key(&stroke("z", None, command)), character("z"));
    assert_eq!(key(&stroke("z", None, both)), character("Z"));
    assert_eq!(key(&stroke("space", Some(" "), none)), Some(Key::Space));
    assert_eq!(
        key(&stroke("f5", None, none)),
        Some(Key::Other("f5".into()))
    );
    assert_eq!(key(&stroke("f23", None, none)), None);
}

/// The same with the sample arm on the table.
fn open_arm(cx: &mut TestAppContext) -> (Entity<Shell>, &mut VisualTestContext) {
    let (shell, cx) = open(cx);
    act(&shell, Action::Demo, cx);
    (shell, cx)
}

fn act(shell: &Entity<Shell>, action: Action, cx: &mut VisualTestContext) {
    shell.update_in(cx, |shell, window, cx| shell.act(action, window, cx));
    cx.run_until_parked();
    wait_for_card(shell, cx);
}

/// Waits until nothing is in front of a creature that was opened. The clock of the tests stands
/// still, but the card goes by the real one.
fn wait_for_card(shell: &Entity<Shell>, cx: &mut VisualTestContext) {
    let start = Instant::now();
    while shell.read_with(cx, |shell, _| shell.app.is_opening()) {
        assert!(start.elapsed() < Duration::from_secs(60), "it never opens");
        std::thread::sleep(Duration::from_millis(20));
        shell.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
    }
}

fn tool(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Tool {
    shell.read_with(cx, |shell, _| shell.app.desk().tool)
}

fn search_keys() -> &'static str {
    if cfg!(target_os = "macos") {
        "cmd-k"
    } else {
        "ctrl-k"
    }
}

fn drag(from: gpui::Point<Pixels>, to: gpui::Point<Pixels>, cx: &mut VisualTestContext) {
    let held = gpui::Modifiers::default();
    cx.simulate_mouse_move(from, None, held);
    cx.simulate_mouse_down(from, MouseButton::Left, held);
    for step in 1..=10 {
        let at = from + (to - from) * (step as f32 / 10.0);
        cx.simulate_mouse_move(at, MouseButton::Left, held);
    }
    cx.simulate_mouse_up(to, MouseButton::Left, held);
}

fn drop_file(path: &std::path::Path, cx: &mut VisualTestContext) {
    let position = point(px(640.0), px(400.0));
    let paths = ExternalPaths([path.to_owned()].into_iter().collect());
    cx.simulate_event(FileDropEvent::Entered { position, paths });
    cx.simulate_event(FileDropEvent::Submit { position });
}

/// Where two joints of the arm are in the window.
fn bone(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> [gpui::Point<Pixels>; 2] {
    shell.update(cx, |shell, _| {
        let [left, top, width, height] = shell.rooms.view();
        let camera = shell.app.frame().0.camera;
        let handles = shell.app.studio().handles();
        [0, 1].map(|i| {
            let [x, y] = camera.locate(handles[i].position);
            let across = left + 0.5 * width + x * height;
            point(px(across), px(top + (0.5 - y) * height))
        })
    })
}

/// Something to lose.
fn sculpt(shell: &Entity<Shell>, cx: &mut VisualTestContext) {
    wait_for_card(shell, cx);
    act(shell, Action::Pick(Tool::Sculpt), cx);
    let [from, to] = bone(shell, cx);
    drag(from + (to - from) * 0.3, from + (to - from) * 0.7, cx);
    assert!(shell.read_with(cx, |shell, _| shell.app.desk().can_undo));
}

#[gpui::test]
fn a_command_is_found_and_run(cx: &mut TestAppContext) {
    let (shell, cx) = open_arm(cx);
    cx.simulate_keystrokes("2");
    assert_eq!(tool(&shell, cx), Tool::Pose);
    cx.simulate_keystrokes(search_keys());
    assert!(shell.read_with(cx, |shell, _| shell.search.is_some()));
    // These would each pick a tool if the field did not have the keyboard.
    cx.simulate_input("sculpt");
    assert_eq!(tool(&shell, cx), Tool::Pose);
    let text = shell.read_with(cx, |shell, cx| {
        let field: &Entity<InputState> = &shell.search.as_ref().unwrap().field;
        field.read(cx).value()
    });
    assert_eq!(text, "sculpt");
    cx.simulate_keystrokes("enter");
    assert_eq!(tool(&shell, cx), Tool::Sculpt);
    assert!(shell.read_with(cx, |shell, _| shell.search.is_none()));
    // The keys work again.
    cx.simulate_keystrokes("2");
    assert_eq!(tool(&shell, cx), Tool::Pose);
}

#[gpui::test]
fn a_mark_can_say_why(cx: &mut TestAppContext) {
    let place = std::env::temp_dir().join(format!("why-{}", std::process::id()));
    let (shell, cx) = open_arm(cx);
    shell.update(cx, |shell, _| shell.app.set_trips(&place));
    let asks = |cx: &mut VisualTestContext| {
        shell.read_with(cx, |shell, _| {
            assert_eq!(shell.app.desk().asks_why.is_some(), shell.note.is_some());
            shell.note.is_some()
        })
    };
    cx.simulate_keystrokes("2");
    cx.simulate_keystrokes("t");
    assert!(!asks(cx));
    cx.simulate_keystrokes("t");
    assert!(asks(cx));
    let text = |cx: &mut VisualTestContext| {
        shell.read_with(cx, |shell, cx| {
            shell
                .note
                .as_ref()
                .unwrap()
                .field
                .read(cx)
                .value()
                .to_string()
        })
    };
    assert_eq!(text(cx), "");
    // These would each pick a tool if the field did not have the keyboard.
    cx.simulate_input("sculpt");
    assert_eq!(text(cx), "sculpt");
    assert_eq!(tool(&shell, cx), Tool::Pose);
    cx.simulate_keystrokes("enter");
    assert!(!asks(cx));
    // The keys work again, so that the next moment can be marked.
    cx.simulate_keystrokes("t t");
    assert!(asks(cx));
    cx.simulate_input("nothing");
    cx.simulate_keystrokes("escape");
    assert!(!asks(cx));
    // A click elsewhere keeps it.
    cx.simulate_keystrokes("t t");
    assert!(asks(cx));
    cx.simulate_input("jumps");
    let beside = point(px(400.0), px(600.0));
    cx.simulate_click(beside, gpui::Modifiers::default());
    assert!(!asks(cx));
    act(&shell, Action::Record(false), cx);

    let mut files = vec![place.clone()];
    let mut all = Vec::new();
    while let Some(path) = files.pop() {
        match std::fs::read_dir(&path) {
            Ok(folder) => files.extend(folder.map(|entry| entry.unwrap().path())),
            Err(_) => all.extend(std::fs::read(&path).unwrap()),
        }
    }
    std::fs::remove_dir_all(&place).unwrap();
    let has = |text: &str| all.windows(text.len()).any(|part| part == text.as_bytes());
    assert_eq!(["sculpt", "jumps", "nothing"].map(has), [true, true, false]);
}

#[gpui::test]
fn the_arrows_go_around_and_escape_closes(cx: &mut TestAppContext) {
    let (shell, cx) = open_arm(cx);
    cx.simulate_keystrokes(search_keys());
    let marked = |cx: &mut VisualTestContext| {
        shell.read_with(cx, |shell, _| shell.search.as_ref().map(|it| it.marked))
    };
    let count = shell.update(cx, |shell, cx| shell.found(cx).len());
    assert!(count > 20);
    cx.simulate_keystrokes("down down up");
    assert_eq!(marked(cx), Some(1));
    cx.simulate_keystrokes("up up");
    assert_eq!(marked(cx), Some(count - 1));
    cx.simulate_keystrokes("down");
    assert_eq!(marked(cx), Some(0));
    cx.simulate_keystrokes("escape");
    assert_eq!(marked(cx), None);
}

#[gpui::test]
fn a_click_beside_the_search_closes_it_and_leaves_the_creature_alone(cx: &mut TestAppContext) {
    let (shell, cx) = open_arm(cx);
    let yaw =
        |cx: &mut VisualTestContext| shell.update(cx, |shell, _| shell.app.frame().0.camera.yaw);
    let before = yaw(cx);
    cx.simulate_keystrokes(search_keys());
    drag(point(px(400.0), px(600.0)), point(px(540.0), px(600.0)), cx);
    assert_eq!(yaw(cx), before);
    cx.simulate_click(point(px(300.0), px(600.0)), Default::default());
    assert!(shell.read_with(cx, |shell, _| shell.search.is_none()));
}

#[gpui::test]
fn the_mouse_turns_and_zooms_the_view(cx: &mut TestAppContext) {
    let (shell, cx) = open_arm(cx);
    let camera =
        |cx: &mut VisualTestContext| shell.update(cx, |shell, _| shell.app.frame().0.camera);
    let start = camera(cx);
    drag(point(px(850.0), px(600.0)), point(px(650.0), px(600.0)), cx);
    let turned = camera(cx);
    assert_ne!(turned.yaw, start.yaw);
    let middle = point(px(640.0), px(400.0));
    cx.simulate_event(ScrollEvent {
        position: middle,
        delta: ScrollDelta::Lines(point(0.0, 1.0)),
        ..Default::default()
    });
    let closer = camera(cx);
    assert!(closer.distance < turned.distance);
    cx.simulate_event(PinchEvent {
        position: middle,
        delta: -0.3,
        modifiers: Default::default(),
        phase: TouchPhase::Moved,
    });
    assert!(camera(cx).distance > closer.distance);
}

#[gpui::test]
fn a_dropped_file_opens_but_not_over_unsaved_work(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let [first, second] = ["first", "second"].map(|name| folder.path().join(name));
    let [first, second] = [first, second].map(|path| path.with_extension("flesh"));
    let (shell, cx) = open_arm(cx);
    let name = |cx: &mut VisualTestContext| {
        shell.read_with(cx, |shell, _| shell.app.desk().name.to_owned())
    };
    for path in [&second, &first] {
        shell.update_in(cx, |shell, window, cx| {
            shell.pick_up(Picked::SaveAs(path.clone()), window, cx);
        });
    }
    assert_eq!(name(cx), "first");
    drop_file(&second, cx);
    assert_eq!(name(cx), "second");

    sculpt(&shell, cx);
    drop_file(&first, cx);
    assert_eq!(name(cx), "second");
    assert!(shell.read_with(cx, |shell, _| shell.app.desk().asks_to_save));
    act(&shell, Action::Discard, cx);
    assert_eq!(name(cx), "first");
}

#[gpui::test]
fn a_file_dropped_on_the_search_opens_too(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("other.flesh");
    let (shell, cx) = open_arm(cx);
    shell.update_in(cx, |shell, window, cx| {
        shell.pick_up(Picked::SaveAs(path.clone()), window, cx);
    });
    act(&shell, Action::Demo, cx);
    cx.simulate_keystrokes(search_keys());
    drop_file(&path, cx);
    let name = shell.read_with(cx, |shell, _| shell.app.desk().name.to_owned());
    assert_eq!(name, "other");
    assert!(shell.read_with(cx, |shell, _| shell.search.is_none()));
}

#[gpui::test]
fn the_window_does_not_close_over_unsaved_work(cx: &mut TestAppContext) {
    let (shell, cx) = open_arm(cx);
    sculpt(&shell, cx);
    assert!(!cx.simulate_close());
    assert!(shell.read_with(cx, |shell, _| shell.app.desk().asks_to_save));
    cx.simulate_keystrokes("escape");
    assert!(!shell.read_with(cx, |shell, _| shell.app.desk().asks_to_save));
    assert!(!shell.read_with(cx, |shell, _| shell.app.is_done()));
}

#[gpui::test]
fn an_untouched_creature_closes_at_once(cx: &mut TestAppContext) {
    let (_shell, cx) = open_arm(cx);
    assert!(cx.simulate_close());
}

#[gpui::test]
fn a_held_file_shows_where_it_can_go(cx: &mut TestAppContext) {
    let (_shell, cx) = open_arm(cx);
    let shows = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        let border = gpui::Hsla::from(tint(OUT));
        cx.update(|window, _| {
            let quads = window.painted_quads();
            quads.iter().any(|quad| quad.border_color == border)
        })
    };
    assert!(!shows(cx));
    let position = point(px(640.0), px(400.0));
    let paths = ExternalPaths([PathBuf::from("some.flesh")].into_iter().collect());
    cx.simulate_event(FileDropEvent::Entered { position, paths });
    assert!(shows(cx));
    cx.simulate_event(FileDropEvent::Exited);
    assert!(!shows(cx));
}

#[gpui::test]
fn a_file_can_be_dropped_on_the_first_card(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("kept.flesh");
    let (shell, cx) = open(cx);
    Creature::demo().studio.save_as(&path).unwrap();
    assert!(shell.read_with(cx, |shell, _| shell.app.desk().choices.is_some()));
    drop_file(&path, cx);
    shell.read_with(cx, |shell, _| {
        assert!(shell.app.desk().choices.is_none());
        assert_eq!(shell.app.desk().name, "kept");
    });
}

#[gpui::test]
fn files_can_be_dropped_right_after_a_key(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("kept.FLESH");
    let picture = folder.path().join("picture.png");
    let (shell, cx) = open_arm(cx);
    Creature::demo().studio.save_as(&path).unwrap();
    cx.simulate_keystrokes("2");
    let position = point(px(640.0), px(400.0));
    // The creature is found among them.
    let paths = ExternalPaths([picture.clone(), path].into_iter().collect());
    cx.simulate_event(FileDropEvent::Entered { position, paths });
    cx.simulate_event(FileDropEvent::Submit { position });
    let name = |cx: &mut VisualTestContext| {
        shell.read_with(cx, |shell, _| shell.app.desk().name.to_owned())
    };
    assert_eq!(name(cx), "kept");
    // Anything else changes nothing, and says why.
    drop_file(&picture, cx);
    assert_eq!(name(cx), "kept");
    assert!(shell.read_with(cx, |shell, _| shell.app.desk().message.is_some()));
}

#[gpui::test]
fn a_file_that_left_the_window_is_forgotten(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("kept.flesh");
    let (shell, cx) = open_arm(cx);
    Creature::demo().studio.save_as(&path).unwrap();
    let position = point(px(640.0), px(400.0));
    let paths = ExternalPaths([path].into_iter().collect());
    cx.simulate_event(FileDropEvent::Entered { position, paths });
    cx.simulate_event(FileDropEvent::Exited);
    cx.simulate_click(position, Default::default());
    let name = shell.read_with(cx, |shell, _| shell.app.desk().name.to_owned());
    assert_eq!(name, "arm");
}

/// All ways to open a creature go through this, so none of them may hold up the window.
#[gpui::test]
fn the_window_goes_on_while_a_creature_opens(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("kept.flesh");
    let (shell, cx) = open(cx);
    Creature::demo().studio.save_as(&path).unwrap();
    let ask = |cx: &mut VisualTestContext| {
        let start = Instant::now();
        shell.update_in(cx, |shell, window, cx| {
            shell.act(Action::Open(path.clone()), window, cx);
        });
        let took = start.elapsed();
        // Its sculpting takes seconds, even on a fast computer.
        assert!(took < Duration::from_millis(500), "{took:?}");
        shell.read_with(cx, |shell, _| {
            assert!(shell.app.is_opening());
            assert!(shell.app.desk().choices.is_none());
        });
    };
    ask(cx);
    // It can be called off, and leads back to what was there.
    shell.update_in(cx, |shell, window, cx| {
        shell.act(Action::StopOpening, window, cx);
    });
    cx.run_until_parked();
    shell.read_with(cx, |shell, _| {
        assert!(!shell.app.is_opening());
        assert!(shell.app.desk().choices.is_none());
        assert_eq!(shell.app.desk().name, "arm");
    });
    ask(cx);
    cx.run_until_parked();
    shell.read_with(cx, |shell, _| {
        assert_eq!(shell.app.desk().name, "kept");
        assert!(!shell.app.studio().is_remaking());
        assert!(!shell.app.desk().show_bones);
    });
}

/// The middle of a tab on the left, and of a row beside the tabs.
fn on_the_bar(shell: &Entity<Shell>, row: usize, is_tab: bool, cx: &mut VisualTestContext) {
    let rooms = shell.read_with(cx, |shell, _| shell.rooms);
    let row = row as f32;
    let at = if is_tab {
        point(rooms.tabs / 2.0, rooms.top + 4.0 + 58.0 * (row + 0.5))
    } else {
        point(rooms.tabs + 40.0, rooms.top + 6.0 + 41.0 * (row + 0.5))
    };
    cx.simulate_click(at.map(px), gpui::Modifiers::default());
    cx.run_until_parked();
}

#[gpui::test]
fn a_slider_follows_the_hand_until_it_lets_go(cx: &mut TestAppContext) {
    let (shell, cx) = open_arm(cx);
    act(&shell, Action::Pick(Tool::Sculpt), cx);
    let width = |cx: &mut VisualTestContext| {
        shell.read_with(cx, |shell, _| shell.app.desk().brushes.width())
    };
    let held = gpui::Modifiers::default();
    let rooms = shell.read_with(cx, |shell, _| shell.rooms);
    let across = px(1280.0 - rooms.side / 2.0);
    // The first slider from the top.
    let from = (90..700)
        .step_by(5)
        .map(|down| point(across, px(down as f32)));
    let from = from.into_iter().find(|at| {
        cx.simulate_mouse_down(*at, MouseButton::Left, held);
        let is_it = shell.read_with(cx, |shell, _| shell.side.is_pulling());
        if !is_it {
            // Somewhere else, so that nothing is clicked.
            cx.simulate_mouse_up(point(px(640.0), px(790.0)), MouseButton::Left, held);
        }
        is_it
    });
    let from = from.expect("there is a slider");
    cx.simulate_mouse_move(from - point(px(60.0), px(0.0)), MouseButton::Left, held);
    let narrow = width(cx);
    // Off the slider it still follows.
    cx.simulate_mouse_move(from + point(px(-300.0), px(200.0)), MouseButton::Left, held);
    assert!(width(cx) < narrow);
    let narrowest = width(cx);
    cx.simulate_mouse_up(from, MouseButton::Left, held);
    cx.simulate_mouse_move(from + point(px(50.0), px(0.0)), None, held);
    assert_eq!(width(cx), narrowest);
}

#[gpui::test]
fn another_tool_shows_its_settings_from_the_top(cx: &mut TestAppContext) {
    let (shell, cx) = open_arm(cx);
    act(&shell, Action::Pick(Tool::Fat), cx);
    cx.run_until_parked();
    let down = |cx: &mut VisualTestContext| shell.read_with(cx, |shell, _| shell.side.scrolled());
    shell.update(cx, |shell, _| shell.side.scroll_to(px(-40.0)));
    assert_eq!(down(cx), px(-40.0));
    act(&shell, Action::Pick(Tool::Mask), cx);
    cx.run_until_parked();
    assert_eq!(down(cx), px(0.0));
}

#[gpui::test]
fn a_tab_takes_the_tool_it_had_last(cx: &mut TestAppContext) {
    let (shell, cx) = open_arm(cx);
    act(&shell, Action::Pick(Tool::Pose), cx);
    let pair = |cx: &mut VisualTestContext| {
        shell.read_with(cx, |shell, _| {
            let entries = crate::bar::entries(&shell.app.desk());
            let on = entries.iter().find(|entry| entry.is_on);
            on.and_then(|entry| entry.pair)
        })
    };
    // Sculpt is the fourth, and so is Clay in its list.
    on_the_bar(&shell, 3, true, cx);
    assert_eq!((tool(&shell, cx), pair(cx)), (Tool::Sculpt, Some(3)));
    on_the_bar(&shell, 4, false, cx);
    assert_eq!((tool(&shell, cx), pair(cx)), (Tool::Sculpt, Some(4)));
    on_the_bar(&shell, 0, true, cx);
    assert_eq!(tool(&shell, cx), Tool::Select);
    on_the_bar(&shell, 3, true, cx);
    assert_eq!((tool(&shell, cx), pair(cx)), (Tool::Sculpt, Some(4)));
}

#[gpui::test]
fn a_size_can_be_typed(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx);
    act(&shell, Action::New(Clay::Torso), cx);
    let height = |cx: &mut VisualTestContext| {
        shell.read_with(cx, |shell, _| shell.app.desk().height.expect("it has one"))
    };
    let type_in = |text: &str, cx: &mut VisualTestContext| {
        // Drawing the creature measures it.
        shell.update(cx, |shell, cx| {
            shell.app.frame();
            shell.side.open(About::Creature);
            cx.notify();
        });
        cx.run_until_parked();
        shell.update_in(cx, |shell, window, cx| shell.type_in("Height", window, cx));
        cx.run_until_parked();
        cx.simulate_keystrokes(if cfg!(target_os = "macos") {
            "cmd-a"
        } else {
            "ctrl-a"
        });
        cx.simulate_input(text);
    };
    type_in("80 m", cx);
    // The letters are not keys for tools.
    let before = tool(&shell, cx);
    cx.simulate_keystrokes("enter");
    assert!((height(cx) - 80.0).abs() < 0.01, "{}", height(cx));
    type_in("3 m", cx);
    cx.simulate_keystrokes("escape");
    assert!((height(cx) - 80.0).abs() < 0.01, "{}", height(cx));
    type_in("2 m", cx);
    assert_eq!(tool(&shell, cx), before);
    // A press on the creature is the end of it too.
    cx.simulate_mouse_down(
        point(px(420.0), px(600.0)),
        MouseButton::Left,
        gpui::Modifiers::default(),
    );
    cx.run_until_parked();
    assert!((height(cx) - 2.0).abs() < 0.01, "{}", height(cx));
}

#[gpui::test]
fn a_new_mask_asks_for_its_name(cx: &mut TestAppContext) {
    let (shell, cx) = open_arm(cx);
    act(&shell, Action::Pick(Tool::Mask), cx);
    act(&shell, Action::AddMask, cx);
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    });
    cx.simulate_input("rust");
    cx.simulate_keystrokes("enter");
    let names = shell.read_with(cx, |shell, _| {
        let masks = shell.app.desk().masks.iter();
        masks.map(|mask| mask.name.to_string()).collect::<Vec<_>>()
    });
    assert!(names.contains(&"rust".to_owned()), "{names:?}");
    // The keys are for the tools again.
    cx.simulate_keystrokes("2");
    assert_eq!(tool(&shell, cx), Tool::Pose);
}

#[gpui::test]
fn a_new_slider_is_named_and_kept(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx);
    act(&shell, Action::New(Clay::Torso), cx);
    act(&shell, Action::NewSlider, cx);
    let input = shell.read_with(cx, |shell, _| {
        let form = shell.side.form.as_ref().expect("it asks for a name");
        form.inputs[0].clone()
    });
    // The keys are for the tools until somebody goes there.
    cx.simulate_keystrokes("4");
    assert_eq!(tool(&shell, cx), Tool::Shape);
    cx.update(|window, cx| input.update(cx, |input, cx| input.focus(window, cx)));
    cx.run_until_parked();
    cx.simulate_input("belly 2");
    assert_eq!(tool(&shell, cx), Tool::Shape);
    let text = cx.read_entity(&input, |input, _| input.value());
    assert_eq!(text, "belly 2");
    act(&shell, Action::CancelSlider, cx);
    assert!(shell.read_with(cx, |shell, _| shell.side.form.is_none()));
}

#[gpui::test]
fn a_setting_that_was_searched_for_is_shown(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx);
    act(&shell, Action::New(Clay::Torso), cx);
    shell.update(cx, |shell, cx| {
        shell.app.frame();
        cx.notify();
    });
    cx.simulate_keystrokes(search_keys());
    cx.simulate_input("height");
    cx.simulate_keystrokes("enter");
    let tab = shell.read_with(cx, |shell, _| shell.side.tab());
    assert_eq!(tab, About::Creature);
}

#[gpui::test]
fn a_menu_works_with_the_mouse_and_with_the_keys(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx);
    act(&shell, Action::New(Clay::Torso), cx);
    let is_open = |cx: &mut VisualTestContext| shell.read_with(cx, |it, _| it.menu.is_some());
    let press = |x: f32, y: f32, cx: &mut VisualTestContext| {
        cx.simulate_click(point(px(x), px(y)), gpui::Modifiers::default());
    };
    let before = tool(&shell, cx);
    // File, and then somewhere on the creature, which only closes it.
    press(25.0, 22.0, cx);
    assert!(is_open(cx));
    press(640.0, 400.0, cx);
    assert!(!is_open(cx));
    assert_eq!(tool(&shell, cx), before);
    // Two to the right is Tools, and the second one there is Cut.
    press(25.0, 22.0, cx);
    cx.simulate_keystrokes("right right");
    cx.simulate_keystrokes("down enter");
    assert!(!is_open(cx));
    assert_eq!(tool(&shell, cx).tab(), flesh_viewport::Tab::Select);
    assert_ne!(tool(&shell, cx), Tool::Select);
    // A shortcut works as ever, and puts the menu away.
    press(25.0, 22.0, cx);
    cx.simulate_keystrokes("2");
    assert!(!is_open(cx));
    assert_eq!(tool(&shell, cx), Tool::Pose);
}

#[gpui::test]
fn the_ball_turns_the_view_and_not_the_creature(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx);
    act(&shell, Action::New(Clay::Torso), cx);
    let look = |cx: &mut VisualTestContext| shell.read_with(cx, |it, _| it.app.desk().camera);
    let before = look(cx);
    let [left, top, ..] = shell.read_with(cx, |it, _| it.rooms_now().ball().expect("room"));
    // Between the ends, and then to the right.
    let start = point(px(left + 80.0), px(top + 76.0));
    drag(start, start + point(px(40.0), px(0.0)), cx);
    let after = look(cx);
    assert!((after.yaw - before.yaw).abs() > 0.3, "{after:?}");
    assert_eq!(after.distance, before.distance);
    assert!(shell.read_with(cx, |it, _| it.app.desk().turns.is_none()));
    assert!(!shell.read_with(cx, |it, _| it.app.desk().can_undo));
}

#[gpui::test]
fn a_creature_starts_with_a_click_on_its_picture(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx);
    shell.read_with(cx, |shell, _| assert!(shell.app.desk().choices.is_some()));
    // It comes first.
    let ball = point(px(370.0), px(240.0));
    cx.simulate_click(ball, gpui::Modifiers::default());
    cx.run_until_parked();
    shell.read_with(cx, |shell, _| {
        let desk = shell.app.desk();
        assert!(desk.choices.is_none());
        assert_eq!(desk.name, "creature");
    });
    // A click beside the card goes back to it, and one on the card does not.
    act(&shell, Action::Choose, cx);
    cx.simulate_click(point(px(700.0), px(110.0)), gpui::Modifiers::default());
    cx.run_until_parked();
    shell.read_with(cx, |shell, _| assert!(shell.app.desk().choices.is_some()));
    cx.simulate_click(point(px(20.0), px(400.0)), gpui::Modifiers::default());
    cx.run_until_parked();
    shell.read_with(cx, |shell, _| assert!(shell.app.desk().choices.is_none()));
}

#[gpui::test]
fn the_graphics_card_is_started_again_twice_a_minute(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx);
    shell.update(cx, |shell, _| {
        let start = std::time::Instant::now();
        let after = |seconds| start + std::time::Duration::from_secs(seconds);
        assert!(shell.may_try_again(after(0)));
        assert!(shell.may_try_again(after(10)));
        assert!(!shell.may_try_again(after(20)));
        assert!(shell.may_try_again(after(90)));
    });
}

/// A point on the line of time, as a share of its frames, with `up` from its bottom.
fn on_line(
    share: f32,
    up: f32,
    shell: &Entity<Shell>,
    cx: &mut VisualTestContext,
) -> gpui::Point<Pixels> {
    let [left, top, width, height] = shell.read_with(cx, |shell, _| shell.rooms.time().unwrap());
    // The padding of the panel, and how far the line stays from its own edges.
    let [start, long] = [left + 6.0 + 14.0, width - 2.0 * 20.0];
    point(px(start + share * long), px(top + height - 6.0 - up))
}

#[gpui::test]
fn a_move_is_made_on_the_timeline(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx);
    act(&shell, Action::Demo, cx);
    let line = |cx: &mut VisualTestContext| {
        shell.read_with(cx, |shell, _| shell.app.desk().timeline.clone())
    };
    let before = shell.read_with(cx, |shell, _| shell.rooms.view());
    cx.simulate_keystrokes("2 n");
    let start = line(cx).expect("the timeline is open");
    // The creature makes room for it.
    let after = shell.read_with(cx, |shell, _| shell.rooms.view());
    let time = shell.read_with(cx, |shell, _| shell.rooms.time);
    assert!(time > 0.0);
    assert_eq!(after[3] + time, before[3]);

    act(&shell, Action::NewMove, cx);
    cx.simulate_keystrokes("i");
    assert_eq!(line(cx).unwrap().keys, [0]);
    let frames = line(cx).unwrap().frames;
    let at = on_line(0.5, 30.0, &shell, cx);
    cx.simulate_click(at, gpui::Modifiers::default());
    assert_eq!(line(cx).unwrap().frame, 0.5 * frames as f32);
    cx.simulate_keystrokes("i");
    assert_eq!(line(cx).unwrap().keys, [0, frames / 2]);

    // Dragging a key moves it, and with Alt it leaves a copy.
    let [from, to] = [0.5, 0.25].map(|share| on_line(share, 13.0, &shell, cx));
    drag(from, to, cx);
    assert_eq!(line(cx).unwrap().keys, [0, frames / 4]);
    cx.simulate_keystrokes("ctrl-z");
    #[cfg(not(target_os = "macos"))]
    assert_eq!(line(cx).unwrap().keys, [0, frames / 2]);

    // How long it takes is typed, and so is its name.
    shell.update_in(cx, |shell, window, cx| shell.type_length(window, cx));
    cx.run_until_parked();
    cx.simulate_input("90");
    cx.simulate_keystrokes("enter");
    assert_eq!(line(cx).unwrap().frames, 90);
    shell.update_in(cx, |shell, window, cx| shell.type_name(window, cx));
    cx.run_until_parked();
    cx.simulate_input("sculpt");
    assert_eq!(tool(&shell, cx), Tool::Pose);
    cx.simulate_keystrokes("escape");
    assert_ne!(&*line(cx).unwrap().name, "sculpt");
    shell.update_in(cx, |shell, window, cx| shell.type_name(window, cx));
    cx.run_until_parked();
    cx.simulate_input("wave");
    cx.simulate_keystrokes("enter");
    assert_eq!(&*line(cx).unwrap().name, "wave");
    assert_eq!(line(cx).unwrap().names.len(), start.names.len() + 1);

    cx.simulate_keystrokes("n");
    assert!(line(cx).is_none());
}

#[gpui::test]
fn a_sign_says_which_edit_layer_is_in_hand(cx: &mut TestAppContext) {
    let (shell, cx) = open_arm(cx);
    let sign = |cx: &mut VisualTestContext| shell.read_with(cx, |shell, _| shell.rooms.sign());
    assert_eq!(sign(cx), None);
    act(&shell, Action::NewLayer, cx);
    assert!(sign(cx).is_some());
    // The plain creature is said as well, once there is something else.
    act(&shell, Action::PickLayer(None), cx);
    assert!(sign(cx).is_some());
    act(&shell, Action::Undo, cx);
    assert_eq!(sign(cx), None);

    // Where the settings are away, there is a way to the list before there is a layer.
    cx.simulate_resize(size(px(640.0), px(420.0)));
    cx.run_until_parked();
    let [left, top, ..] = sign(cx).expect("there is a way to the list");
    let at = point(px(left + 12.0), px(top + 12.0));
    cx.simulate_click(at, gpui::Modifiers::default());
    let [side, tab] = shell.read_with(cx, |shell, _| {
        let is_tool = shell.side.tab() == About::Tool;
        [shell.rooms.side > 0.0, is_tool]
    });
    assert!(
        side && tab,
        "the list is there, and the settings are the same"
    );
    assert_eq!(sign(cx), None);
}

#[gpui::test]
fn one_click_adds_hides_or_fades_an_edit_layer(cx: &mut TestAppContext) {
    let (shell, cx) = open_arm(cx);
    // From the bottom right corner of the list, which is where it hangs.
    let [right, bottom] = shell.read_with(cx, |shell, _| {
        let [width, height] = shell.rooms.window;
        [width, height - shell.rooms.bottom]
    });
    let left = right - 272.0;
    let click = |x: f32, up: f32, cx: &mut VisualTestContext| {
        cx.simulate_click(point(px(x), px(bottom - up)), gpui::Modifiers::default());
        cx.run_until_parked();
    };
    let layers = |cx: &mut VisualTestContext| {
        shell.read_with(cx, |shell, _| {
            let desk = shell.app.desk();
            let in_hand = desk.layer.as_ref().map(|layer| layer.label.clone());
            let states = desk.sliders.iter().filter_map(|slider| slider.layer);
            let states = states.map(|state| state.is_hidden);
            (states.collect::<Vec<_>>(), in_hand)
        })
    };
    let (new, plain, first) = (25.0, 64.0, 98.0);
    let before = layers(cx).0.len();
    click(left + 100.0, new, cx);
    // The button is still there.
    click(left + 100.0, new, cx);
    let (states, in_hand) = layers(cx);
    assert_eq!(states.len(), before + 2);
    let last = in_hand.expect("the new one is in hand");
    click(left + 100.0, plain, cx);
    assert_eq!(layers(cx).1, None);
    // Hiding one does not take it in hand.
    click(left + 28.0, first, cx);
    let (states, in_hand) = layers(cx);
    assert_eq!(states.iter().filter(|is_hidden| **is_hidden).count(), 1);
    assert_eq!(in_hand, None);
    click(left + 28.0, first, cx);
    // Neither does fading it.
    click(right - 75.0, first, cx);
    let faded = shell.read_with(cx, |shell, _| {
        let desk = shell.app.desk();
        let layers = desk.sliders.iter().filter(|slider| slider.layer.is_some());
        layers.filter(|layer| layer.value < 0.9).count()
    });
    assert_eq!((faded, layers(cx).1), (1, None));
    assert!(!shell.read_with(cx, |shell, _| shell.side.is_pulling()));
    // The upper row is the one that was made last.
    click(left + 80.0, first + 34.0, cx);
    assert_eq!(layers(cx).1, Some(last.clone()));
    // Nothing moves when the one in hand is hidden, so the same spot brings it back.
    for is_hidden in [true, false] {
        click(left + 28.0, first + 34.0, cx);
        let (states, in_hand) = layers(cx);
        assert_eq!(states.last(), Some(&is_hidden));
        assert_eq!(in_hand.as_ref(), Some(&last));
    }
    // The menu goes away with a click beside it, and that click does nothing else.
    let is_open = |cx: &mut VisualTestContext| {
        shell.read_with(cx, |shell, _| shell.side.open_layer.is_some())
    };
    click(right - 28.0, first + 34.0, cx);
    assert!(is_open(cx));
    click(left + 100.0, plain, cx);
    assert!(!is_open(cx));
    assert_eq!(layers(cx).1, Some(last));
}

#[gpui::test]
fn a_drag_along_the_stack_goes_down_to_the_bones_and_back(cx: &mut TestAppContext) {
    let (shell, cx) = open_arm(cx);
    let depth = |cx: &mut VisualTestContext| shell.read_with(cx, |shell, _| shell.app.desk().depth);
    let row = |what: Anatomy, cx: &mut VisualTestContext| {
        let [left, top, _, height] = shell.read_with(cx, |shell, _| shell.rooms.stack());
        let from_top = (Anatomy::ALL.len() - 1 - what as usize) as f32 + 0.5;
        point(px(left + 8.0), px(top + height * from_top / 9.0))
    };
    assert_eq!(depth(cx), Anatomy::Clothes);
    let none = gpui::Modifiers::default();
    let left = gpui::MouseButton::Left;
    let [skin, bones] = [Anatomy::Skin, Anatomy::Bones].map(|what| row(what, cx));
    cx.simulate_mouse_down(skin, left, none);
    assert_eq!(depth(cx), Anatomy::Skin);
    // It may slip off to the side.
    let beside = point(bones.x + px(300.0), bones.y);
    cx.simulate_mouse_move(beside, left, none);
    cx.simulate_mouse_up(beside, left, none);
    assert_eq!(depth(cx), Anatomy::Bones);
    cx.simulate_mouse_move(skin, None, none);
    assert_eq!(depth(cx), Anatomy::Bones);
    // A tool for the skin comes back up by itself, so no depth has to be picked first.
    act(&shell, Action::Pick(Tool::Hair), cx);
    assert!(Tool::Hair.works_at(depth(cx)));
}

#[gpui::test]
fn the_menu_knows_whether_the_settings_show(cx: &mut TestAppContext) {
    let (shell, cx) = open_arm(cx);
    for was_open in [true, false, true] {
        shell.update_in(cx, |shell, window, cx| {
            let all = shell.rows(Some(flesh_viewport::commands::Menu::View));
            let shows = |command: &flesh_viewport::commands::Command| {
                matches!(
                    command.shows,
                    Some(flesh_viewport::commands::Sight::Settings)
                )
            };
            let command = all.into_iter().find(shows).unwrap();
            assert_eq!(command.is_on, was_open);
            shell.run(command, window, cx);
        });
        cx.run_until_parked();
        assert_eq!(
            shell.read_with(cx, |shell, _| shell.shows_side()),
            !was_open
        );
    }
}

#[gpui::test]
fn the_timeline_has_all_its_buttons_in_any_window(cx: &mut TestAppContext) {
    let (shell, cx) = open_arm(cx);
    cx.simulate_keystrokes("2 n");
    act(&shell, Action::NewMove, cx);
    cx.simulate_keystrokes("i");
    act(&shell, Action::ShowWeight(true), cx);
    for [width, height] in [
        [1280.0, 800.0],
        [1000.0, 700.0],
        [860.0, 640.0],
        [640.0, 420.0],
    ] {
        cx.simulate_resize(size(px(width), px(height)));
        cx.run_until_parked();
        let places = shell.read_with(cx, |shell, _| shell.time.places.clone());
        places.borrow_mut().clear();
        shell.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        let time = shell.read_with(cx, |shell, _| shell.rooms.time().unwrap());
        let [left, top, wide, high] = time.map(px);
        let mut places = places.borrow().clone();
        // What only keeps the two sides of a row apart may have no room at all.
        places.retain(|at| at.size.height > px(0.0));
        // Play, Loop, the key, Weight, the length, the name and Done.
        assert!(places.len() >= 7, "{width}: {places:?}");
        for (i, at) in places.iter().enumerate() {
            assert!(at.size.width >= px(40.0), "{width}: {at:?}");
            assert!(
                at.left() >= left && at.right() <= left + wide,
                "{width}: {at:?}"
            );
            assert!(
                at.top() >= top && at.bottom() <= top + high,
                "{width}: {at:?}"
            );
            assert!(
                places[..i].iter().all(|other| !other.intersects(at)),
                "{width}: {at:?}"
            );
        }
    }
}

#[gpui::test]
fn hair_and_feathers_grow_and_comb_with_the_mouse(cx: &mut TestAppContext) {
    let (shell, cx) = open_arm(cx);
    let none = gpui::Modifiers::default();
    let hair = |cx: &mut VisualTestContext| {
        shell.read_with(cx, |shell, _| shell.app.studio().all_hair().into_owned())
    };
    let pull = |held: gpui::Modifiers, cx: &mut VisualTestContext| {
        let [from, to] = bone(&shell, cx);
        let along = to - from;
        let from = from + along * 0.5;
        // Off to the side of the limb.
        let to = from + point(-along.y, along.x) * 0.6;
        cx.simulate_mouse_move(from, None, held);
        cx.simulate_mouse_down(from, MouseButton::Left, held);
        for step in 1..=10 {
            let at = from + (to - from) * (step as f32 / 10.0);
            cx.simulate_mouse_move(at, MouseButton::Left, held);
        }
        cx.simulate_mouse_up(to, MouseButton::Left, held);
        cx.run_until_parked();
    };
    let key = gpui::Modifiers {
        control: !cfg!(target_os = "macos"),
        platform: cfg!(target_os = "macos"),
        ..none
    };
    act(&shell, Action::Pick(Tool::Hair), cx);
    for way in [HairWay::Pull, HairWay::Feathers] {
        act(&shell, Action::Hair(way), cx);
        let before = hair(cx).len();
        pull(none, cx);
        assert_eq!(hair(cx).len(), before, "{way:?} without the key");
        pull(key, cx);
        assert!(hair(cx).len() > before, "{way:?} with the key");
    }
    // The brush and the comb need no key.
    act(&shell, Action::Hair(HairWay::Paint), cx);
    let before = hair(cx).len();
    pull(none, cx);
    let grown = hair(cx);
    assert!(grown.len() > before + 3, "{} painted", grown.len() - before);
    act(&shell, Action::Hair(HairWay::Comb), cx);
    pull(none, cx);
    let combed = hair(cx);
    assert_eq!(combed.len(), grown.len());
    assert!(combed != grown, "the comb moved nothing");
}

#[gpui::test]
fn the_keys_at_the_bottom_can_be_clicked(cx: &mut TestAppContext) {
    let (shell, cx) = open_arm(cx);
    cx.simulate_keystrokes("5");
    let held = |cx: &mut VisualTestContext| {
        shell.read_with(cx, |shell, _| {
            shell.app.desk().latched != Default::default()
        })
    };
    let command = shell.read_with(cx, |shell, _| {
        let ways = flesh_viewport::help::help(&shell.app.desk()).ways;
        ways[0].clone()
    });
    // The first key is at the left end of the second row.
    let at = point(px(30.0), px(785.0));
    cx.simulate_click(at, gpui::Modifiers::default());
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.app.desk().latched),
        command.held
    );
    cx.simulate_click(at, gpui::Modifiers::default());
    assert!(!held(cx));
    cx.simulate_click(at, gpui::Modifiers::default());
    cx.simulate_keystrokes("2");
    assert!(!held(cx), "another tool starts afresh");
}

#[gpui::test]
fn the_help_card_never_covers_the_creature_where_there_is_room(cx: &mut TestAppContext) {
    let (shell, cx) = open_arm(cx);
    for [width, height] in [[1920.0, 1080.0], [1280.0, 800.0], [640.0, 420.0]] {
        cx.simulate_resize(size(px(width), px(height)));
        cx.run_until_parked();
        let before = shell.read_with(cx, |shell, _| shell.rooms.view());
        cx.simulate_keystrokes("f1");
        let (rooms, is_open) =
            shell.read_with(cx, |shell, _| (shell.rooms, shell.app.desk().has_help_open));
        assert!(is_open);
        let [left, top, wide, high] = rooms.help().unwrap();
        assert!(
            left >= 0.0 && left + wide <= width,
            "{width}: {left} {wide}"
        );
        assert!(top + high <= height, "{width}: {top} {high}");
        if width >= 1280.0 {
            let view = rooms.view();
            assert!(
                view[0] >= left + wide && view[2] >= 300.0,
                "{width}: {view:?}"
            );
        }
        cx.simulate_keystrokes("escape");
        let after = shell.read_with(cx, |shell, _| shell.rooms.view());
        assert_eq!(before, after);
    }
}

fn preferences(shell: &Entity<Shell>, cx: &mut VisualTestContext) {
    let keys = if cfg!(target_os = "macos") {
        "cmd-,"
    } else {
        "ctrl-,"
    };
    cx.simulate_keystrokes(keys);
    assert!(shell.read_with(cx, |shell, _| shell.preferences.is_some()));
}

/// The key that a command has now.
fn has_key(shell: &Entity<Shell>, id: &str, cx: &mut VisualTestContext) -> Option<String> {
    shell.read_with(cx, |shell, _| {
        let entries = shell.app.entries();
        let entry = entries.iter().find(|entry| entry.id == id).unwrap();
        entry.command.keys.first().map(|keys| keys.label())
    })
}

fn wait_for(shell: &Entity<Shell>, id: &str, cx: &mut VisualTestContext) {
    shell.update_in(cx, |shell, window, cx| {
        shell.wait_for(id.to_owned(), window, cx);
    });
    cx.run_until_parked();
}

#[gpui::test]
fn a_key_is_changed_by_pressing_the_new_one(cx: &mut TestAppContext) {
    let (shell, cx) = open_arm(cx);
    cx.simulate_keystrokes("2");
    preferences(&shell, cx);
    // Typing goes to the search, and to no tool.
    cx.simulate_input("sculpt");
    assert_eq!(tool(&shell, cx), Tool::Pose);
    wait_for(&shell, "tool-sculpt", cx);
    cx.simulate_keystrokes("f9");
    assert_eq!(has_key(&shell, "tool-sculpt", cx).as_deref(), Some("F9"));
    assert_eq!(tool(&shell, cx), Tool::Pose);
    cx.simulate_keystrokes("escape");
    assert!(shell.read_with(cx, |shell, _| shell.preferences.is_none()));
    cx.simulate_keystrokes("f9");
    assert_eq!(tool(&shell, cx), Tool::Sculpt);
}

#[gpui::test]
fn a_key_that_is_taken_is_only_taken_after_a_yes(cx: &mut TestAppContext) {
    let (shell, cx) = open_arm(cx);
    preferences(&shell, cx);
    let sculpt = has_key(&shell, "tool-sculpt", cx).unwrap();
    let pose = has_key(&shell, "tool-pose", cx);
    for says_yes in [false, true] {
        wait_for(&shell, "tool-pose", cx);
        cx.simulate_keystrokes(&sculpt.to_lowercase());
        shell.read_with(cx, |shell, _| {
            let page = shell.preferences.as_ref().unwrap();
            assert_eq!(page.clash_with(), ["Tool: Sculpt"]);
        });
        assert_eq!(has_key(&shell, "tool-pose", cx), pose);
        shell.update_in(cx, |shell, window, cx| shell.settle(says_yes, window, cx));
    }
    assert_eq!(has_key(&shell, "tool-pose", cx), Some(sculpt.clone()));
    assert_ne!(has_key(&shell, "tool-sculpt", cx), Some(sculpt.clone()));
    // Back to how it was, which takes it from nothing.
    shell.update_in(cx, |shell, window, cx| {
        shell.reset_key("tool-pose", window, cx);
    });
    assert_eq!(has_key(&shell, "tool-pose", cx), pose);
    assert_eq!(has_key(&shell, "tool-sculpt", cx), Some(sculpt));
}

#[gpui::test]
fn escape_goes_back_one_step_at_a_time(cx: &mut TestAppContext) {
    let (shell, cx) = open_arm(cx);
    preferences(&shell, cx);
    let before = has_key(&shell, "undo", cx);
    wait_for(&shell, "undo", cx);
    cx.simulate_keystrokes("escape");
    assert_eq!(has_key(&shell, "undo", cx), before);
    assert!(shell.read_with(cx, |shell, _| shell.preferences.is_some()));
    cx.simulate_keystrokes("escape");
    assert!(shell.read_with(cx, |shell, _| shell.preferences.is_none()));
}

#[gpui::test]
fn escape_goes_back_from_the_export(cx: &mut TestAppContext) {
    let (shell, cx) = open_arm(cx);
    preferences(&shell, cx);
    shell.update_in(cx, |shell, window, cx| shell.ask_what_to_export(window, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    assert!(shell.read_with(cx, |shell, _| shell.preferences.is_some()));
    cx.simulate_keystrokes("escape");
    assert!(shell.read_with(cx, |shell, _| shell.preferences.is_none()));
}

/// What a file would change, and it stays that way until a yes.
#[gpui::test]
fn an_import_waits_for_a_yes_and_can_be_undone(cx: &mut TestAppContext) {
    let (shell, cx) = open_arm(cx);
    preferences(&shell, cx);
    let before = has_key(&shell, "tool-sculpt", cx);
    let mut keymap = Keymap::default();
    keymap.set("tool-sculpt", vec![Keys::parse("F9").unwrap()]);
    let choices = Choices {
        keymap,
        ..Choices::default()
    };
    let name = format!("flesh-import-{}.toml", std::process::id());
    let path = std::env::temp_dir().join(name);
    std::fs::write(&path, prefs::exported(&choices, None)).unwrap();
    for says_yes in [false, true] {
        shell.update_in(cx, |shell, window, cx| {
            shell.app.read_prefs(&path);
            shell.follow(window, cx);
        });
        cx.run_until_parked();
        assert!(shell.read_with(cx, |shell, _| shell.app.import().is_some()));
        assert_eq!(has_key(&shell, "tool-sculpt", cx), before);
        if says_yes {
            let taken = Preference::Take(Box::new(choices.clone()));
            act(&shell, Action::Prefer(taken), cx);
        } else {
            cx.simulate_keystrokes("escape");
        }
        assert!(shell.read_with(cx, |shell, _| shell.app.import().is_none()));
    }
    assert_eq!(has_key(&shell, "tool-sculpt", cx).as_deref(), Some("F9"));
    act(&shell, Action::Prefer(Preference::Undo), cx);
    assert_eq!(has_key(&shell, "tool-sculpt", cx), before);
    std::fs::remove_file(path).unwrap();
}

#[gpui::test]
fn a_key_to_hold_is_changed_by_holding_the_new_one(cx: &mut TestAppContext) {
    let (shell, cx) = open_arm(cx);
    preferences(&shell, cx);
    wait_for(&shell, "make", cx);
    cx.simulate_modifiers_change(gpui::Modifiers {
        alt: true,
        ..gpui::Modifiers::default()
    });
    cx.simulate_modifiers_change(gpui::Modifiers::default());
    let caps = shell.read_with(cx, |shell, _| {
        let keymap = shell.app.desk().keymap;
        [keymap.cap(Role::Make), keymap.cap(Role::Opposite)]
    });
    assert_eq!(caps, [Cap::Alt, Cap::Ctrl]);
}

/// All of the page can be reached in the smallest window.
#[gpui::test]
fn the_preferences_fit_any_window(cx: &mut TestAppContext) {
    let (shell, cx) = open_arm(cx);
    preferences(&shell, cx);
    for (width, height) in [(1600.0, 1000.0), (640.0, 420.0)] {
        cx.simulate_resize(size(px(width), px(height)));
        cx.run_until_parked();
        let places = shell.read_with(cx, |shell, _| shell.preferences.as_ref().unwrap().places());
        // Export, Import, Undo, Reset all, what is between, and Close.
        assert_eq!(places.len(), 6);
        for at in places {
            let end = at.bottom_right();
            assert!(
                at.left() >= px(0.0) && at.top() >= px(0.0),
                "{width}: {at:?}"
            );
            assert!(end.x <= px(width) && end.y <= px(height), "{width}: {at:?}");
        }
    }
}

/// One drag is one change, the creature shows it at once, and Undo takes it back.
#[gpui::test]
fn the_base_clay_follows_a_drag_and_can_be_undone(cx: &mut TestAppContext) {
    let (shell, cx) = open_arm(cx);
    let clay = |cx: &mut VisualTestContext| shell.read_with(cx, |shell, _| shell.app.desk().clay);
    let page =
        |cx: &mut VisualTestContext| shell.read_with(cx, |shell, _| shell.preferences.is_some());
    for (width, height) in [(1600.0, 1000.0), (640.0, 420.0)] {
        cx.simulate_resize(size(px(width), px(height)));
        shell.update_in(cx, |shell, window, cx| shell.open_base_clay(window, cx));
        cx.run_until_parked();
        assert_eq!(clay(cx), base_clay::STANDARD);
        let places = shell.read_with(cx, |shell, _| shell.preferences.as_ref().unwrap().places());
        assert_eq!(places.len(), 3);
        for at in &places {
            let end = at.bottom_right();
            assert!(at.left() >= px(0.0) && at.top() >= px(0.0), "{at:?}");
            assert!(end.x <= px(width) && end.y <= px(height), "{at:?}");
        }
        // Up from the buttons, over the bar with the hues, into the square.
        let from = point(places[1].center().x, places[0].top() - px(80.0));
        cx.simulate_mouse_down(from, MouseButton::Left, Default::default());
        let first = clay(cx);
        assert_ne!(first, base_clay::STANDARD);
        cx.simulate_mouse_move(
            from + point(px(40.0), px(-20.0)),
            MouseButton::Left,
            Default::default(),
        );
        assert_ne!(clay(cx), first);
        cx.simulate_mouse_up(from, MouseButton::Left, Default::default());
        act(&shell, Action::Prefer(Preference::Undo), cx);
        assert_eq!(clay(cx), base_clay::STANDARD);
        cx.simulate_keystrokes("escape");
        assert!(page(cx));
        cx.simulate_keystrokes("escape");
        assert!(!page(cx));
    }
}

#[gpui::test]
fn what_was_open_and_folded_comes_back(cx: &mut TestAppContext) {
    let (shell, cx) = open_arm(cx);
    shell.update(cx, |shell, _| {
        shell.folds.side = Some(true);
        shell.side.fold(vec!["Pose".into()]);
        shell.bar.pin_all(Some(vec!["Cut".into()]));
        shell.app.answer(vec![Action::OpenHelp(true)], None, false);
        shell.keep_panels();
        // As at a new start.
        shell.folds = Folds::default();
        shell.side.fold(Vec::new());
        shell.bar.pin_all(None);
        shell.app.answer(vec![Action::OpenHelp(false)], None, false);
        shell.put_panels();
        assert_eq!(shell.folds.side, Some(true));
        assert_eq!(shell.side.folded(), ["Pose"]);
        assert_eq!(shell.bar.own_pins(), Some(vec!["Cut".into()]));
        assert!(shell.app.desk().has_help_open);
    });
}

/// Also in the window that is open already, which would write down its own otherwise.
#[gpui::test]
fn pinned_tools_come_along_with_an_import(cx: &mut TestAppContext) {
    let (shell, cx) = open_arm(cx);
    let pins = |cx: &mut VisualTestContext| shell.read_with(cx, |shell, _| shell.bar.own_pins());
    let before = pins(cx);
    let panels = Panels {
        pins: Some(vec!["Cut".into()]),
        ..Panels::default()
    };
    let choices = Choices::default();
    let name = format!("flesh-pins-{}.toml", std::process::id());
    let path = std::env::temp_dir().join(name);
    let text = prefs::exported(&choices, Some((&Folders::default(), &panels)));
    std::fs::write(&path, text).unwrap();
    preferences(&shell, cx);
    shell.update_in(cx, |shell, window, cx| {
        shell.app.read_prefs(&path);
        shell.follow(window, cx);
    });
    cx.run_until_parked();
    let taken = Preference::Take(Box::new(choices));
    act(&shell, Action::Prefer(taken), cx);
    cx.run_until_parked();
    assert_eq!(pins(cx), panels.pins);
    act(&shell, Action::Prefer(Preference::Undo), cx);
    cx.run_until_parked();
    assert_eq!(pins(cx), before);
    std::fs::remove_file(path).unwrap();
}

#[gpui::test]
fn the_version_can_be_copied(cx: &mut TestAppContext) {
    let (shell, cx) = open(cx);
    for wide in [1280.0, 640.0] {
        cx.simulate_resize(size(px(wide), px(420.0f32.max(wide / 1.6))));
        shell.update(cx, Shell::show_about);
        cx.run_until_parked();
        let report = shell.read_with(cx, |shell, _| shell.report());
        assert!(report.contains(env!("CARGO_PKG_VERSION")), "{report}");
        cx.simulate_keystrokes("escape");
        assert!(!shell.read_with(cx, |shell, _| shell.shows_about));
    }
}
