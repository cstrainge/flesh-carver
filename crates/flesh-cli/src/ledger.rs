//! Remembers what was exported from what, so that a build only does what has changed.
//!
//! It is a hidden file in the folder of the exports. Without it, everything is made again.

use std::{
    env, fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

use flesh_viewport::export::{Exported, Settings, Skeleton};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::creature::Changes;
use flesh_creature::Document;

const FILE: &str = ".flesh-carver.json";

/// What was made for one variant.
#[derive(Serialize, Deserialize)]
pub struct Entry {
    /// Stands for everything that went in.
    key: String,
    /// The files that came out, inside the folder, and how long they are.
    files: Vec<(PathBuf, u64)>,
    pub skeleton: Skeleton,
}

/// One number for all that an export depends on: the creature before and after its
/// sliders were set, what it inherits, the options, and this version of the program.
pub fn key(
    name: &str,
    [original, document]: [&Document; 2],
    changes: &Changes,
    settings: &Settings,
) -> String {
    let mut hasher = DefaultHasher::new();
    program().hash(&mut hasher);
    name.hash(&mut hasher);
    // Its bones come from there.
    original.text().hash(&mut hasher);
    document.contents(document.carving()).hash(&mut hasher);
    document.inherited().for_each(|text| text.hash(&mut hasher));
    // The skin of an old head is in a file of its own.
    let heads = document
        .build()
        .armature
        .map(|body| format!("{:?}", body.heads()));
    heads.hash(&mut hasher);
    changes.fat.map(f32::to_bits).hash(&mut hasher);
    settings.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// The program itself, because the next version may export the same creature differently.
fn program() -> u64 {
    static PROGRAM: OnceLock<u64> = OnceLock::new();
    *PROGRAM.get_or_init(|| {
        let mut hasher = DefaultHasher::new();
        let program = env::current_exe().and_then(fs::read);
        program.unwrap_or_default().hash(&mut hasher);
        hasher.finish()
    })
}

fn read(folder: &Path) -> Map<String, Value> {
    let text = fs::read_to_string(folder.join(FILE)).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_default()
}

/// What was made of the same things before, if all of it is still there.
pub fn find(to: &Path, key: &str) -> Option<Entry> {
    let folder = to.parent()?;
    let entry = read(folder).remove(&*to.file_name()?.to_string_lossy())?;
    let entry: Entry = serde_json::from_value(entry).ok()?;
    let is_there = |(file, length): &(PathBuf, u64)| {
        fs::metadata(folder.join(file)).is_ok_and(|file| file.len() == *length)
    };
    (entry.key == key && entry.files.iter().all(is_there)).then_some(entry)
}

/// Writes down an export. If that fails, the next build does more than it has to, and nothing
/// else is wrong.
pub fn note(to: &Path, key: String, exported: &Exported) {
    static WRITING: Mutex<()> = Mutex::new(());
    let (Some(folder), Some(name)) = (to.parent(), to.file_name()) else {
        return;
    };
    let files = exported.files.iter().map(|file| {
        let length = fs::metadata(file).ok()?.len();
        Some((file.strip_prefix(folder).ok()?.to_owned(), length))
    });
    let Some(files) = files.collect() else {
        return;
    };
    let entry = Entry {
        key,
        files,
        skeleton: exported.skeleton.clone(),
    };
    let Ok(entry) = serde_json::to_value(entry) else {
        return;
    };
    let _one_at_a_time = WRITING.lock();
    let mut all = read(folder);
    all.insert(name.to_string_lossy().into_owned(), entry);
    let part = folder.join(format!("{FILE}.part"));
    let written = fs::write(&part, Value::Object(all).to_string());
    let _ = written.and_then(|()| fs::rename(&part, folder.join(FILE)));
}
