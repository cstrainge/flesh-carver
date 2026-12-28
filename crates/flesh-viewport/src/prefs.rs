//! What the app remembers from one time to the next. None of it is about a creature.

use std::{fs, path::PathBuf};

use crate::recovery;

const GROUND: &str = "ground = off";

fn file() -> Option<PathBuf> {
    Some(recovery::folder()?.parent()?.join("view.txt"))
}

/// Whether to show the ground. It shows until someone turns it off.
pub fn shows_ground() -> bool {
    let text = file().and_then(|file| fs::read_to_string(file).ok());
    text.is_none_or(|text| !text.lines().any(|line| line.trim() == GROUND))
}

pub fn show_ground(shows: bool) {
    let Some(file) = file() else {
        return;
    };
    // Not worth a word if it fails: the switch still works until the app quits.
    if let Some(folder) = file.parent() {
        let _ = fs::create_dir_all(folder);
    }
    let _ = fs::write(
        file,
        if shows {
            "ground = on\n"
        } else {
            "ground = off\n"
        },
    );
}
