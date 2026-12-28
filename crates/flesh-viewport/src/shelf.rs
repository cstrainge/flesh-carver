//! Finding creatures and putting them on the table.

use std::{
    error::Error,
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
};

use flesh_creature::{Clay, Document};
use flesh_viewport::{Studio, clawed_arm};

use crate::recovery::Work;

/// A creature that is ready to work on.
pub struct Creature {
    pub studio: Studio,
    /// Its file. The demo arm has none.
    pub path: Option<PathBuf>,
    /// Whether that file does not exist yet.
    pub is_new: bool,
    /// What could not be drawn or read, and why.
    pub notices: Vec<String>,
}

impl Creature {
    pub fn demo() -> Self {
        let arm = clawed_arm();
        Self {
            studio: Studio::new(arm),
            path: None,
            is_new: false,
            notices: Vec::new(),
        }
    }

    /// Opens a creature's file. One that does not exist yet starts out as a torso, and
    /// only gets there when it is saved.
    pub fn open(path: &Path, sliders: &[(String, f64)]) -> Result<Self, Box<dyn Error>> {
        Self::open_or_start(path, sliders, Clay::Torso)
    }

    fn open_or_start(
        path: &Path,
        sliders: &[(String, f64)],
        clay: Clay,
    ) -> Result<Self, Box<dyn Error>> {
        let is_new = !path.exists() && path.extension() == Some(OsStr::new("flesh"));
        let mut document = if is_new {
            Document::create_from(path, clay)?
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
        let mut studio = Studio::open_quickly(document)
            .ok_or_else(|| format!("{name} has nothing to draw yet"))?;
        if is_new {
            // Most creatures have two sides that match.
            studio.set_mirror(true);
            studio.set_clean();
        }
        Ok(Self {
            studio,
            path: Some(path.to_owned()),
            is_new,
            notices,
        })
    }

    /// Puts back what was not saved before a crash.
    pub fn restore(work: Work) -> Result<Self, Box<dyn Error>> {
        let studio = Studio::restore(&work.path, work.draft)?;
        Ok(Self {
            studio: studio.ok_or("it has nothing to draw")?,
            path: Some(work.path),
            is_new: work.is_new,
            notices: Vec::new(),
        })
    }

    /// Starts a new creature, with a name that is still free on the shelf.
    pub fn start(clay: Clay) -> Result<Self, Box<dyn Error>> {
        let shelf = shelf();
        let path = (1..)
            .map(|i| match i {
                1 => shelf.join("creature.flesh"),
                i => shelf.join(format!("creature{i}.flesh")),
            })
            .find(|path| !path.exists() && !path.with_extension("carve").exists())
            .expect("there is always a higher number");
        Self::open_or_start(&path, &[], clay)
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

/// The path with the ending that creatures have, whatever else is in the name.
pub fn with_ending(path: &Path) -> PathBuf {
    if path.extension() == Some(OsStr::new("flesh")) {
        return path.to_owned();
    }
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".flesh");
    path.with_file_name(name)
}

/// What to call a creature in the window.
pub fn name(path: &Path) -> String {
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_name_gets_the_ending() {
        for (typed, path) in [
            ("a/fang", "a/fang.flesh"),
            ("a/fang.flesh", "a/fang.flesh"),
            ("a/mr. fang", "a/mr. fang.flesh"),
        ] {
            assert_eq!(with_ending(Path::new(typed)), Path::new(path));
        }
    }
}
