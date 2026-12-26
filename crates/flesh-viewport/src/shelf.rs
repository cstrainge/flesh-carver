//! Finding creatures and putting them on the table.

use std::{
    error::Error,
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
};

use flesh_creature::Document;
use flesh_viewport::{Studio, clawed_arm};

/// A creature that is ready to work on.
pub struct Creature {
    pub studio: Studio,
    /// Its file. The demo arm has none.
    pub path: Option<PathBuf>,
    /// What could not be drawn or read, and why.
    pub notices: Vec<String>,
}

impl Creature {
    pub fn demo() -> Self {
        let (arm, joints) = clawed_arm();
        Self {
            studio: Studio::new(arm, joints),
            path: None,
            notices: Vec::new(),
        }
    }

    /// Opens a creature's file. One that does not exist yet starts out as a ball of
    /// clay.
    pub fn open(path: &Path, sliders: &[(String, f64)]) -> Result<Self, Box<dyn Error>> {
        let is_new = !path.exists() && path.extension() == Some(OsStr::new("flesh"));
        let mut document = if is_new {
            Document::create(path)?
        } else {
            Document::open(path)?
        };
        let name = document.name().to_owned();
        for (slider, value) in sliders {
            if !document.set_slider(slider, *value) {
                let names = document.sliders().join(", ");
                return Err(format!("no slider {slider:?}. {name} has: {names}").into());
            }
        }
        let body = document.build();
        let notices = body.notices.iter().chain(document.carving_notices());
        let notices = notices.map(ToString::to_string).collect();
        if let Some(armature) = body.armature {
            armature.compile()?;
        }
        let mut studio =
            Studio::open(document).ok_or_else(|| format!("{name} has nothing to draw yet"))?;
        if is_new {
            // Most monsters have two sides that match.
            studio.set_mirror(true)?;
        }
        Ok(Self {
            studio,
            path: Some(path.to_owned()),
            notices,
        })
    }

    /// Starts a ball of clay on the shelf, under a name that is still free.
    pub fn start() -> Result<Self, Box<dyn Error>> {
        let shelf = shelf();
        fs::create_dir_all(&shelf)?;
        let path = (1..)
            .map(|i| match i {
                1 => shelf.join("monster.flesh"),
                i => shelf.join(format!("monster{i}.flesh")),
            })
            .find(|path| !path.exists() && !path.with_extension("carve").exists())
            .expect("there is always a higher number");
        Self::open(&path, &[])
    }
}

/// The folder where new creatures go.
pub fn shelf() -> PathBuf {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    let home = home.map(PathBuf::from).unwrap_or_default();
    home.join("Documents").join("FleshCarver")
}

/// The creatures on the shelf, with the one worked on last in front.
pub fn creatures() -> Vec<PathBuf> {
    let worked_on = |path: &Path| {
        let changed = |path: &Path| fs::metadata(path).and_then(|file| file.modified()).ok();
        changed(path).max(changed(&path.with_extension("carve")))
    };
    let files = |entry: io::Result<fs::DirEntry>| Some(entry.ok()?.path());
    let mut found: Vec<PathBuf> = fs::read_dir(shelf())
        .into_iter()
        .flatten()
        .filter_map(files)
        .filter(|path| path.extension() == Some(OsStr::new("flesh")))
        .collect();
    found.sort_by_cached_key(|path| std::cmp::Reverse(worked_on(path)));
    found
}

/// What to call a creature in the window.
pub fn name(path: &Path) -> String {
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
