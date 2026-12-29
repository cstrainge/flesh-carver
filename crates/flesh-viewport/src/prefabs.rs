//! What there is to start from and to add: bodies, parts, and what the artist made. All of it
//! is a list for the window to show.

use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

use flesh_creature::{Clay, pieces};

use crate::{desk::Action, larder, paper, portrait, recovery, shelf, snapshot};

/// How big the pictures are that the program draws.
const SIZE: &str = "660x450";
/// How much closer than a window starts, since there are no panels around them.
const CLOSE: &str = "1.2";
/// The first picture after an update can take a minute, while the graphics card gets ready.
const LONGEST: Duration = Duration::from_secs(180);

/// How many bytes all of those can take up.
const MOST: u64 = 100 << 20;

/// Where in the grid something is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Tab {
    Bodies,
    Parts,
    /// Bodies and parts that the artist kept.
    Yours,
    /// Creatures that were worked on before.
    Recent,
}

impl Tab {
    pub const ALL: [Self; 4] = [Self::Bodies, Self::Parts, Self::Yours, Self::Recent];

    pub fn label(self) -> &'static str {
        match self {
            Self::Bodies => "Bodies",
            Self::Parts => "Parts",
            Self::Yours => "Yours",
            Self::Recent => "Open recent",
        }
    }
}

/// What a click does with the creature in front of the artist.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Does {
    /// Puts it away for a new one like this.
    Starts,
    /// Puts it away for this one.
    Opens,
    /// Takes this in hand, to pull it out of the body.
    Adds,
}

impl Does {
    /// To stand on it, so that it is clear before the click.
    pub fn label(self) -> &'static str {
        match self {
            Self::Starts => "Start from it",
            Self::Opens => "Open",
            Self::Adds => "Add to this one",
        }
    }
}

#[derive(Clone, Debug)]
pub enum Picture {
    /// A PNG.
    Ready(Arc<[u8]>),
    /// It is on its way.
    Soon,
    /// There is none, and there will not be one.
    Missing,
}

/// One thing in the grid.
#[derive(Clone, Debug)]
pub struct Prefab {
    pub name: String,
    pub tab: Tab,
    pub does: Does,
    pub picture: Picture,
    /// Why a click cannot do anything, if it cannot.
    pub problem: Option<String>,
    /// For the click.
    pub action: Action,
    /// Its file, if it has one that the artist could look for.
    pub path: Option<PathBuf>,
    /// The file that its picture is of.
    pub(crate) drawn_from: Option<PathBuf>,
    /// Whether to have it drawn if there is no picture. Creatures get theirs when the artist
    /// works on them.
    draws: bool,
}

/// What to know to look for a picture away from the window.
pub(crate) struct Sketch {
    path: PathBuf,
    draws: bool,
    is_creature: bool,
}

impl Sketch {
    /// The picture that there is, or whether there will be one.
    pub fn find(self) -> (PathBuf, Picture) {
        let beside = || {
            fs::read(self.path.with_extension("png"))
                .ok()
                .map(Arc::from)
        };
        let drawn = || portrait::look_at(&place(&self.path)?.1);
        // One that lies next to a creature can be of anything.
        let png = match self.is_creature {
            true => portrait::of(&self.path)
                .and_then(|png| paper::lay(&png, u32::MAX))
                .and_then(|(size, pixels)| snapshot::png(size, &pixels).ok())
                .map(Arc::from),
            false => beside().or_else(drawn).or_else(|| portrait::of(&self.path)),
        };
        let without = match self.draws {
            true => Picture::Soon,
            false => Picture::Missing,
        };
        (self.path, png.map_or(without, Picture::Ready))
    }
}

impl Prefab {
    pub(crate) fn sketch(&self) -> Option<Sketch> {
        Some(Sketch {
            path: self.drawn_from.clone()?,
            draws: self.draws,
            is_creature: self.tab == Tab::Recent,
        })
    }

    /// Whether it is one of those that somebody is looking for.
    pub fn is_like(&self, words: &str) -> bool {
        let name = self.name.to_lowercase();
        let mut words = words.split_whitespace();
        words.all(|word| name.contains(&word.to_lowercase()))
    }
}

/// Where the bodies go that the artist keeps, whether or not it is there yet.
pub fn own_bodies() -> PathBuf {
    shelf::shelf().join("Bodies")
}

/// The file of the body with this name.
pub fn body(name: &str) -> Option<PathBuf> {
    let own = own_bodies();
    let folders = pieces::folders_of("bodies", Some(own.clone()));
    pieces::files(folders, Some(&own)).remove(name)
}

/// Everything there is right now. `has_body` is whether there is a creature to add to.
pub fn all(has_body: bool) -> Vec<Prefab> {
    let made = |name: &str, action| Prefab {
        name: name.to_owned(),
        tab: Tab::Bodies,
        does: Does::Starts,
        picture: Picture::Missing,
        problem: None,
        action,
        path: None,
        drawn_from: None,
        draws: false,
    };
    let mut all = vec![
        made("Ball of clay", Action::New(Clay::Ball)),
        made("Bare torso", Action::New(Clay::Torso)),
        made("Sample arm", Action::Demo),
    ];
    let own = own_bodies();
    let bodies = pieces::folders_of("bodies", Some(own.clone()));
    let bodies = pieces::files(bodies, Some(&own)).into_iter();
    all.extend(bodies.map(|(name, path)| Prefab {
        tab: tab(&path, &own, Tab::Bodies),
        does: Does::Starts,
        picture: Picture::Soon,
        problem: shelf::problem(&path),
        action: Action::StartFrom(name.clone()),
        draws: true,
        name: nice(&name),
        drawn_from: Some(path.clone()),
        path: Some(path),
    }));
    let own = pieces::own_folder().unwrap_or_default();
    let files = pieces::files(pieces::folders(), Some(&own));
    let built_in = pieces::without_file(&files);
    let built_in = built_in.map(|(name, text)| (name.to_owned(), None, Ok(text.to_owned())));
    let mut parts: Vec<(String, Option<PathBuf>, Result<String, String>)> = built_in.collect();
    parts.extend(files.into_iter().map(|(name, path)| {
        let text = fs::read_to_string(&path).map_err(|error| error.to_string());
        (name, Some(path), text)
    }));
    parts.sort_by(|a, b| a.0.cmp(&b.0));
    all.extend(parts.into_iter().map(|(name, path, text)| {
        let read = text.clone().and_then(|text| pieces::read(&name, &text));
        // Only a file can be drawn.
        let drawn_from = path.clone().or_else(|| lay_out(&name, text.as_ref().ok()?));
        let called = text.ok().and_then(|text| pieces::called(&text));
        // A fan has no shape before it is pulled out.
        let has_shape = matches!(read, Ok(pieces::What::Parts(_)));
        let broken = read.err();
        let alone = (!has_body).then(|| "Start with a body, then add this to it.".to_owned());
        Prefab {
            tab: path
                .as_deref()
                .map_or(Tab::Parts, |path| tab(path, &own, Tab::Parts)),
            does: Does::Adds,
            picture: match drawn_from {
                Some(_) => Picture::Soon,
                None => Picture::Missing,
            },
            draws: has_shape,
            problem: broken.or(alone),
            action: Action::Piece(name.clone()),
            name: nice(called.as_deref().unwrap_or(&name)),
            path,
            drawn_from,
        }
    }));
    all.extend(shelf::creatures().into_iter().map(|path| Prefab {
        name: shelf::name(&path),
        tab: Tab::Recent,
        does: Does::Opens,
        picture: Picture::Soon,
        problem: shelf::problem(&path),
        action: Action::Open(path.clone()),
        draws: false,
        drawn_from: Some(path.clone()),
        path: Some(path),
    }));
    for prefab in &mut all {
        // Nothing can be drawn of what cannot be read.
        if prefab.problem.is_some() && prefab.does != Does::Adds {
            prefab.picture = Picture::Missing;
        }
    }
    all
}

/// The artist's own are together, whatever they are.
fn tab(path: &Path, own: &Path, otherwise: Tab) -> Tab {
    if path.starts_with(own) {
        Tab::Yours
    } else {
        otherwise
    }
}

/// Makes a file out of a piece that is only in the program, so that it can be drawn.
fn lay_out(name: &str, text: &str) -> Option<PathBuf> {
    let folder = recovery::data()?.join("Pieces");
    let file = folder.join(format!("{name}.flesh"));
    if fs::read_to_string(&file).ok().as_deref() != Some(text) {
        fs::create_dir_all(folder).ok()?;
        fs::write(&file, text).ok()?;
    }
    Some(file)
}

/// Where the pictures are that the program draws of bodies and parts.
pub(crate) fn pictures() -> Option<PathBuf> {
    Some(larder::caches()?.join("Pictures"))
}

/// Where the picture of a file goes: what all of its pictures start with, and the one of how
/// it is now.
fn place(path: &Path) -> Option<(String, PathBuf)> {
    let number = |what: &[&[u8]]| {
        let mut hasher = DefaultHasher::new();
        what.hash(&mut hasher);
        hasher.finish()
    };
    let file = format!("{:016x}", number(&[path.as_os_str().as_encoded_bytes()]));
    // A new version may draw it differently.
    let version = env!("CARGO_PKG_VERSION").as_bytes();
    let now = number(&[&fs::read(path).ok()?, version]);
    let picture = pictures()?.join(format!("{file}-{now:016x}.png"));
    Some((file, picture))
}

/// Draws a file with another copy of the program, so that the window is never held up and
/// nothing that goes wrong there can reach it. This takes a while.
pub(crate) fn draw(path: &Path) -> Picture {
    draw_with(std::env::current_exe().ok(), path).unwrap_or(Picture::Missing)
}

fn draw_with(program: Option<PathBuf>, path: &Path) -> Option<Picture> {
    let (file, picture) = place(path)?;
    let folder = picture.parent()?;
    fs::create_dir_all(folder).ok()?;
    let draft = folder.join(format!("{file}-{}.draft.png", std::process::id()));
    let mut command = Command::new(program?);
    command.arg(path).arg("--shot").arg(&draft);
    command.args(["--size", SIZE, "--zoom", CLOSE, "--no-bones"]);
    command.stdin(Stdio::null()).stdout(Stdio::null());
    command.stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Without a black window that flashes up.
        command.creation_flags(0x0800_0000);
    }
    let mut artist = command.spawn().ok()?;
    let start = Instant::now();
    let is_drawn = loop {
        match artist.try_wait() {
            Ok(Some(end)) => break end.success(),
            Ok(None) if start.elapsed() < LONGEST => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = artist.kill();
                let _ = artist.wait();
                break false;
            }
        }
    };
    let png = fs::read(&draft).ok().filter(|_| is_drawn);
    if png.is_some() {
        // How it looked before is of no use any more.
        let old = fs::read_dir(folder).into_iter().flatten().flatten();
        for old in old.filter(|old| old.path() != draft) {
            if old.file_name().to_string_lossy().starts_with(&file) {
                let _ = fs::remove_file(old.path());
            }
        }
        let _ = fs::rename(&draft, &picture);
        portrait::tidy(folder, SystemTime::now(), MOST);
        // Where they were before, among things that are worth keeping.
        if let Some(before) = recovery::data() {
            let _ = portrait::clear(&before.join("Pictures"));
        }
    } else {
        let _ = fs::remove_file(&draft);
    }
    Some(Picture::Ready(png?.into()))
}

/// The name of a file as a person would write it.
fn nice(name: &str) -> String {
    let name = name.replace('_', " ");
    let mut letters = name.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_ball_comes_first_and_parts_need_a_body() {
        let all = super::all(false);
        assert_eq!(all[0].action, Action::New(Clay::Ball));
        let parts = || all.iter().filter(|prefab| prefab.does == Does::Adds);
        let claw = parts().find(|part| part.name == "Claw").unwrap();
        assert_eq!(
            (claw.tab, &claw.action),
            (Tab::Parts, &Action::Piece("claw".into()))
        );
        assert!(parts().all(|part| part.problem.is_some()));
        let with_body = super::all(true);
        let claw = with_body.iter().find(|prefab| prefab.name == "Claw");
        assert_eq!(claw.unwrap().problem, None);
        assert!(claw.unwrap().is_like("cL"));
        // The one in `deer.flesh` says better what it is.
        assert!(with_body.iter().any(|prefab| prefab.name == "Deer head"));
    }

    #[test]
    fn a_picture_belongs_to_the_file_as_it_is_now() {
        let folder = std::env::temp_dir().join(format!("flesh_pictures_{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("thing.flesh");
        fs::write(&file, "one").unwrap();
        let before = place(&file).unwrap();
        assert_eq!(place(&file).unwrap(), before);
        fs::write(&file, "two").unwrap();
        let after = place(&file).unwrap();
        assert!(after.0 == before.0 && after.1 != before.1);
        let look = |draws, is_creature| {
            let path = file.clone();
            let sketch = Sketch {
                path,
                draws,
                is_creature,
            };
            sketch.find().1
        };
        assert!(matches!(look(true, false), Picture::Soon));
        assert!(matches!(look(false, false), Picture::Missing));
        fs::write(folder.join("thing.png"), "a picture").unwrap();
        assert!(matches!(look(true, false), Picture::Ready(_)));
        // A creature may have looked like that once, or never.
        assert!(matches!(look(false, true), Picture::Missing));
        // Without a program that can draw there is none, and nobody waits for it.
        assert!(draw_with(None, &file).is_none());
        fs::remove_dir_all(folder).unwrap();
    }
}
