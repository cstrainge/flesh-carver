//! Ready-made pieces: ordinary `.flesh` files in a few folders. The program knows
//! nothing about any of them.

use std::{
    cell::RefCell,
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
};

use flesh_kernel::HeadMap;

use crate::{Library, library::creatures};

/// Where pieces can be. The first folder that has one wins: the one in `FLESH_PIECES`, then
/// `pieces` next to the program and in the folders above it, then the artist's own.
pub fn folders() -> Vec<PathBuf> {
    let chosen = std::env::var_os("FLESH_PIECES").map(PathBuf::from);
    let program = std::env::current_exe().unwrap_or_default();
    let shipped = program.ancestors().skip(1).map(|up| up.join("pieces"));
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    let own = home.map(|home| PathBuf::from(home).join("Documents/FleshCarver/Pieces"));
    let all = chosen.into_iter().chain(shipped).chain(own);
    all.filter(|folder| folder.is_dir()).collect()
}

/// The file of the piece with this name. `None` if there is none.
pub fn text(name: &str) -> Option<String> {
    let is_plain = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | ' ');
    if name.is_empty() || !name.chars().all(is_plain) {
        return None;
    }
    let files = folders().into_iter();
    let mut files = files.map(|folder| folder.join(format!("{name}.flesh")));
    files.find_map(|file| std::fs::read_to_string(file).ok())
}

/// The skin of the first head in a piece. Files from before heads had their own `skin` name
/// the animal that theirs came from.
pub(crate) fn skin(name: &str) -> Option<Arc<HeadMap>> {
    static KNOWN: Mutex<Option<HashMap<String, Option<Arc<HeadMap>>>>> = Mutex::new(None);
    thread_local! {
        /// What this thread is reading. A piece that names itself gets nothing, instead of
        /// going around forever.
        static READING: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }
    let known = || KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(skin) = known().get_or_insert_default().get(name) {
        return skin.clone();
    }
    if READING.with_borrow(|reading| reading.iter().any(|piece| piece == name)) {
        return None;
    }
    let text = text(name)?;
    READING.with_borrow_mut(|reading| reading.push(name.to_owned()));
    let skin = first_skin(name, &text);
    READING.with_borrow_mut(|reading| reading.pop());
    known()
        .get_or_insert_default()
        .insert(name.to_owned(), skin.clone());
    skin
}

fn first_skin(name: &str, text: &str) -> Option<Arc<HeadMap>> {
    let mut library = Library::default();
    library.add(name, text).ok()?;
    let first = creatures(&library.files[0].1).next()?.name()?.to_owned();
    let armature = library.creature(&first).ok()?.build().armature?;
    armature.heads().first().map(|head| head.map.clone())
}
