//! Sending creatures into the project of a game engine, whichever that is.
//!
//! Each engine has a module that knows how its projects work. All of them follow the same steps:
//! [`prepare`](Project::prepare) puts our plugin into the project, [`hold`](Project::hold) keeps
//! the engine away from a creature while its [file](Project::file) and textures are written, and
//! [`release`](Project::release) hands it over.

use std::{
    error::Error,
    fs, io,
    path::{Path, PathBuf},
};

use crate::{
    export::{Played, Settings},
    godot, unity, unreal,
};

/// What tells a plugin that a creature is whole.
pub(crate) const READY: &str = "ready";

/// The engines that creatures can be sent to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum EngineKind {
    Unreal,
    Godot,
    Unity,
}

impl EngineKind {
    pub const ALL: [Self; 3] = [Self::Unreal, Self::Godot, Self::Unity];

    pub fn name(self) -> &'static str {
        match self {
            Self::Unreal => "Unreal",
            Self::Godot => "Godot",
            Self::Unity => "Unity",
        }
    }

    /// The ending of the file that stands for a project. In Unity none does, so there it is
    /// that of a scene.
    pub fn ending(self) -> &'static str {
        match self {
            Self::Unreal => "uproject",
            Self::Godot => "godot",
            Self::Unity => "unity",
        }
    }
}

/// The project of a game on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Project {
    Unreal(unreal::Project),
    Godot(godot::Project),
    Unity(unity::Project),
}

impl Project {
    /// Takes the project's file or its folder, and finds out what it is for.
    pub fn open(path: &Path) -> Result<Self, Box<dyn Error>> {
        let is_godot = path.ends_with("project.godot") || path.join("project.godot").is_file();
        if is_godot {
            return Ok(Self::Godot(godot::Project::open(path)?));
        }
        if unity::Project::around(path).is_some() {
            return Ok(Self::Unity(unity::Project::open(path)?));
        }
        let unreal = unreal::Project::open(path);
        let nothing = |_| format!("{} is no Unreal, Unity or Godot project", path.display());
        Ok(Self::Unreal(unreal.map_err(nothing)?))
    }

    pub fn kind(&self) -> EngineKind {
        match self {
            Self::Unreal(_) => EngineKind::Unreal,
            Self::Godot(_) => EngineKind::Godot,
            Self::Unity(_) => EngineKind::Unity,
        }
    }

    pub fn folder(&self) -> &Path {
        match self {
            Self::Unreal(project) => project.folder(),
            Self::Godot(project) => project.folder(),
            Self::Unity(project) => project.folder(),
        }
    }

    /// What the folder is called, which is what people call the project.
    pub fn name(&self) -> String {
        let folder = fs::canonicalize(self.folder()).unwrap_or(self.folder().to_owned());
        let name = folder.file_name().unwrap_or_default();
        name.to_string_lossy().into_owned()
    }

    /// How a creature has to be written for it.
    pub fn settings(&self, settings: Settings) -> Settings {
        Settings {
            for_unreal: self.kind() == EngineKind::Unreal,
            for_unity: self.kind() == EngineKind::Unity,
            is_sent: true,
            ..settings
        }
    }

    /// Where the file of a creature goes. Its name has to be a [name](name) for engines.
    pub fn file(&self, name: &str) -> PathBuf {
        match self {
            Self::Unreal(project) => project.file(name),
            Self::Godot(project) => project.file(name),
            Self::Unity(project) => project.file(name),
        }
    }

    /// Call it before the files are written, or the engine could take them half done.
    pub fn hold(&self, name: &str) -> io::Result<()> {
        match self {
            Self::Unreal(project) => project.hold(name),
            Self::Godot(project) => project.hold(name),
            Self::Unity(project) => project.hold(name),
        }
    }

    /// Lets the engine have a creature whose files are all there.
    pub fn release(&self, name: &str, moves: &[Played]) -> io::Result<()> {
        match self {
            Self::Unreal(project) => project.release(name, moves),
            Self::Godot(project) => project.release(name, moves),
            Self::Unity(project) => project.release(name, moves),
        }
    }

    /// Puts our plugin into the project, or brings it up to date. Returns whether an editor that
    /// is open has to be restarted to see that.
    pub fn prepare(&self) -> Result<bool, Box<dyn Error>> {
        match self {
            Self::Unreal(project) => project.prepare(),
            Self::Godot(project) => project.prepare(),
            Self::Unity(project) => project.prepare().map(|()| false),
        }
    }
}

/// The program that makes games. Unity is not among them, because its Hub makes and opens its
/// projects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Engine {
    Unreal(unreal::Engine),
    Godot(godot::Engine),
}

impl Engine {
    /// `known` is where the artist said that it is.
    pub fn find(kind: EngineKind, known: Option<PathBuf>) -> Option<Self> {
        match kind {
            EngineKind::Unreal => unreal::Engine::newest(known).map(Self::Unreal),
            EngineKind::Godot => godot::Engine::find(known).map(Self::Godot),
            EngineKind::Unity => None,
        }
    }

    /// The one that somebody means who picks this file or folder.
    pub fn picked(kind: EngineKind, path: &Path) -> Option<Self> {
        match kind {
            EngineKind::Unreal => unreal::Engine::around(path).map(Self::Unreal),
            EngineKind::Godot => godot::Engine::at(path).map(Self::Godot),
            EngineKind::Unity => None,
        }
    }

    /// What [`Self::find`] can be told the next time.
    pub fn place(&self) -> &Path {
        match self {
            Self::Unreal(engine) => engine.folder(),
            Self::Godot(engine) => engine.program(),
        }
    }

    /// Makes an empty project in a new folder called like the file that was picked.
    pub fn create(&self, picked: &Path) -> Result<Project, Box<dyn Error>> {
        Ok(match self {
            Self::Unreal(engine) => Project::Unreal(unreal::Project::create(picked, engine)?),
            Self::Godot(_) => Project::Godot(godot::Project::create(picked)?),
        })
    }

    /// Opens a project and does not wait for it.
    pub fn edit(&self, project: &Project) -> Result<(), Box<dyn Error>> {
        match (self, project) {
            (Self::Unreal(engine), Project::Unreal(project)) => engine.edit(project),
            (Self::Godot(engine), Project::Godot(project)) => engine.edit(project),
            _ => Err("that project is for another engine".into()),
        }
    }
}

/// What a creature is called in an engine. They take few signs in names.
pub fn name(called: &str) -> String {
    let fine = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    let name: String = called
        .chars()
        .map(|c| if fine(c) { c } else { '_' })
        .collect();
    match name.chars().any(|c| c.is_ascii_alphanumeric()) {
        true => name,
        false => "creature".into(),
    }
}

/// Keeps a plugin away from what is written into a folder.
pub(crate) fn hold(folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    match fs::remove_file(folder.join(READY)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Writes the files of a plugin where they are missing or old. The first of them has `ours` in
/// it, and a folder with another one stays as it is. Returns whether anything changed.
pub(crate) fn install(
    folder: &Path,
    files: &[(&str, &str)],
    ours: &str,
) -> Result<bool, Box<dyn Error>> {
    if folder.exists() {
        let is_ours =
            fs::read_to_string(folder.join(files[0].0)).is_ok_and(|text| text.contains(ours));
        if !is_ours {
            let folder = folder.display();
            return Err(format!("{folder} belongs to something else").into());
        }
    }
    let mut has_changed = false;
    for (file, text) in files {
        let path = folder.join(file);
        if fs::read_to_string(&path).is_ok_and(|there| there == *text) {
            continue;
        }
        fs::create_dir_all(path.parent().expect("it is in the folder"))?;
        fs::write(path, text)?;
        has_changed = true;
    }
    Ok(has_changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_fit_engines() {
        assert_eq!(name("Nasty hound (2).b"), "Nasty_hound__2__b");
        assert_eq!(name("..."), "creature");
    }

    #[test]
    fn a_project_says_what_it_is_for() {
        let folder = std::env::temp_dir().join(format!("flesh-engines-{}", std::process::id()));
        let at = |name: &str, file: &str| {
            fs::create_dir_all(folder.join(name)).unwrap();
            fs::write(folder.join(name).join(file), "").unwrap();
            let project = Project::open(&folder.join(name)).unwrap();
            assert_eq!(
                project,
                Project::open(&folder.join(name).join(file)).unwrap()
            );
            project.kind()
        };
        assert_eq!(at("a", "Game.uproject"), EngineKind::Unreal);
        assert_eq!(at("b", "project.godot"), EngineKind::Godot);
        fs::create_dir_all(folder.join("c/Assets")).unwrap();
        fs::create_dir_all(folder.join("c/ProjectSettings")).unwrap();
        assert_eq!(
            at("c", "ProjectSettings/ProjectVersion.txt"),
            EngineKind::Unity
        );
        assert!(Project::open(&folder).is_err());
        fs::remove_dir_all(folder).unwrap();
    }
}
