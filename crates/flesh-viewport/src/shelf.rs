//! Finding creatures and putting them on the table.

use std::{
    collections::BTreeSet,
    error::Error,
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
};

use crate::{Studio, recovery::Work};
use flesh_creature::{Clay, Document, Draft};

/// The sample arm.
const ARM: &str = include_str!("../samples/arm.flesh");
/// What it does, as lines for its `carving` block. They have a file of their own because the
/// arm is made anew now and then.
const ARM_MOVES: &str = include_str!("../samples/arm_moves.txt");

/// A creature that is ready to work on.
pub struct Creature {
    pub studio: Studio,
    /// Its file. It is only there once the creature is saved.
    pub path: Option<PathBuf>,
    /// Whether that file does not exist yet.
    pub is_new: bool,
    /// What could not be drawn or read, and why.
    pub notices: Vec<String>,
    /// Whether it is only there because the artist has not picked a creature yet.
    pub is_sample: bool,
}

/// The sample arm with its moves.
fn moving_arm() -> String {
    match ARM.trim_end().strip_suffix('}') {
        Some(arm) => format!("{arm}{ARM_MOVES}}}\n"),
        None => ARM.to_owned(),
    }
}

/// What the program can start with if its `models` folder is not there, by name.
pub(crate) fn built_in() -> [(&'static str, String); 3] {
    let lump = |about: &str, clay| {
        let file = Path::new("creature.flesh");
        let lump = Document::create_from(file, clay).expect("clay is a creature");
        format!("// {about}\n{}", lump.text())
    };
    [
        (
            "ball-of-clay",
            lump(
                "Just a lump. Pull until you find who is in there.",
                Clay::Ball,
            ),
        ),
        (
            "bare-torso",
            lump("Hips, waist and chest, ready for limbs.", Clay::Torso),
        ),
        (
            "sample-arm",
            format!(
                "// Finished, from muscle to claw. Pose it, sculpt it, wreck it.\n{}",
                moving_arm()
            ),
        ),
    ]
}

/// Whether a file is the sample arm, which gets ready before anybody asks for it.
pub(crate) fn is_sample(path: &Path) -> bool {
    let [.., (_, arm)] = built_in();
    fs::read(path).is_ok_and(|text| text == arm.as_bytes())
}

impl Creature {
    /// The sample arm with all of its sculpting.
    pub fn demo() -> Self {
        let mut arm = Self::demo_quickly();
        arm.studio.finish_clay();
        arm
    }

    /// The same, but its sculpting still has to come.
    pub fn demo_quickly() -> Self {
        let path = free_place("arm");
        let draft = Draft {
            texts: [moving_arm(), String::new()],
            saved: [const { String::new() }; 2],
        };
        let studio = Studio::restore_quickly(&path, draft).ok().flatten();
        let mut studio = studio.expect("the sample arm can be drawn");
        studio.set_clean();
        studio.flex_when_played();
        Self {
            studio,
            path: Some(path),
            is_new: true,
            notices: Vec::new(),
            is_sample: true,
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
        let notices = check(&document)?;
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
            is_sample: false,
        })
    }

    /// Puts back what was not saved before a crash.
    pub fn restore(work: Work) -> Result<Self, Box<dyn Error>> {
        let studio = Studio::restore_quickly(&work.path, work.draft)?;
        let studio = studio.ok_or("it has nothing to draw")?;
        let notices = studio.document().map_or(Ok(Vec::new()), check)?;
        Ok(Self {
            studio,
            path: Some(work.path),
            is_new: work.is_new,
            notices,
            is_sample: false,
        })
    }

    /// Starts a new creature that is like the one in a file. That file stays as it is.
    pub fn start_from(path: &Path) -> Result<Self, Box<dyn Error>> {
        let model = Document::open(path)?;
        let notices = check(&model)?;
        let text = fs::read_to_string(path)?;
        let is_lump = is_lump(&model, &text);
        let draft = Draft {
            texts: [text, String::new()],
            saved: [const { String::new() }; 2],
        };
        // It is nobody yet, so it has no name either.
        let place = free_place(&if is_lump {
            "creature".into()
        } else {
            name(path)
        });
        let studio = Studio::restore_quickly(&place, draft)?;
        let mut studio = studio.ok_or("it has nothing to draw")?;
        if is_lump {
            // Most creatures have two sides that match.
            studio.set_mirror(true);
        }
        studio.set_clean();
        Ok(Self {
            studio,
            path: Some(place),
            is_new: true,
            notices,
            // With a shape already, the view and the tool are the ones for that.
            is_sample: !is_lump,
        })
    }

    /// Starts a new creature, with a name that is still free on the shelf.
    pub fn start(clay: Clay) -> Result<Self, Box<dyn Error>> {
        Self::open_or_start(&free_place("creature"), &[], clay)
    }
}

/// Reads a creature's file again, for one that is on the table already. Also returns what
/// could not be drawn or read.
pub(crate) fn read_again(path: &Path) -> Result<(Document, Vec<String>), Box<dyn Error>> {
    let document = Document::open(path)?;
    let notices = check(&document)?;
    Ok((document, notices))
}

/// Makes sure that a creature can be drawn, and tells what about it cannot.
fn check(document: &Document) -> Result<Vec<String>, Box<dyn Error>> {
    let body = document.build();
    if let Some(armature) = body.armature {
        armature.compile()?;
    }
    let notices = body.notices.iter().chain(document.carving_notices());
    Ok(notices.map(ToString::to_string).collect())
}

/// Whether there is only one limb, and nothing done to it.
fn is_lump(model: &Document, text: &str) -> bool {
    let body = model.build();
    let joints = body.points.iter().map(|point| &*point.joint);
    let limbs: BTreeSet<_> = joints
        .map(|joint| joint.split('.').next().unwrap_or(joint))
        .collect();
    limbs.len() == 1 && !text.contains("carving")
}

/// Why a file cannot be worked on, if it cannot. This does not look at the whole creature.
pub(crate) fn problem(path: &Path) -> Option<String> {
    Document::open(path).err().map(|error| error.to_string())
}

/// A file on the shelf that is not there yet, called `name` or `name2` and so on.
fn free_place(name: &str) -> PathBuf {
    let shelf = shelf();
    let mut places = (1..).map(|i| match i {
        1 => shelf.join(format!("{name}.flesh")),
        i => shelf.join(format!("{name}{i}.flesh")),
    });
    let place = places.find(|path| !path.exists() && !path.with_extension("carve").exists());
    place.expect("there is always a higher number")
}

/// The folder where new creatures go.
pub fn shelf() -> PathBuf {
    documents().join("FleshCarver")
}

pub fn documents() -> PathBuf {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    let home = home.map(PathBuf::from).unwrap_or_default();
    home.join("Documents")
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
    fn the_sample_arm_is_a_creature_like_any_other() {
        let arm = Creature::demo();
        assert!(arm.studio.can_save() && !arm.studio.is_unsaved());
        assert!(arm.studio.can_play());
        let draft = Draft {
            texts: [ARM.to_owned(), String::new()],
            saved: [const { String::new() }; 2],
        };
        let document = Document::restore(Path::new("arm.flesh"), draft).unwrap();
        let body = document.build();
        assert!(body.notices.is_empty(), "{:?}", body.notices);
        let notices = document.carving_notices();
        assert!(notices.is_empty(), "{notices:?}");
        // No joint of a limb that bends is left to turn any way it likes.
        let armature = body.armature.unwrap();
        for point in &body.points {
            let joint = armature.find(&point.joint).unwrap();
            let is_free = armature.turning(joint) == flesh_kernel::Turning::Free;
            assert!(!is_free || armature.is_tip(joint), "{}", point.joint);
        }
    }

    #[test]
    fn a_starter_model_is_stationery() {
        let folder = std::env::temp_dir().join(format!("flesh_starters_{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        for (name, text) in built_in() {
            let file = folder.join(format!("{name}.flesh"));
            fs::write(&file, &text).unwrap();
            let new = Creature::start_from(&file).unwrap();
            assert!(new.is_new && !new.studio.is_unsaved() && new.studio.can_save());
            assert_ne!(new.path.as_ref(), Some(&file), "saving cannot reach it");
            // A lump is nobody yet, and grows the same on both sides.
            let is_lump = name != "sample-arm";
            assert_eq!(new.is_sample, !is_lump, "{name}");
            assert_eq!(new.studio.is_mirrored(), is_lump, "{name}");
            assert_eq!(is_sample(&file), !is_lump, "{name}");
            assert_eq!(fs::read_to_string(&file).unwrap(), text);
        }
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn work_on_the_sample_arm_is_not_lost() {
        let mut arm = Creature::demo();
        assert!(arm.is_new, "saving asks for a name");
        arm.studio.set_mirror(true);
        assert!(arm.studio.is_unsaved(), "closing asks first");
        let folder = std::env::temp_dir().join(format!("sample-arm-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("mine.flesh");
        arm.studio.save_as(&path).unwrap();
        assert!(!arm.studio.is_unsaved());
        let opened = Creature::open(&path, &[]);
        std::fs::remove_dir_all(&folder).unwrap();
        let opened = opened.unwrap();
        assert!(opened.studio.is_mirrored());
        assert_eq!(opened.studio.strokes().len(), arm.studio.strokes().len());
        assert!(
            !Creature::demo().studio.is_mirrored(),
            "the sample stays as it was"
        );
    }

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
