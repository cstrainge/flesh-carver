//! What the app remembers from one time to the next. None of it is about a creature.

use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::{engines::EngineKind, recovery};

const GROUND: &str = "ground";
const HELP: &str = "hints";
const BONES: &str = "bones";
const PROJECT: &str = "game";
/// What that was called when there was only Unreal.
const UNREAL: &str = "unreal";

/// How strongly the bones cover what is behind them, until someone changes it.
const BONE_STRENGTH: f32 = 0.6;

fn file() -> Option<PathBuf> {
    Some(recovery::folder()?.parent()?.join("view.txt"))
}

/// The value on the line with this name.
fn value<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let mut lines = text.lines().filter_map(|line| line.split_once('='));
    lines.find_map(|(key, value)| (key.trim() == name).then(|| value.trim()))
}

/// The text with another value on the line with this name.
fn with_value(text: &str, name: &str, value: &str) -> String {
    let is_other = |line: &&str| {
        line.split_once('=')
            .is_some_and(|(key, _)| key.trim() != name)
    };
    let others = text
        .lines()
        .filter(is_other)
        .map(|line| format!("{line}\n"));
    others.chain([format!("{name} = {value}\n")]).collect()
}

fn read() -> String {
    let text = file().and_then(|file| fs::read_to_string(file).ok());
    text.unwrap_or_default()
}

fn keep(name: &str, value: &str) {
    let Some(file) = file() else {
        return;
    };
    // Not worth a word if it fails: the switch still works until the app quits.
    if let Some(folder) = file.parent() {
        let _ = fs::create_dir_all(folder);
    }
    let _ = fs::write(file, with_value(&read(), name, value));
}

/// Whether to show the ground. It shows until someone turns it off.
pub fn shows_ground() -> bool {
    value(&read(), GROUND) != Some("off")
}

pub fn show_ground(shows: bool) {
    keep(GROUND, if shows { "on" } else { "off" });
}

/// Whether the line at the bottom says what the tool does. It does until someone turns it off.
pub fn shows_help() -> bool {
    value(&read(), HELP) != Some("off")
}

pub fn show_help(shows: bool) {
    keep(HELP, if shows { "on" } else { "off" });
}

/// How strongly the bones cover what is behind them, from 0 to 1.
pub fn bone_strength() -> f32 {
    strength_in(&read())
}

fn strength_in(text: &str) -> f32 {
    let strength = value(text, BONES).and_then(|value| value.parse().ok());
    strength.map_or(BONE_STRENGTH, |strength: f32| strength.clamp(0.05, 1.0))
}

pub fn set_bone_strength(strength: f32) {
    keep(BONES, &format!("{strength:.2}"));
}

/// The project of a game that creatures were last sent to.
pub fn project() -> Option<PathBuf> {
    let text = read();
    let last = value(&text, PROJECT).or_else(|| value(&text, UNREAL));
    last.map(PathBuf::from)
}

pub fn set_project(project: &Path) {
    // A path that is not text can't be kept. The app asks again next time.
    if let Some(project) = project.to_str() {
        keep(PROJECT, project);
    }
}

fn engine_name(kind: EngineKind) -> &'static str {
    match kind {
        EngineKind::Unreal => "unreal_engine",
        EngineKind::Godot => "godot_engine",
    }
}

/// Where the artist said that an engine is.
pub fn engine(kind: EngineKind) -> Option<PathBuf> {
    value(&read(), engine_name(kind)).map(PathBuf::from)
}

pub fn set_engine(kind: EngineKind, engine: &Path) {
    if let Some(engine) = engine.to_str() {
        keep(engine_name(kind), engine);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_setting_does_not_forget_the_other() {
        let text = with_value("ground = off\n", BONES, "0.35");
        assert_eq!(value(&text, GROUND), Some("off"));
        assert_eq!(strength_in(&text), 0.35);
        let text = with_value(&text, GROUND, "on");
        assert_eq!(text, "bones = 0.35\nground = on\n");
        assert_eq!(strength_in("bones = lots"), BONE_STRENGTH);
    }
}
