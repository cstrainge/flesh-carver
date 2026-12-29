//! What is set comes back as it was set: right away, and after saving and opening again.
//!
//! `FLESH_STEADY` names another creature to try, besides the sample arm.

use std::{fs, path::Path, time::Instant};

use super::{App, first_view, start_in};
use crate::{
    desk::Action,
    settings::{self, Setting},
    shelf::Creature,
    tools::{Dial, Tool},
};

/// Works on some limbs at odd strengths, so that what is set goes through all of it.
fn with_sliders(text: &str, limbs: &[String]) -> String {
    let [a, b, ..] = limbs else {
        panic!("too few limbs");
    };
    let sliders = format!(
        "  sliders {{
    odd {{
      value = 0.37
      {a}.radius *= 1.37
      {b}.stretch *= 1.13
    }}
    under {{
      value = -0.83
      {b}.radius *= 1.21
      {a}.turn += [(0, 0, 0), (7deg, 0, 13deg)]
    }}
  }}
"
    );
    let at = text.find("  anatomy {").unwrap();
    format!("{}{sliders}{}", &text[..at], &text[at..])
}

fn open(path: &Path) -> App {
    let creature = Creature::open(path, &[]).unwrap();
    let camera = first_view(&creature.studio, false);
    let mut app = start_in(None, creature, camera, true);
    app.act(Action::Pick(Tool::Select));
    app.go_on_to(Instant::now());
    app.frame();
    app
}

fn act(app: &mut App, action: Action) {
    app.answer(vec![action], None, false);
    app.go_on_to(Instant::now());
    app.frame();
}

fn save(app: &mut App) {
    act(app, Action::Save);
    assert!(!app.is_unsaved(), "{:?}", app.save_error);
}

/// The creatures to try, with the names of some of their limbs.
fn creatures(test: &str) -> Vec<(std::path::PathBuf, Vec<String>)> {
    let arm = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/arm.flesh");
    let other = std::env::var_os("FLESH_STEADY").map(Into::into);
    let folder = std::env::temp_dir().join(format!("typed-{test}-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let copy = |from: std::path::PathBuf| {
        let app = open(&from);
        let names = (0..app.studio.handles().len()).map(|i| app.studio.handle_name(i));
        let limbs: Vec<_> = names
            .filter_map(|name| name.strip_suffix(".2"))
            .map(str::to_owned)
            .take(4)
            .collect();
        let to = folder.join(from.file_name().unwrap());
        fs::write(
            &to,
            with_sliders(&fs::read_to_string(&from).unwrap(), &limbs),
        )
        .unwrap();
        (to, limbs)
    };
    std::iter::once(arm).chain(other).map(copy).collect()
}

fn height(app: &App) -> String {
    let groups = settings::groups(&app.desk());
    let mut all = groups.iter().flat_map(|group| &group.settings);
    let found = all.find_map(|setting| match setting {
        Setting::Text { label, value, .. } if *label == "Height" => Some(value.clone()),
        _ => None,
    });
    found.expect("there is a height")
}

#[test]
fn a_height_comes_back_as_it_was_typed() {
    for (path, _) in creatures("height") {
        let mut app = open(&path);
        for typed in [
            "22.5 mm",
            "0.37 mm",
            "1234.5 mm",
            "185.25 cm",
            "1.855 m",
            "22.55 in",
            "6.25 ft",
            "80.125 m",
        ] {
            let unit = typed
                .split(' ')
                .nth(1)
                .and_then(flesh_creature::Unit::from_name);
            act(&mut app, Action::Unit(unit));
            act(&mut app, Action::Height(typed.to_owned()));
            assert_eq!(height(&app), typed);
            // Leaving the field with what it shows is no change either.
            save(&mut app);
            let text = fs::read_to_string(&path).unwrap();
            for _ in 0..3 {
                app = open(&path);
                assert_eq!(height(&app), typed);
                let shown = height(&app);
                act(&mut app, Action::Height(shown));
                save(&mut app);
            }
            assert_eq!(fs::read_to_string(&path).unwrap(), text, "{typed}");
        }
    }
}

fn dials(app: &App) -> Vec<Dial> {
    app.desk().dials.clone()
}

/// How far each dial goes depends on where it was when its limb was picked.
fn values(app: &App) -> Vec<(String, f32)> {
    let dials = dials(app).into_iter();
    dials.map(|dial| (dial.label, dial.value)).collect()
}

#[test]
fn a_dial_comes_back_as_it_was_set() {
    for (path, limbs) in creatures("dials") {
        for joint in limbs
            .iter()
            .flat_map(|l| [format!("{l}.1"), format!("{l}.2")])
        {
            for is_whole in [false, true] {
                let pick = |app: &mut App| {
                    let at = app.studio.handle_named(&joint);
                    app.select(at);
                    app.is_whole = is_whole;
                };
                let mut app = open(&path);
                // With it, what is in the middle cannot hook to one side.
                app.studio.set_mirror(false);
                pick(&mut app);
                for index in 0..dials(&app).len() {
                    let dial = dials(&app)[index].clone();
                    let [low, high] = dial.range;
                    let set = (1e3 * (low + 0.37 * (high - low))).round() / 1e3;
                    act(&mut app, Action::Dial(index, set));
                    let shown = |app: &App| dials(app).get(index).map(|dial| dial.value);
                    let now = shown(&app).expect("the dial is still there");
                    // Sizes of limbs go in tenths of a millimeter, and some dials count.
                    let slack =
                        (0.004 * (high - low)).max(if high - low > 20.0 { 0.5 } else { 0.0 });
                    let is_refused = app.message.take().is_some() && now == dial.value;
                    let is_as_set = (now - set).abs() <= slack;
                    assert!(
                        is_refused || is_as_set,
                        "{joint} {}: {set} is {now}",
                        dial.label
                    );
                }
                let set = values(&app);
                save(&mut app);
                app = open(&path);
                pick(&mut app);
                assert_eq!(values(&app), set, "{joint}");
            }
        }
    }
}
