//! What the app remembers from one time to the next. None of it is about a creature.
//!
//! It is all in one file, in TOML, which the artist can also write somewhere else and take over
//! on another computer. Keys are in there as on Windows, so Ctrl is Cmd on a Mac. What this
//! version does not know stays in the file, for the one that does.

use std::{
    fmt::Write,
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use toml::{Table, Value};

use crate::{
    base_clay,
    commands::Entry,
    engines::EngineKind,
    keymap::{Cap, Keymap, Keys, Role},
    place::{Panels, Place},
};

const FILE: &str = "preferences.toml";
/// Where some of it was until 2026-12-29, as lines with a name and a value.
const OLD_FILE: &str = "view.txt";
/// The part with the edit layer that was in hand in each creature.
const IN_HAND: &str = "layer_in_hand";
/// From here on, files that are gone are forgotten.
const MANY_FILES: usize = 100;
/// Goes up when a file means something else than it did.
const VERSION: i64 = 1;

/// How strongly the bones cover what is behind them, until someone changes it.
const BONE_STRENGTH: f32 = 0.6;

/// What the artist likes, on any computer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Choices {
    /// Whether to show the ground.
    pub ground: bool,
    /// Whether the line at the bottom says what the tool does.
    pub hints: bool,
    /// How strongly the bones cover what is behind them, from 0 to 1.
    pub bones: f32,
    /// The color of clay that nobody has painted, as on the screen.
    pub clay: [u8; 3],
    pub keymap: Keymap,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            ground: true,
            hints: true,
            bones: BONE_STRENGTH,
            clay: base_clay::STANDARD,
            keymap: Keymap::default(),
        }
    }
}

const PROJECT: &str = "Game project";

/// What is only true on this computer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Folders {
    /// The project of a game that creatures were last sent to.
    pub project: Option<PathBuf>,
    /// Where the artist said that Unreal itself is.
    pub unreal: Option<PathBuf>,
    /// The program that is Godot.
    pub godot: Option<PathBuf>,
}

impl Folders {
    /// With what each one is, for the artist.
    pub fn named(&self) -> [(&'static str, Option<&Path>); 3] {
        [
            (PROJECT, self.project.as_deref()),
            ("Unreal", self.unreal.as_deref()),
            ("Godot", self.godot.as_deref()),
        ]
    }

    pub fn engine(&self, kind: EngineKind) -> Option<PathBuf> {
        match kind {
            EngineKind::Unreal => self.unreal.clone(),
            EngineKind::Godot => self.godot.clone(),
            EngineKind::Unity => None,
        }
    }
}

/// What the artist asks for on the page with the preferences.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Preference {
    /// Gives a command these keys, and takes them from all others.
    Keys(String, Vec<Keys>),
    /// Gives it back the keys that it had at first.
    Reset(String),
    ResetAllKeys,
    Cap(Role, Cap),
    /// The color of clay that nobody has painted. It goes on until the button is let go.
    Clay([u8; 3]),
    /// All keys at once, for a recording.
    Keymap(Keymap),
    /// Asks where to write them. `true` is with the folders on this computer.
    Export(bool),
    /// Asks for a file.
    Import,
    /// Takes over what was in it.
    Take(Box<Choices>),
    /// Leaves everything as it is.
    Leave,
    /// Goes back to before the last change.
    Undo,
}

/// One thing that is another one after an import.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Difference {
    pub what: String,
    pub from: String,
    pub to: String,
}

/// A file with preferences, before anybody said yes to it.
#[derive(Clone, Debug, PartialEq)]
pub struct Import {
    /// What the file is called.
    pub name: String,
    pub choices: Choices,
    pub folders: Folders,
    /// What is open, folded and pinned in the window. `None` if it says nothing about that.
    pub panels: Option<Panels>,
    pub changes: Vec<Difference>,
    /// What cannot be taken over, and why.
    pub skipped: Vec<String>,
}

/// The file on this computer.
#[derive(Default)]
pub struct Prefs {
    /// `None` keeps nothing for the next time.
    file: Option<PathBuf>,
    /// What is in there, as far as this window knows. Another one may have changed it.
    known: Table,
    /// What went wrong, for the artist.
    trouble: Option<String>,
}

/// The value on the line with this name in the old file.
fn old_value<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let mut lines = text.lines().filter_map(|line| line.split_once('='));
    lines.find_map(|(key, value)| (key.trim() == name).then(|| value.trim()))
}

fn from_old(text: &str) -> Table {
    let mut table = Table::new();
    let is_on = |name| old_value(text, name) != Some("off");
    let bones = old_value(text, "bones").and_then(|value| value.parse().ok());
    let choices = Choices {
        ground: is_on("ground"),
        hints: is_on("hints"),
        bones: bones.map_or(BONE_STRENGTH, |bones: f32| bones.clamp(0.05, 1.0)),
        ..Choices::default()
    };
    put(&mut table, &choices);
    let folders = Folders {
        project: old_value(text, "unreal").map(PathBuf::from),
        unreal: old_value(text, "unreal_engine").map(PathBuf::from),
        godot: None,
    };
    put_folders(&mut table, &folders);
    table
}

/// The part of the file with this name, which is made if it is not there.
fn part<'a>(table: &'a mut Table, name: &str) -> &'a mut Table {
    let part = table.entry(name).or_insert_with(|| Table::new().into());
    if !part.is_table() {
        *part = Table::new().into();
    }
    part.as_table_mut().expect("it was just made one")
}

fn put(table: &mut Table, choices: &Choices) {
    table.insert("version".into(), VERSION.into());
    let view = part(table, "view");
    view.insert("ground".into(), choices.ground.into());
    view.insert("hints".into(), choices.hints.into());
    let bones = (f64::from(choices.bones) * 100.0).round() / 100.0;
    view.insert("bones".into(), bones.into());
    view.insert("clay".into(), base_clay::text(choices.clay).into());
    let held = part(table, "held");
    for role in Role::ALL {
        let cap = choices.keymap.cap(role).text();
        held.insert(role.id().into(), cap.into());
    }
    let keys = choices.keymap.own().iter().map(|(id, keys)| {
        let keys: Vec<Value> = keys.iter().map(|keys| keys.text().into()).collect();
        (id.clone(), keys.into())
    });
    table.insert("keys".into(), keys.collect::<Table>().into());
}

fn put_folders(table: &mut Table, folders: &Folders) {
    // A path that is not text can't be kept. The app asks again next time.
    let texts = [
        ("project", &folders.project),
        ("unreal", &folders.unreal),
        ("godot", &folders.godot),
    ];
    for (name, folder) in texts {
        if let Some(folder) = folder.as_deref().and_then(Path::to_str) {
            part(table, "folders").insert(name.into(), folder.into());
        }
    }
}

fn folders(table: &Table) -> Folders {
    let folder = |name: &str| {
        let folder = table.get("folders")?.get(name)?.as_str()?;
        (!folder.is_empty()).then(|| PathBuf::from(folder))
    };
    Folders {
        // What it was called when there was only Unreal.
        project: folder("project").or_else(|| folder("unreal_project")),
        unreal: folder("unreal"),
        godot: folder("godot"),
    }
}

/// What the table says, and `now` where it says nothing. What makes no sense is skipped, and
/// `skipped` gets to know why.
fn read(table: &Table, now: &Choices, skipped: &mut Vec<String>) -> Choices {
    let mut choices = now.clone();
    let mut skip = |what: &str, value: &Value, why: &str| {
        skipped.push(format!("{what} = {value}: {why}"));
    };
    const NONSENSE: &str = "this makes no sense here";
    for (name, value) in table
        .get("view")
        .and_then(Value::as_table)
        .into_iter()
        .flatten()
    {
        let number = value
            .as_float()
            .or(value.as_integer().map(|value| value as f64));
        match (name.as_str(), value.as_bool(), number) {
            ("ground", Some(is_on), _) => choices.ground = is_on,
            ("hints", Some(is_on), _) => choices.hints = is_on,
            ("bones", _, Some(bones)) if bones.is_finite() => {
                choices.bones = (bones as f32).clamp(0.05, 1.0);
            }
            ("clay", ..) => match value.as_str().and_then(base_clay::parse) {
                Some(clay) => choices.clay = clay,
                None => skip(name, value, "this is no color such as #4A151B"),
            },
            _ => skip(name, value, "this version does not know it"),
        }
    }
    if let Some(held) = table.get("held").and_then(Value::as_table) {
        let cap = |role: Role| Cap::parse(held.get(role.id())?.as_str()?);
        let caps = Role::ALL.map(cap);
        // Each key once, or it is not clear what one of them does.
        if Cap::ALL.iter().all(|cap| caps.contains(&Some(*cap))) {
            for (role, cap) in Role::ALL.into_iter().zip(caps) {
                choices.keymap.set_cap(role, cap.unwrap_or(Cap::Ctrl));
            }
        } else {
            let why = "Ctrl, Shift and Alt have to be in there once each";
            skip("held", &held.clone().into(), why);
        }
    }
    if let Some(keys) = table.get("keys").and_then(Value::as_table) {
        let mut keymap = Keymap::default();
        for role in Role::ALL {
            keymap.set_cap(role, choices.keymap.cap(role));
        }
        for (id, value) in keys {
            let one = std::slice::from_ref(value);
            let texts = value.as_array().map_or(one, Vec::as_slice);
            let read = texts.iter().map(|text| Keys::parse(text.as_str()?));
            let Some(mut read) = read.collect::<Option<Vec<_>>>() else {
                skip(id, value, NONSENSE);
                continue;
            };
            let count = read.len();
            read.retain(|keys| !keys.is_escape() && !keymap.is_taken(id, keys));
            if read.len() < count {
                skip(id, value, "something else in the file has that key");
            }
            if count == 0 || !read.is_empty() {
                keymap.set(id, read);
            }
        }
        choices.keymap = keymap;
    }
    choices
}

fn on(is_on: bool) -> String {
    if is_on { "on" } else { "off" }.to_owned()
}

/// What is another one in `to`. The entries are those with the keys of each.
fn differences(from: &Choices, to: &Choices, before: &[Entry], after: &[Entry]) -> Vec<Difference> {
    let mut all = vec![
        ("Hints at the bottom", on(from.hints), on(to.hints)),
        ("Show ground", on(from.ground), on(to.ground)),
        (
            "How strongly the bones show",
            format!("{:.0}%", 100.0 * from.bones),
            format!("{:.0}%", 100.0 * to.bones),
        ),
        (
            "Base clay color",
            base_clay::name(from.clay),
            base_clay::name(to.clay),
        ),
    ];
    all.retain(|(_, from, to)| from != to);
    let mut all: Vec<_> = all
        .into_iter()
        .map(|(what, from, to)| Difference {
            what: what.to_owned(),
            from,
            to,
        })
        .collect();
    let keys = |entry: Option<&Entry>, keymap| match entry.map(|entry| entry.labels(keymap)) {
        Some(keys) if !keys.is_empty() => keys.join(", "),
        _ => "no key".to_owned(),
    };
    for entry in after {
        let was = before.iter().find(|other| other.id == entry.id);
        let [from, to] = [keys(was, &from.keymap), keys(Some(entry), &to.keymap)];
        if from != to {
            let what = entry.command.label.clone();
            all.push(Difference { what, from, to });
        }
    }
    for entry in before {
        if !after.iter().any(|other| other.id == entry.id) && !entry.command.keys.is_empty() {
            all.push(Difference {
                what: entry.command.label.clone(),
                from: keys(Some(entry), &from.keymap),
                to: "no key".to_owned(),
            });
        }
    }
    all
}

/// What to say about a text that is no TOML.
const NOT_OURS: &str = "This is no file with Flesh Carver preferences";

impl Import {
    /// Reads such a file. `entries` says what there is with a keymap.
    pub fn read(
        name: &str,
        text: &str,
        now: &Choices,
        entries: impl Fn(&Keymap) -> Vec<Entry>,
    ) -> Result<Self, String> {
        let table = text.parse::<Table>().map_err(|error| {
            let line = error
                .span()
                .map(|span| text[..span.start.min(text.len())].lines().count().max(1));
            let place = line.map_or(String::new(), |line| format!(", or line {line} is broken"));
            format!("{NOT_OURS}{place}. Nothing was changed.")
        })?;
        const PARTS: [&str; 5] = ["view", "held", "keys", "folders", "panels"];
        if !PARTS
            .iter()
            .any(|part| table.get(*part).is_some_and(Value::is_table))
        {
            return Err(format!("{NOT_OURS}. Nothing was changed."));
        }
        let has_panels = table.get("panels").is_some_and(Value::is_table);
        let mut skipped = Vec::new();
        let choices = read(&table, now, &mut skipped);
        for (name, value) in &table {
            // Only in there if it is a copy of the file that the app keeps for itself.
            if name == "window" && value.is_table() {
                let why = "Where the window is and how big: that stays as it is here";
                skipped.push(why.to_owned());
            } else if name != "version" && !(PARTS.contains(&name.as_str()) && value.is_table()) {
                skipped.push(format!("{name}: this version does not know it"));
            }
        }
        if table.get("version").and_then(Value::as_integer) > Some(VERSION) {
            let newer = "The file is from a newer version, so some of it may be missing here";
            skipped.insert(0, newer.to_owned());
        }
        let mut folders = folders(&table);
        for (what, folder) in [
            (PROJECT, &mut folders.project),
            ("Unreal", &mut folders.unreal),
            ("Godot", &mut folders.godot),
        ] {
            if let Some(gone) = folder.take_if(|folder| !folder.exists()) {
                let gone = gone.display();
                skipped.push(format!("{what}: {gone} is not on this computer"));
            }
        }
        let [before, after] = [&now.keymap, &choices.keymap].map(entries);
        let changes = differences(now, &choices, &before, &after);
        for entry in &after {
            if entry.is_missing && !now.keymap.is_changed(&entry.id) {
                skipped.push(format!(
                    "{}: this is not there right now. Its key is kept for when it is",
                    entry.command.label
                ));
            }
        }
        Ok(Self {
            name: name.to_owned(),
            choices,
            folders,
            panels: has_panels.then(|| Panels::read(&table)),
            changes,
            skipped,
        })
    }
}

/// The text of a file with these, to take along or to give away. `own` is only for the artist's
/// own computers.
pub fn exported(choices: &Choices, own: Option<(&Folders, &Panels)>) -> String {
    let mut table = Table::new();
    put(&mut table, choices);
    if let Some((folders, panels)) = own {
        put_folders(&mut table, folders);
        panels.put(&mut table);
    }
    let mut text = String::new();
    let _ = writeln!(
        text,
        "# Preferences of Flesh Carver {}.",
        env!("CARGO_PKG_VERSION")
    );
    let _ = writeln!(text, "# To take them over: Edit, Preferences, Import.");
    let _ = writeln!(text, "# On a Mac, Ctrl is Cmd and Alt is Option.");
    if own.is_some() {
        let _ = writeln!(text, "# Has folders of your computer in it, at [folders].");
    }
    let _ = write!(text, "\n{table}");
    text
}

impl Prefs {
    /// Those that are kept in this folder.
    pub fn in_folder(folder: Option<&Path>) -> Self {
        let mut prefs = Self {
            file: folder.map(|folder| folder.join(FILE)),
            ..Self::default()
        };
        prefs.look();
        prefs
    }

    /// Reads the file again.
    fn look(&mut self) {
        let Some(file) = &self.file else {
            return;
        };
        match fs::read_to_string(file) {
            Ok(text) => match text.parse() {
                Ok(table) => self.known = table,
                Err(_) => {
                    // Someone wrote in there. What they did is not thrown away.
                    let broken = file.with_extension("broken.toml");
                    let place = match fs::rename(file, &broken) {
                        Ok(()) => broken,
                        Err(_) => file.clone(),
                    };
                    self.trouble = Some(format!(
                        "The file with your preferences can't be read, so they start fresh. \
                         What was in there is still in {}",
                        place.display()
                    ));
                }
            },
            Err(_) => {
                let old = fs::read_to_string(file.with_file_name(OLD_FILE));
                if let (Ok(old), true) = (old, self.known.is_empty()) {
                    self.known = from_old(&old);
                }
            }
        }
    }

    /// What the artist has to know about the file, once.
    pub fn trouble(&mut self) -> Option<String> {
        self.trouble.take()
    }

    pub fn choices(&self) -> Choices {
        read(&self.known, &Choices::default(), &mut Vec::new())
    }

    pub fn folders(&self) -> Folders {
        folders(&self.known)
    }

    /// Not worth a word if it fails: everything still holds until the app quits.
    fn change(&mut self, change: impl FnOnce(&mut Table)) {
        self.look();
        change(&mut self.known);
        let Some(file) = &self.file else {
            return;
        };
        if let Some(folder) = file.parent() {
            let _ = fs::create_dir_all(folder);
        }
        // Whole or not at all, if the computer goes off right now.
        let fresh = file.with_extension(format!("{}.new", std::process::id()));
        if fs::write(&fresh, self.known.to_string()).is_ok() {
            let _ = fs::rename(&fresh, file);
        }
    }

    pub fn keep(&mut self, choices: &Choices) {
        // Another window may have changed the rest since.
        let before = self.choices();
        self.look();
        let mut all = self.choices();
        if choices.ground != before.ground {
            all.ground = choices.ground;
        }
        if choices.hints != before.hints {
            all.hints = choices.hints;
        }
        if choices.bones != before.bones {
            all.bones = choices.bones;
        }
        if choices.clay != before.clay {
            all.clay = choices.clay;
        }
        if choices.keymap != before.keymap {
            all.keymap = choices.keymap.clone();
        }
        self.change(|table| put(table, &all));
    }

    pub fn keep_folders(&mut self, folders: &Folders) {
        self.change(|table| {
            table.remove("folders");
            put_folders(table, folders);
        });
    }

    /// Where the window was.
    pub fn place(&self) -> Option<Place> {
        Place::read(&self.known)
    }

    pub fn keep_place(&mut self, place: &Place) {
        self.change(|table| place.put(table));
    }

    /// The edit layer that was in hand last in the creature in this file.
    pub fn layer(&self, file: &Path) -> Option<String> {
        let name = self.known.get(IN_HAND)?.get(file.to_str()?)?;
        Some(name.as_str()?.to_owned())
    }

    /// `None` is the plain creature.
    pub fn keep_layer(&mut self, file: &Path, layer: Option<&str>) {
        let Some(path) = file
            .to_str()
            .filter(|_| self.layer(file).as_deref() != layer)
        else {
            return;
        };
        self.change(|table| {
            let all = part(table, IN_HAND);
            match layer {
                Some(layer) => all.insert(path.to_owned(), layer.into()),
                None => all.remove(path),
            };
            if all.len() > MANY_FILES {
                all.retain(|path, _| Path::new(path).exists());
            }
        });
    }

    pub fn panels(&self) -> Panels {
        Panels::read(&self.known)
    }

    pub fn keep_panels(&mut self, panels: &Panels) {
        self.change(|table| panels.put(table));
    }

    pub fn set_project(&mut self, project: &Path) {
        let project = Some(project.to_owned());
        self.keep_folders(&Folders {
            project,
            ..self.folders()
        });
    }

    pub fn set_engine(&mut self, kind: EngineKind, engine: &Path) {
        let mut folders = self.folders();
        let place = match kind {
            EngineKind::Unreal => &mut folders.unreal,
            EngineKind::Godot => &mut folders.godot,
            EngineKind::Unity => return,
        };
        *place = Some(engine.to_owned());
        self.keep_folders(&folders);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::table;

    fn folder(name: &str) -> PathBuf {
        let name = format!("flesh-prefs-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// Everything other than at first.
    fn odd() -> Choices {
        let mut keymap = Keymap::default();
        keymap.set("tool-pose", vec![Keys::plain("s")]);
        keymap.set("undo", Vec::new());
        keymap.set_cap(Role::Make, Cap::Alt);
        Choices {
            ground: false,
            hints: false,
            bones: 0.25,
            clay: [0x12, 0xAB, 0xF0],
            keymap,
        }
    }

    fn import(text: &str, now: &Choices) -> Result<Import, String> {
        let app = table();
        let desk = app.desk();
        Import::read("mine.toml", text, now, |keymap| {
            crate::commands::entries(&desk, keymap)
        })
    }

    #[test]
    fn an_export_comes_back_the_same() {
        let now = Choices::default();
        let import = import(&exported(&odd(), None), &now).unwrap();
        assert_eq!(import.choices, odd());
        assert_eq!(import.skipped, [""; 0]);
        let changed: Vec<_> = import.changes.iter().map(|one| &*one.what).collect();
        for what in [
            "Hints at the bottom",
            "Show ground",
            "Base clay color",
            "Undo",
            "Tool: Pose",
        ] {
            assert!(changed.contains(&what), "{what} in {changed:?}");
        }
        // Nothing changes twice.
        let again = super::tests::import(&exported(&odd(), None), &odd()).unwrap();
        assert_eq!(again.changes, []);
    }

    #[test]
    fn folders_only_go_along_when_asked() {
        let here = folder("along");
        let folders = Folders {
            project: Some(here.clone()),
            unreal: Some(here.join("gone")),
            godot: Some(here.join("godot.exe")),
        };
        fs::write(here.join("godot.exe"), "").unwrap();
        let name = here.to_str().unwrap().replace('\\', "");
        let bare = |text: String| text.replace('\\', "");
        // The title of a folded group can be a name that the artist gave.
        let panels = Panels {
            folded: vec!["Left hoof".into()],
            pins: Some(vec!["Cut".into()]),
            ..Panels::default()
        };
        let shared = bare(exported(&odd(), None));
        assert!(!shared.contains(&name) && !shared.contains("panels"));
        let whole = exported(&odd(), Some((&folders, &panels)));
        assert!(whole.contains("Left hoof"));
        assert!(bare(whole.clone()).contains(&name));
        let import = import(&whole, &Choices::default()).unwrap();
        assert_eq!(import.folders.project, folders.project);
        assert_eq!(import.folders.godot, folders.godot);
        assert_eq!(import.folders.unreal, None);
        assert_eq!(import.panels, Some(panels));
        assert!(import.skipped[0].contains("not on this computer"));
    }

    #[test]
    fn what_makes_no_sense_is_skipped_and_said() {
        let text = r#"
            version = 99
            smell = "bad"
            window = { shape = "normal" }
            [view]
            hints = false
            ground = "maybe"
            clay = "mud"
            [held]
            make = "Ctrl"
            smooth = "Ctrl"
            opposite = "Alt"
            [keys]
            undo = ["Banana"]
            redo = ["F9"]
            show-bones = ["F9"]
        "#;
        let import = import(text, &Choices::default()).unwrap();
        assert!(!import.choices.hints && import.choices.ground);
        assert_eq!(import.choices.clay, base_clay::STANDARD);
        assert_eq!(import.choices.keymap.cap(Role::Smooth), Cap::Shift);
        assert_eq!(import.choices.keymap.own().len(), 1);
        let said = import.skipped.join("\n");
        for what in [
            "newer",
            "smell",
            "window is",
            "ground",
            "clay",
            "held",
            "undo",
            "show-bones",
        ] {
            assert!(said.contains(what), "{what} in {said}");
        }
    }

    #[test]
    fn another_file_changes_nothing() {
        for text in ["", "a creature", "[skin]\ncolor = 3"] {
            assert!(import(text, &Choices::default()).is_err(), "{text}");
        }
    }

    #[test]
    fn preferences_are_there_the_next_time() {
        let here = folder("next");
        Prefs::in_folder(Some(&here)).keep(&odd());
        let mut prefs = Prefs::in_folder(Some(&here));
        assert_eq!(prefs.choices(), odd());
        prefs.set_project(&here);
        let prefs = Prefs::in_folder(Some(&here));
        assert_eq!(prefs.choices(), odd());
        assert_eq!(prefs.folders().project, Some(here));
    }

    #[test]
    fn the_old_file_is_taken_over() {
        let here = folder("old");
        let old = "ground = off\nbones = 0.3\nunreal = /games/swamp";
        fs::write(here.join(OLD_FILE), old).unwrap();
        let prefs = Prefs::in_folder(Some(&here));
        let choices = prefs.choices();
        assert!(!choices.ground && choices.hints);
        assert!((choices.bones - 0.3).abs() < 0.001);
        assert_eq!(prefs.folders().project, Some("/games/swamp".into()));
    }

    #[test]
    fn a_project_from_before_godot_is_still_known() {
        let here = folder("before");
        let text = "[folders]\nunreal_project = \"/games/swamp\"";
        fs::write(here.join(FILE), text).unwrap();
        let mut prefs = Prefs::in_folder(Some(&here));
        prefs.set_engine(EngineKind::Godot, Path::new("/godot"));
        let folders = Prefs::in_folder(Some(&here)).folders();
        assert_eq!(folders.project, Some("/games/swamp".into()));
        assert_eq!(folders.engine(EngineKind::Godot), Some("/godot".into()));
    }

    #[test]
    fn two_windows_keep_each_others_changes() {
        let here = folder("two");
        let mut one = Prefs::in_folder(Some(&here));
        let mut other = Prefs::in_folder(Some(&here));
        let first = Choices::default();
        one.keep(&Choices {
            ground: false,
            ..first.clone()
        });
        other.keep(&Choices {
            hints: false,
            ..first
        });
        let both = Prefs::in_folder(Some(&here)).choices();
        assert!(!both.ground && !both.hints);
    }

    #[test]
    fn a_broken_file_is_kept_and_said() {
        let here = folder("broken");
        fs::write(here.join(FILE), "[view\nhints").unwrap();
        let mut prefs = Prefs::in_folder(Some(&here));
        assert_eq!(prefs.choices(), Choices::default());
        assert!(prefs.trouble().unwrap().contains("broken"));
        assert!(here.join("preferences.broken.toml").exists());
    }
}
