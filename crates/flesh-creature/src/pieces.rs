//! Ready-made pieces: ordinary `.flesh` files in a few folders. The program knows
//! nothing about any of them.

use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

use flesh_kernel::HeadMap;

use crate::body::properties;
use crate::carving;
use crate::graft::Piece;
use crate::layers::{Creature, Part};
use crate::value::Value;
use crate::{Library, library::creatures};

/// Where pieces can be. The first folder that has one wins: the one in `FLESH_PIECES`, then
/// those that come with the program, then the artist's own.
pub fn folders() -> Vec<PathBuf> {
    let chosen = std::env::var_os("FLESH_PIECES").map(PathBuf::from);
    let all = chosen.into_iter().chain(shipped()).chain(own_folder());
    all.filter(|folder| folder.is_dir()).collect()
}

/// `parts` in the `models` that come with the program.
fn shipped() -> Vec<PathBuf> {
    let models = folders_of("models", None).into_iter();
    let parts = models.map(|models| models.join("parts"));
    parts.filter(|folder| folder.is_dir()).collect()
}

/// The folders called `name` next to the program or above it, and then `own`. A Mac app has
/// them in `Resources`. Cargo can put the program anywhere, but tells it where its source is.
pub fn folders_of(name: &str, own: Option<PathBuf>) -> Vec<PathBuf> {
    let chosen = std::env::var_os(format!("FLESH_{}", name.to_uppercase())).map(PathBuf::from);
    let program = std::env::current_exe().unwrap_or_default();
    let source = std::env::var_os("CARGO_MANIFEST_DIR").map(PathBuf::from);
    let source = source.iter().flat_map(|source| source.ancestors());
    let above = program.ancestors().skip(1).chain(source);
    let shipped = above.flat_map(|up| ["", "Resources"].map(|folder| up.join(folder).join(name)));
    let all = chosen.into_iter().chain(shipped).chain(own);
    let mut folders: Vec<PathBuf> = Vec::new();
    for folder in all.filter(|folder| folder.is_dir()) {
        if !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    folders
}

/// The pieces that come with the program, by name, as they were when it was built. They are for
/// a program that was copied somewhere without its folder.
pub fn built_in() -> &'static [(&'static str, &'static str)] {
    include!(concat!(env!("OUT_DIR"), "/pieces.rs"))
}

/// The ones of those that count, next to the files that were `found`. None do if the program has
/// its folder: whoever takes a file out of there wants it gone.
pub fn without_file(
    found: &BTreeMap<String, PathBuf>,
) -> impl Iterator<Item = (&'static str, &'static str)> {
    spare(found, !shipped().is_empty())
}

fn spare(
    found: &BTreeMap<String, PathBuf>,
    has_folder: bool,
) -> impl Iterator<Item = (&'static str, &'static str)> {
    let all = built_in().iter().filter(move |_| !has_folder).copied();
    all.filter(|(name, _)| !found.contains_key(*name))
}

/// Where the artist's own pieces go, whether or not it is there yet.
pub fn own_folder() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(PathBuf::from(home).join("Documents/FleshCarver/Pieces"))
}

/// Something to drag out of a body.
#[derive(Clone, Debug)]
pub struct Ready {
    /// What its file is called.
    pub name: String,
    pub what: What,
}

#[derive(Clone, Debug)]
pub enum What {
    /// Bones side by side, made to measure.
    Fan(FanShape),
    /// Parts to copy.
    Parts(Arc<Piece>),
}

/// The `.flesh` files in some folders, by name. The ones in `own` win over others with the
/// same name.
pub fn files(folders: Vec<PathBuf>, own: Option<&Path>) -> BTreeMap<String, PathBuf> {
    let (mut folders, shipped): (Vec<_>, Vec<_>) = folders
        .into_iter()
        .partition(|folder| Some(folder.as_path()) == own);
    folders.extend(shipped);
    let mut found = BTreeMap::new();
    for folder in folders {
        let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
        for file in files.map(|file| file.path()) {
            let is_piece = file.extension().is_some_and(|end| end == "flesh");
            let Some(name) = file.file_stem().filter(|_| is_piece) else {
                continue;
            };
            let name = name.to_string_lossy().into_owned();
            found.entry(name).or_insert(file);
        }
    }
    found
}

/// Every piece there is, by name, and what is wrong with the files that hold none. The
/// artist's own wins over another one with the same name.
pub fn all() -> (Vec<Ready>, Vec<String>) {
    let found = files(folders(), own_folder().as_deref());
    let (mut pieces, mut notices) = (Vec::new(), Vec::new());
    for (name, text) in without_file(&found) {
        let (name, what) = (name.to_owned(), read(name, text));
        pieces.extend(what.ok().map(|what| Ready { name, what }));
    }
    for (name, file) in found {
        let text = std::fs::read_to_string(&file).map_err(|error| error.to_string());
        match text.and_then(|text| read(&name, &text)) {
            Ok(what) => pieces.push(Ready { name, what }),
            Err(problem) => notices.push(format!("{}: {problem}", file.display())),
        }
    }
    pieces.sort_by(|a, b| a.name.cmp(&b.name));
    (pieces, notices)
}

/// What the creature in a piece's file is called there. That can say more than the file's name,
/// which others count on.
pub fn called(text: &str) -> Option<String> {
    let mut library = Library::default();
    library.add("piece.flesh", text).ok()?;
    let name = creatures(&library.files[0].1).next()?.name()?.to_owned();
    Some(name)
}

/// Makes a piece out of the text of a file.
pub fn read(name: &str, text: &str) -> Result<What, String> {
    let mut library = Library::default();
    let file = format!("{name}.flesh");
    library
        .add(&*file, text)
        .map_err(|error| error.to_string())?;
    let first = creatures(&library.files[0].1).next();
    let first = first.and_then(|creature| Some(creature.name()?.to_owned()));
    let first = first.ok_or("there is no creature in it")?;
    let creature = library
        .creature(&first)
        .map_err(|error| error.to_string())?;
    match creature.parts.iter().find(|part| part.kind == "fan") {
        Some(fan) => Ok(What::Fan(FanShape::read(&creature, fan)?)),
        None => Ok(What::Parts(Arc::new(Piece {
            strokes: carving::strokes_in(text),
            ..Piece::read(&creature)?
        }))),
    }
}

/// The shape of a fan, whatever its size: a few limbs side by side, with skin between them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FanShape {
    /// How many limbs there are, and how many bones are in each.
    pub rays: usize,
    pub bones: usize,
    /// The angle from the first ray to the last.
    pub spread: f32,
    /// How thick they are at the start, relative to the length.
    pub thick: f32,
    /// How thick they are at the end, relative to the start.
    pub taper: f32,
    /// How much shorter the outer ones are.
    pub round: f32,
    /// How much longer the first one is than the last, or shorter below zero.
    pub slant: f32,
    /// How far apart the outer ones start, relative to the length.
    pub root: f32,
    /// How far out the skin goes. There is none at 0.
    pub skin: f32,
    /// How hollow its edge is.
    pub hollow: f32,
    /// Whether there is a head on each bone.
    pub has_heads: bool,
}

impl Default for FanShape {
    /// A single plain limb.
    fn default() -> Self {
        Self {
            rays: 1,
            bones: 2,
            spread: 0.75,
            thick: 0.1,
            taper: 0.7,
            round: 0.0,
            slant: 0.0,
            root: 0.4,
            skin: 0.0,
            hollow: 0.15,
            has_heads: false,
        }
    }
}

impl FanShape {
    /// The most bones side by side, and the most joints in each.
    pub const MOST_RAYS: usize = 12;
    pub const MOST_BONES: usize = 4;
    /// The widest that a fan spreads, in radians.
    pub const WIDEST: f32 = 3.6;

    fn read(creature: &Creature<'_>, part: &Part<'_>) -> Result<Self, String> {
        let mut notices = Vec::new();
        let sliders = creature.slider_values(&mut notices);
        let values = properties(part, &sliders, &mut notices);
        if let Some(notice) = notices.first() {
            return Err(notice.to_string());
        }
        let number = |name: &str, plain: f32, [low, high]: [f32; 2]| match values.get(name) {
            None => Ok::<_, String>(plain),
            Some(value) => {
                let value = value.number().filter(|value| value.is_finite());
                let value = value.ok_or(format!("`{name}` has to be a number"))?;
                Ok((value as f32).clamp(low, high))
            }
        };
        let count = |name: &str, plain: usize, most: usize| {
            number(name, plain as f32, [1.0, most as f32]).map(|n| n.round() as usize)
        };
        let is = |name: &str| match values.get(name) {
            None => Ok(false),
            Some(Value::Bool(is)) => Ok(*is),
            Some(_) => Err(format!("`{name}` is either true or false")),
        };
        let plain = Self::default();
        Ok(Self {
            rays: count("bones", plain.rays, Self::MOST_RAYS)?,
            bones: count("joints", plain.bones, Self::MOST_BONES)?,
            spread: number("spread", plain.spread, [0.0, Self::WIDEST])?,
            thick: number("thick", plain.thick, [0.01, 0.4])?,
            taper: number("taper", plain.taper, [0.05, 3.0])?,
            round: number("round", plain.round, [0.0, 0.8])?,
            slant: number("slant", plain.slant, [-1.0, 1.0])?,
            root: number("root", plain.root, [0.0, 2.0])?,
            skin: number("skin", plain.skin, [0.0, 1.0])?,
            hollow: number("hollow", plain.hollow, [0.0, 1.0])?,
            has_heads: is("heads")?,
        })
    }
}

/// What is in the file of the piece with this name. `None` if there is none.
pub fn text(name: &str) -> Option<String> {
    let is_plain = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | ' ');
    if name.is_empty() || !name.chars().all(is_plain) {
        return None;
    }
    let files = folders().into_iter();
    let mut files = files.map(|folder| folder.join(format!("{name}.flesh")));
    let text = files.find_map(|file| std::fs::read_to_string(file).ok());
    text.or_else(|| {
        let nothing = BTreeMap::new();
        let mut known = without_file(&nothing);
        let (_, text) = known.find(|(known, _)| *known == name)?;
        Some(text.to_owned())
    })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_without_its_folder_has_all_pieces() {
        let nothing = BTreeMap::new();
        let names: Vec<_> = spare(&nothing, false).map(|(name, _)| name).collect();
        assert!(
            names.contains(&"deer") && names.contains(&"claw"),
            "{names:?}"
        );
        for (name, text) in built_in() {
            assert!(read(name, text).is_ok(), "{name}");
        }
        // One that has a file is not there twice.
        let found = BTreeMap::from([("deer".to_owned(), PathBuf::new())]);
        assert!(spare(&found, false).all(|(name, _)| name != "deer"));
        // One that was taken out of the folder stays away.
        assert_eq!(spare(&nothing, true).count(), 0);
    }

    #[test]
    fn the_pieces_inside_are_the_ones_in_the_folder() {
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let folder = here.join("../../models/parts");
        // This package on its own has no such folder.
        if !here.join("../../models").is_dir() {
            return;
        }
        let texts = |folder: &Path| -> BTreeMap<String, String> {
            let files = files(vec![folder.to_owned()], None).into_iter();
            files
                .map(|(name, file)| (name, std::fs::read_to_string(file).unwrap()))
                .collect()
        };
        let there = texts(&folder);
        assert!(!there.is_empty());
        let copies = here.join("pieces");
        if std::env::var_os("FLESH_WRITE_MODELS").is_some() {
            for name in texts(&copies).keys() {
                std::fs::remove_file(copies.join(format!("{name}.flesh"))).unwrap();
            }
            for (name, text) in &there {
                std::fs::write(copies.join(format!("{name}.flesh")), text).unwrap();
            }
        }
        assert!(
            texts(&copies) == there,
            "crates/flesh-creature/pieces is a copy of models/parts and differs. Run this test with FLESH_WRITE_MODELS=1 to copy it again."
        );
    }
}
