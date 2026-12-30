//! Plugins for the window and the command line.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
    time::{Duration, Instant},
};

use flesh_kernel::Vec3;
use flesh_plugins::{Kind, Manifest, Offer, Plugin, Step, Way};
use flesh_viewport::{
    Anatomy, Icon, Markers, OrbitCamera, Outside, PlugTool, Studio, Tool,
    plugged::{Answer, On, PlugDial, Plugged, Plugs},
};
use serde_json::{Value, json};

use crate::{creature, creature::Changes, export};

/// All plugins in a folder.
pub struct Shelf {
    plugins: Vec<Plugin>,
    list: Vec<Plugged>,
    /// How far the one at work says it is.
    progress: HashMap<String, String>,
    /// The files and folders that the person picked, by the name of the input.
    picked: HashMap<String, PathBuf>,
    /// The creature that copies are made of.
    creature: PathBuf,
}

impl Shelf {
    /// Where a plugin is in more than one of the folders, the first counts.
    pub fn open(folders: &[PathBuf], way: Way) -> Self {
        let (mut plugins, mut list) = (Vec::<Plugin>::new(), Vec::new());
        for folder in folders {
            let all = fs::read_dir(folder).into_iter().flatten().flatten();
            let mut own: Vec<_> = all.map(|entry| entry.path()).collect();
            own.retain(|one| one.join("plugin.json").exists());
            own.sort();
            for one in own {
                let opened = Plugin::open(&one, None, way);
                let opened = opened.and_then(|it| Ok((plugged(&one, &it.manifest)?, it)));
                match opened {
                    Ok((_, plugin))
                        if plugins.iter().any(|p| p.manifest.id == plugin.manifest.id) => {}
                    Ok((offers, plugin)) => {
                        list.extend(offers);
                        plugins.push(plugin);
                    }
                    Err(error) => eprintln!("{error}"),
                }
            }
        }
        Self {
            plugins,
            list,
            progress: HashMap::new(),
            picked: HashMap::new(),
            creature: PathBuf::new(),
        }
    }

    /// Those that come with the program, in the folder `extensions` beside it. On a Mac that is
    /// in the resources of the app.
    pub fn standard(way: Way) -> Self {
        Self::open(&flesh_creature::pieces::folders_of("extensions", None), way)
    }

    fn find(&mut self, id: &str) -> Option<&mut Plugin> {
        let (plugin, _) = id.split_once('.')?;
        self.plugins.iter_mut().find(|p| p.manifest.id == plugin)
    }

    fn offer(&self, id: &str) -> Option<(&Manifest, &Offer)> {
        let (plugin, own) = id.split_once('.')?;
        let plugin = self.plugins.iter().find(|p| p.manifest.id == plugin)?;
        let mut offers = plugin.manifest.commands.iter();
        Some((&plugin.manifest, offers.find(|offer| offer.id == own)?))
    }
}

/// What does not need the creature on the table.
fn outside(
    ask: &Value,
    picked: &HashMap<String, PathBuf>,
    creature: &Path,
) -> Option<Result<Value, String>> {
    let text = |name: &str| ask[name].as_str().unwrap_or_default();
    let place = |input: &str| {
        let place = picked.get(input);
        place.ok_or_else(|| format!("nobody picked anything for {input}"))
    };
    let copy = || {
        let name = text("name");
        // It names a file, and must not lead out of the folder.
        if name.is_empty() || name.contains(['/', '\\', ':']) || name.starts_with('.') {
            return Err(format!("{name:?} cannot be the name of a file"));
        }
        let into = place(text("into"))?.join(format!("{name}.fbx"));
        let sliders = ask["sliders"].as_object().into_iter().flatten();
        let sliders = sliders.map(|(name, at)| (name.clone(), at.as_f64().unwrap_or_default()));
        let changes = Changes {
            sliders: sliders.collect(),
            fat: None,
        };
        export::copy(creature, changes, name, &into).map(|()| Value::Null)
    };
    Some(match text("op") {
        "read" => place(text("input"))
            .and_then(|file| fs::read_to_string(file).map_err(|error| error.to_string()))
            .map(Value::from),
        "export" => copy(),
        _ => return None,
    })
}

impl Plugs for Shelf {
    fn list(&self) -> Vec<Plugged> {
        self.list.clone()
    }

    fn tell(&mut self, id: &str, what: &Value) -> Result<(), String> {
        self.progress.remove(id);
        self.find(id).ok_or("There is no such plugin.")?.tell(what)
    }

    fn go_on(
        &mut self,
        id: &str,
        most: Duration,
        answer: Answer<'_>,
    ) -> Option<Result<(), String>> {
        let mut says = None;
        let (picked, creature) = (self.picked.clone(), self.creature.clone());
        let Some(plugin) = self.find(id) else {
            return Some(Err("There is no such plugin.".into()));
        };
        let step = plugin.go_on(most, |ask| {
            if ask["op"] == "progress" {
                says = ask["says"].as_str().map(str::to_owned);
                return Ok(Value::Null);
            }
            let outside = outside(ask, &picked, &creature);
            outside.unwrap_or_else(|| answer(ask))
        });
        if let Some(says) = says {
            self.progress.insert(id.to_owned(), says);
        }
        match step {
            Step::Working => None,
            Step::Done(value) => {
                if let Some(failed) = value["failed"].as_array().filter(|f| !f.is_empty()) {
                    let lines = failed.iter().filter_map(Value::as_str);
                    return Some(Err(lines.collect::<Vec<_>>().join("\n")));
                }
                Some(Ok(()))
            }
            Step::Failed(why) => Some(Err(why)),
        }
    }

    fn progress(&self, id: &str) -> Option<String> {
        self.progress.get(id).cloned()
    }

    fn warm(&mut self, id: &str) {
        if let Some(plugin) = self.find(id) {
            plugin.warm();
        }
    }

    fn stop(&mut self, id: &str) {
        if let Some(plugin) = self.find(id) {
            plugin.stop();
        }
    }
}

/// What the app gets to know about a plugin.
fn plugged(folder: &Path, manifest: &Manifest) -> Result<Vec<Plugged>, String> {
    let from = format!(
        "{} {}, Standard extensions",
        manifest.name, manifest.version
    );
    let one = |offer: &Offer, tool, drives, on| Plugged {
        id: format!("{}.{}", manifest.id, offer.id),
        label: offer.label.clone(),
        more: offer.more.clone(),
        words: offer.tags.join(" "),
        from: from.clone(),
        tool,
        drives,
        on,
        draws: offer.draws,
        brushes: Vec::new(),
        dials: offer.inputs.iter().filter_map(dial).collect(),
    };
    let commands = manifest
        .commands
        .iter()
        .map(|offer| Ok(one(offer, None, None, On::Skin)));
    let tools = manifest.tools.iter().map(|offer| {
        let id = format!("{}.{}", manifest.id, offer.id);
        let wrong = |why| format!("{}: {why}", manifest.id);
        let on = offer
            .on
            .as_deref()
            .map_or(Ok(On::Skin), named)
            .map_err(wrong)?;
        if let Some(drives) = &offer.drives {
            let drives: Tool = named(drives).map_err(wrong)?;
            let brushes = offer.brushes.iter().map(|name| named(name));
            let brushes = brushes.collect::<Result<_, _>>().map_err(wrong)?;
            return Ok(Plugged {
                brushes,
                ..one(offer, None, Some(drives), on)
            });
        }
        let about = tool(folder, id, offer).map_err(wrong)?;
        Ok(one(offer, Some(about), None, on))
    });
    commands.chain(tools).collect()
}

fn named<T: serde::de::DeserializeOwned>(name: &str) -> Result<T, String> {
    serde_json::from_value(Value::from(name)).map_err(|error| error.to_string())
}

fn tool(folder: &Path, id: String, offer: &Offer) -> Result<PlugTool, String> {
    let look = offer.look.as_ref();
    let look = look.ok_or(format!("the tool {} has no \"look\"", offer.id))?;
    if look.help.contains("..") || Path::new(&look.help).is_absolute() {
        return Err(format!("{} is not in its folder", look.help));
    }
    let help = fs::read_to_string(folder.join(&look.help));
    let lines = look.lines.iter().map(|line| &*line.clone().leak());
    Ok(PlugTool::new(Outside {
        id,
        label: offer.label.clone(),
        hint: offer.more.clone(),
        help: help.map_err(|error| format!("{}: {error}", look.help))?,
        icon: Icon {
            lines: lines.collect::<Vec<_>>().leak(),
            dots: look.dots.clone().leak(),
        },
        tab: named(&look.tab)?,
        key: look.key.map(|key| key.to_ascii_uppercase()),
        markers: look.markers.as_deref().map_or(Ok(Markers::None), named)?,
        depth: look.depth.as_deref().map_or(Ok(Anatomy::Skin), named)?,
    }))
}

fn dial(input: &flesh_plugins::Input) -> Option<PlugDial> {
    let (range, value, is_switch) = match input.kind {
        Kind::Number { range, value } => (range.map(|n| n as f32), value as f32, false),
        Kind::Switch { value } => ([0.0, 1.0], f32::from(u8::from(value)), true),
        Kind::File | Kind::Folder => return None,
    };
    Some(PlugDial {
        id: input.id.clone(),
        label: input.label.clone(),
        more: input.more.clone(),
        range,
        value,
        is_switch,
    })
}

fn is_command(one: &Plugged) -> bool {
    one.tool.is_none() && one.drives.is_none()
}

/// `flesh-carver plugins`: which there are, and whether each of them starts.
pub fn list() -> ExitCode {
    let mut shelf = Shelf::standard(Way::Process);
    if shelf.plugins.is_empty() {
        eprintln!(
            "There are no plugins. They belong in a folder called extensions beside the program."
        );
        return ExitCode::FAILURE;
    }
    let mut all_start = true;
    for plugin in &mut shelf.plugins {
        let started = plugin.tell(&json!({ "is": "nothing" }));
        let step = started.map(|()| plugin.go_on(Duration::from_secs(20), |_| Ok(Value::Null)));
        let went = match step {
            Ok(Step::Done(_)) => "it starts".to_owned(),
            Ok(Step::Working) => "it does not answer".to_owned(),
            Ok(Step::Failed(why)) | Err(why) => why,
        };
        all_start &= went == "it starts";
        let manifest = &plugin.manifest;
        println!("{} {}: {went}", manifest.name, manifest.version);
    }
    if all_start {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// `flesh-carver run PLUGIN.COMMAND CREATURE.flesh [options]`
pub fn run(args: Vec<String>) -> ExitCode {
    match try_run(args) {
        Ok(code) => code,
        Err(problem) => {
            eprintln!("{problem}");
            ExitCode::from(2)
        }
    }
}

fn try_run(args: Vec<String>) -> Result<ExitCode, String> {
    let mut shelf = Shelf::standard(Way::Process);
    let mut args = args.into_iter();
    let Some(id) = args.next().filter(|id| !id.starts_with('-')) else {
        println!("Usage: flesh-carver run PLUGIN.COMMAND CREATURE.flesh [options]\n");
        for plugged in shelf.list().iter().filter(|one| is_command(one)) {
            println!("  {:<18} {}. {}", plugged.id, plugged.more, plugged.from);
        }
        return Ok(ExitCode::SUCCESS);
    };
    let is_tool = |plugged: &Plugged| !is_command(plugged) && plugged.id == id;
    if shelf.list().iter().any(is_tool) {
        return Err(format!(
            "{id} is a tool for the hand, so it only works in the window"
        ));
    }
    let (plugin, offer) = shelf
        .offer(&id)
        .ok_or(format!("there is no command {id}"))?;
    let (usage, offer) = (offer.usage(plugin), offer.clone());
    let mut inputs = offer.defaults();
    let (mut from, mut out) = (None, None);
    while let Some(arg) = args.next() {
        if arg == "--help" || arg == "-h" {
            println!("{usage}\n  --out FILE         Where to save the changed creature.");
            return Ok(ExitCode::SUCCESS);
        }
        let Some(flag) = arg.strip_prefix("--") else {
            from = Some(PathBuf::from(arg));
            continue;
        };
        let value = args.next().ok_or(format!("--{flag} needs a value"))?;
        if flag == "out" {
            out = Some(PathBuf::from(value));
            continue;
        }
        let input = offer.inputs.iter().find(|input| input.id == flag);
        let input = input.ok_or(format!("unknown option --{flag}\n\n{usage}"))?;
        let value = match &input.kind {
            Kind::Number { range, .. } => {
                let number: f64 = value
                    .parse()
                    .map_err(|_| format!("--{flag} needs a number, not {value:?}"))?;
                if !(range[0]..=range[1]).contains(&number) {
                    return Err(format!("--{flag} goes from {} to {}", range[0], range[1]));
                }
                json!(number)
            }
            Kind::Switch { .. } => json!(value == "yes"),
            Kind::File | Kind::Folder => {
                shelf.picked.insert(flag.to_owned(), value.into());
                continue;
            }
        };
        inputs.insert(flag.to_owned(), value);
    }
    for input in &offer.inputs {
        if matches!(input.kind, Kind::File | Kind::Folder) && !shelf.picked.contains_key(&input.id)
        {
            return Err(format!("{id} needs --{}\n\n{usage}", input.id));
        }
    }
    let from = from.ok_or("which creature?")?;
    let opened = creature::studio(&from, &Changes::default(), false);
    let mut studio = opened.map_err(|error| error.to_string())?;
    shelf.creature = from;
    shelf.tell(
        &id,
        &json!({ "is": "run", "command": offer.id, "inputs": inputs }),
    )?;
    let whole = studio.start_transaction();
    let mut said = None;
    let result = loop {
        let result = shelf.go_on(&id, Duration::from_millis(50), &mut |ask| {
            studio.answer_plugin(ask)
        });
        let says = shelf.progress(&id);
        if says != said {
            eprintln!("{}", says.as_deref().unwrap_or_default());
            said = says;
        }
        if let Some(result) = result {
            break result;
        }
    };
    studio.end_transaction(whole, result.is_ok());
    if let Err(why) = result {
        eprintln!("{why}");
        return Ok(ExitCode::FAILURE);
    }
    if let Some(out) = out {
        studio.save_as(&out).map_err(|error| error.to_string())?;
    } else if studio.can_undo() {
        eprintln!("Nothing is saved without --out.");
    }
    Ok(ExitCode::SUCCESS)
}

fn show(what: &str, mut times: Vec<Duration>) {
    times.sort();
    let ms = |share: f64| {
        let at = ((times.len() - 1) as f64 * share).round() as usize;
        1000.0 * times[at].as_secs_f64()
    };
    println!(
        "{what:<34}{:>9.3}{:>9.3}{:>9.3}{:>9.3}   {}",
        ms(0.5),
        ms(0.95),
        ms(0.999),
        ms(1.0),
        times.len()
    );
}

/// `flesh-carver time-plugins CREATURE.flesh`: the Fat tool in Rust and in TypeScript.
pub fn time(args: Vec<String>) -> ExitCode {
    let path = PathBuf::from(args.first().expect("a creature"));
    let mut studio = creature::studio(&path, &Changes::default(), false).expect("opens");
    let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
    let eye = camera.eye();
    let [_, _, facing] = camera.axes();
    let mut spots =
        (-20..=20).flat_map(|y| (-20..=20).map(move |x| [x, y].map(|n| n as f32 * 0.03)));
    let at = spots
        .find(|[x, y]| studio.flesh().raycast(eye, camera.ray(*x, *y)).is_some())
        .expect("skin");
    let ray = |i: usize| {
        camera.ray(
            at[0] + 0.25 * (i as f32 * 0.055).sin(),
            at[1] + 0.1 * (i as f32 * 0.03).sin(),
        )
    };
    let pointer = |ray: Vec3| json!({ "eye": eye, "ray": ray, "facing": facing });
    let long = Duration::from_secs(10);
    let fats = |studio: &Studio| {
        let body = studio.armature();
        let own = studio
            .handles()
            .iter()
            .map(|h| body.joint_at_rest(h.joint).fat);
        std::iter::once(studio.fat()).chain(own).collect::<Vec<_>>()
    };
    println!(
        "{:<34}{:>9}{:>9}{:>9}{:>9}   moves",
        "milliseconds", "median", "95%", "99.9%", "worst"
    );
    for is_spot in [false, true] {
        let what = if is_spot { "one spot" } else { "all of it" };
        let moves = 300;
        studio.fatten_spot(is_spot);
        let mut in_rust = Vec::new();
        // Twice, because the first one warms things up for the others.
        for round in 0..2 {
            let mut times = Vec::new();
            in_rust.clear();
            assert!(studio.press_fat(&camera, ray(0)));
            for i in 1..moves {
                let start = Instant::now();
                studio.pull_fat(eye, ray(i));
                times.push(start.elapsed());
                in_rust.push(fats(&studio));
            }
            let last = in_rust.iter().map(|fats| fats[0]).fold(0.0, f32::max);
            studio.release_fat();
            studio.undo();
            if round == 1 {
                show(&format!("Rust, {what}, up to {last}"), times);
            }
        }
        for way in [Way::Process, Way::Thread] {
            let mut shelf = Shelf::standard(way);
            let id = "fat.fat";
            let start = Instant::now();
            let whole = studio.start_transaction();
            let press = json!({ "is": "press", "tool": "fat", "pointer": pointer(ray(0)), "inputs": { "spot": is_spot } });
            shelf.tell(id, &press).expect("starts");
            shelf
                .go_on(id, long, &mut |ask| studio.answer_plugin(ask))
                .expect("answers")
                .expect("works");
            let first = start.elapsed();
            let (mut times, mut own) = (Vec::new(), Vec::new());
            let mut off = 0.0f32;
            for i in 1..moves {
                let start = Instant::now();
                shelf
                    .tell(id, &json!({ "is": "move", "pointer": pointer(ray(i)) }))
                    .expect("hears");
                // Without what the creature itself takes, which is the same in Rust.
                let mut inside = Duration::ZERO;
                let plugin = shelf.find(id).expect("is there");
                let step = plugin.go_on(long, |ask| {
                    let start = Instant::now();
                    let answer = studio.answer_plugin(ask);
                    inside += start.elapsed();
                    answer
                });
                assert!(matches!(step, Step::Done(_)), "{step:?}");
                times.push(start.elapsed());
                own.push(start.elapsed().saturating_sub(inside));
                let now = fats(&studio);
                let pairs = now.iter().zip(&in_rust[i - 1]);
                off = pairs.map(|(a, b)| (a - b).abs()).fold(off, f32::max);
            }
            studio.end_transaction(whole, true);
            studio.undo();
            show(&format!("{way:?}, {what}"), times);
            show("  of that TypeScript and the way", own);
            println!("  furthest from what Rust makes of it: {off}");
            println!(
                "  first press, with the start: {:.1} ms",
                1000.0 * first.as_secs_f64()
            );
        }
    }
    // The way and the garbage alone, for much longer than a drag.
    for way in [Way::Process, Way::Thread] {
        let mut shelf = Shelf::standard(way);
        let id = "fat.fat";
        let press = json!({ "is": "press", "tool": "fat", "pointer": pointer(ray(0)), "inputs": { "spot": true } });
        shelf.tell(id, &press).expect("starts");
        shelf
            .go_on(id, long, &mut |ask| studio.answer_plugin(ask))
            .expect("answers")
            .expect("works");
        let plugin = shelf.find(id).expect("is there");
        let mut times = Vec::new();
        for i in 0..200_000 {
            let start = Instant::now();
            plugin
                .tell(&json!({ "is": "move", "pointer": pointer(ray(i)) }))
                .expect("hears");
            plugin.go_on(long, |_| Ok(Value::Null));
            times.push(start.elapsed());
        }
        show(&format!("{way:?}, nothing but the way"), times);
    }
    ExitCode::SUCCESS
}
