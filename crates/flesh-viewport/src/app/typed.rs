//! What is set comes back as it was set: right away, and after saving and opening again.
//!
//! `FLESH_STEADY` names another creature to try, besides the sample arm and the beast.

use std::{fs, path::Path, time::Instant};

use super::{App, Tunes, first_view, start_in};
use crate::{
    desk::Action,
    settings::{self, Setting},
    shelf::Creature,
    studio::Part,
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

/// What the beast does not have: guts, a frill, and plates that breathe and hang on a joint.
const EXTRAS: &str = "
    sac guts {
      parent = body.points[1.3]
      at = (0.12345, -0.05, 0.4321)
      size = (0.71234, 0.8, 0.61)
      full = 0.9
    }
    tarp crest {
      from = [body.points[3], body.points[4], body.points[5]]
      from_offsets = [(0, 0, -0.05), (0, 0, -0.045), (0, 0, -0.04)]
      edge = [(0, 0, -0.11), (0, 0.01, -0.13), (0, 0.02, -0.08)]
      thickness = 0.0043
      hollow = 0.2
    }
    beat breath {
      every = 3.6
      nerves = 0.1
    }
    string breathes {
      from = breath
      to = [rod1_left, plate1]
      pull = 1
      ripple = 0.18
      when = (1, 0, 0)
      slide = (0.0123, 0, 0.004)
      turn = (7.7, -13.3, 0)
      rise = 0.7
      swell = 0.4
    }
";

/// The beast with those.
fn with_extras(text: &str) -> String {
    text.replacen("  anatomy {", &format!("  anatomy {{{EXTRAS}"), 1)
}

/// The creatures to try, with the names of some of their limbs.
fn creatures(test: &str) -> Vec<(std::path::PathBuf, Vec<String>)> {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let arm = here.join("samples/arm.flesh");
    let beast = here.join("tests/fixtures/beast.flesh");
    let other = std::env::var_os("FLESH_STEADY").map(Into::into);
    let folder = std::env::temp_dir().join(format!("typed-{test}-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let copy = |from: std::path::PathBuf| {
        let app = open(&from);
        let names = (0..app.studio.handles().len()).map(|i| app.studio.handle_name(i));
        let limbs: Vec<_> = names
            .filter_map(|name| name.strip_suffix(".2"))
            .map(str::to_owned)
            .take(2)
            .collect();
        let to = folder.join(from.file_name().unwrap());
        let mut text = with_sliders(&fs::read_to_string(&from).unwrap(), &limbs);
        if from.ends_with("beast.flesh") {
            text = with_extras(&text);
        }
        fs::write(&to, text).unwrap();
        (to, limbs)
    };
    [arm, beast].into_iter().chain(other).map(copy).collect()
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

/// Muscles, plates, eyes and mouths that go to and fro, and are saved and opened in between.
#[test]
fn the_dials_of_parts_go_to_and_fro_without_a_trace() {
    for (path, _) in creatures("parts") {
        let fresh = open(&path);
        let armature = fresh.studio.armature();
        let straps = armature.straps().iter().take(2);
        let straps = straps.map(|it| (Tunes::Strap, it.name.clone()));
        let plates = armature.plates().iter().take(2);
        let plates = plates.map(|it| (Tunes::Plate, it.name.clone()));
        let eyes = armature.eyes().iter().take(1);
        let eyes = eyes.map(|it| (Tunes::Eye, it.name.clone()));
        let mouths = armature.heads().iter().filter(|head| head.mouth.is_some());
        let mouths = mouths.map(|it| (Tunes::Mouth, it.name.clone()));
        let webs = armature.webs().iter();
        let webs = webs.map(|it| (Tunes::Web, it.name.clone()));
        let frill = webs.clone().filter(|(_, name)| &**name == "crest");
        let webs = webs.take(1).chain(frill);
        let strings = armature.ties().iter().flat_map(|tie| tie.to.iter().take(1));
        let strings = strings.map(|to| (Tunes::String, to.clone()));
        let parts = webs.chain(strings).chain(straps);
        let parts: Vec<_> = parts.chain(plates).chain(eyes).chain(mouths).collect();
        for (kind, name) in parts {
            let pick = |app: &mut App| {
                app.pick_part(None);
                match kind {
                    Tunes::Strap => app.pick_part(Some(Part::Strap(name.clone()))),
                    Tunes::Plate => app.pick_part(Some(Part::Plate(name.clone()))),
                    Tunes::Web => {
                        app.studio.tune_this_web(&name);
                        app.tuned = Some(Tunes::Web);
                    }
                    Tunes::String => {
                        app.act(Action::Pick(Tool::String));
                        app.studio.pick_plate(name.clone());
                    }
                    Tunes::Eye => {
                        app.studio.tune_this_eye(&name);
                        app.tuned = Some(Tunes::Eye);
                    }
                    _ => {
                        app.studio.tune_this_mouth(&name);
                        app.tuned = Some(Tunes::Mouth);
                    }
                }
            };
            let mut app = open(&path);
            pick(&mut app);
            let places = dials(&app).into_iter().map(|dial| {
                let [low, high] = dial.range;
                (dial.label, [0.37, 0.71].map(|t| low + t * (high - low)))
            });
            let places: Vec<_> = places.collect();
            assert!(!places.is_empty(), "{name}");
            let mut before: [Option<String>; 2] = [None, None];
            for round in 0..8 {
                for (label, to) in &places {
                    // Some are only there with others, and how many muscles a group
                    // has makes other ones.
                    let index = dials(&app).iter().position(|dial| dial.label == *label);
                    let Some(index) = index.filter(|_| label != "Muscles") else {
                        continue;
                    };
                    let is_length = to[1] < 0.1;
                    // How far some go depends on others.
                    let [low, high] = dials(&app)[index].range;
                    let to = to[round % 2].clamp(low, high);
                    act(&mut app, Action::Dial(index, to));
                    let now = dials(&app).into_iter().find(|dial| dial.label == *label);
                    let now = now.map_or(to, |dial| dial.value);
                    if label == "Wrap around" {
                        // Its ends stay where they are, so it goes around a whole time more or
                        // less, whichever is closest, and stays with that.
                        assert!((now - to).abs() < 0.52, "{name} {label}: {to} is {now}");
                        act(&mut app, Action::Dial(index, now));
                        let again = dials(&app).into_iter().find(|dial| dial.label == *label);
                        assert_eq!(again.map(|dial| dial.value), Some(now), "{name}");
                        continue;
                    }
                    assert!(!is_far(now, to, is_length), "{name} {label}: {to} is {now}");
                }
                let set = values(&app);
                save(&mut app);
                app = open(&path);
                pick(&mut app);
                assert_eq!(values(&app), set, "{name} {round}");
                let now = fs::read_to_string(&path).unwrap();
                match &before[round % 2] {
                    // The first time there and back, numbers may get rounder.
                    Some(before) if round >= 4 => {
                        let lines = before.lines().zip(now.lines());
                        let changed: Vec<_> = lines.filter(|(a, b)| a != b).take(5).collect();
                        assert!(*before == now, "{name} {round}: {changed:?}");
                    }
                    _ => before[round % 2] = Some(now),
                }
            }
        }
    }
}

/// Whether a dial is not where it was set. Some only count, and the others go in steps too
/// small to see.
fn is_far(now: f32, to: f32, is_length: bool) -> bool {
    let step = match now.fract() == 0.0 {
        true => 0.5,
        false if is_length => 1e-4,
        false => 0.006,
    };
    (now - to).abs() > step
}
