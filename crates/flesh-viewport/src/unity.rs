//! Sending creatures into a Unity project.
//!
//! A creature goes into `.FleshCarver/NAME` of the project, where Unity doesn't look, with a file
//! called `ready` after everything else is there. A script in the project, which is put there the
//! first time, takes it from there into `Assets/Creatures/NAME`. See `unity/FleshCarver` next to
//! `src`.

use std::{
    error::Error,
    fs, io,
    path::{Path, PathBuf},
};

use crate::{
    engines::{READY, hold, install},
    export::Played,
};

/// The script, with where each file goes.
const PLUGIN: [(&str, &str); 2] = [
    (
        "Editor/FleshCarver.cs",
        include_str!("../unity/FleshCarver/Editor/FleshCarver.cs"),
    ),
    (
        "Editor/FleshCarver.Editor.asmdef",
        include_str!("../unity/FleshCarver/Editor/FleshCarver.Editor.asmdef"),
    ),
];
/// How to tell our script from one of the same name.
const OURS: &str = "Made by Flesh Carver";
/// Every project has it, and it says which Unity it is for.
const VERSION: &str = "ProjectSettings/ProjectVersion.txt";
const INBOX: &str = ".FleshCarver";
/// The first part of the version of Unity 6. What was before it was called after years.
const OLDEST: u32 = 6000;

/// A Unity project on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    folder: PathBuf,
}

impl Project {
    /// Takes the project's folder or anything in it, such as a scene, because no file stands for
    /// a whole project.
    pub fn open(path: &Path) -> Result<Self, Box<dyn Error>> {
        let folder = Self::around(path)
            .ok_or_else(|| format!("{} is not in a Unity project", path.display()))?;
        let text = fs::read_to_string(folder.join(VERSION))?;
        let version = text
            .lines()
            .find_map(|line| line.strip_prefix("m_EditorVersion:"));
        let first = version.and_then(|version| version.trim().split('.').next()?.parse().ok());
        if first.is_some_and(|first: u32| first < OLDEST) {
            return Err("that project is for an older Unity, and creatures need Unity 6".into());
        }
        Ok(Self {
            folder: folder.to_owned(),
        })
    }

    /// The folder of the project that something belongs to.
    pub fn around(path: &Path) -> Option<&Path> {
        path.ancestors()
            .find(|folder| folder.join(VERSION).is_file() && folder.join("Assets").is_dir())
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Where the `.fbx` of a creature is written.
    pub fn file(&self, name: &str) -> PathBuf {
        self.waiting(name).join(format!("{name}.fbx"))
    }

    fn waiting(&self, name: &str) -> PathBuf {
        self.folder.join(INBOX).join(name)
    }

    /// Call it before the files are written.
    pub fn hold(&self, name: &str) -> io::Result<()> {
        // What is in there is nobody's work, so it stays out of the project's history.
        fs::create_dir_all(self.folder.join(INBOX))?;
        fs::write(self.folder.join(INBOX).join(".gitignore"), "*\n")?;
        hold(&self.waiting(name))
    }

    /// Lets Unity have a creature whose files are all there. An `.fbx` can't say which moves go
    /// on and on.
    pub fn release(&self, name: &str, moves: &[Played]) -> io::Result<()> {
        let names: Vec<&str> = moves.iter().map(|own| &*own.name).collect();
        let loops = moves.iter().filter(|own| own.loops);
        let loops: Vec<&str> = loops.map(|own| &*own.name).collect();
        let told = serde_json::json!({ "moves": names, "loops": loops });
        fs::write(self.waiting(name).join(READY), told.to_string())
    }

    /// Puts the script into the project, or brings it up to date. Unity takes it in by itself,
    /// so nobody has to restart anything.
    pub fn prepare(&self) -> Result<(), Box<dyn Error>> {
        install(&self.folder.join("Assets/FleshCarver"), &PLUGIN, OURS)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unity_gets_only_what_is_done() {
        let folder = std::env::temp_dir().join(format!("flesh-unity-{}", std::process::id()));
        fs::create_dir_all(folder.join("Assets/Scenes")).unwrap();
        fs::create_dir_all(folder.join("ProjectSettings")).unwrap();
        assert!(Project::open(&folder).is_err());
        let is_for = |version: &str| {
            let text = format!("m_EditorVersion: {version}\nm_EditorVersionWithRevision: x\n");
            fs::write(folder.join(VERSION), text).unwrap();
            Project::open(&folder)
        };
        assert!(is_for("2022.3.10f1").is_err());
        let project = is_for("6000.3.2f1").unwrap();
        let scene = folder.join("Assets/Scenes/SampleScene.unity");
        assert_eq!(project, Project::open(&scene).unwrap());

        project.hold("imp").unwrap();
        let ready = folder.join(".FleshCarver/imp/ready");
        assert!(!ready.exists());
        let played = |name: &str, loops| Played {
            name: name.into(),
            loops,
        };
        project
            .release("imp", &[played("look up", true), played("paw", false)])
            .unwrap();
        let told = fs::read_to_string(&ready).unwrap();
        let told: serde_json::Value = serde_json::from_str(&told).unwrap();
        let right = serde_json::json!({ "loops": ["look up"], "moves": ["look up", "paw"] });
        assert_eq!(told, right);
        project.hold("imp").unwrap();
        assert!(!ready.exists());

        project.prepare().unwrap();
        let script = folder.join("Assets/FleshCarver/Editor/FleshCarver.cs");
        fs::write(&script, "mine").unwrap();
        assert!(project.prepare().is_err());
        assert_eq!(fs::read_to_string(script).unwrap(), "mine");
        fs::remove_dir_all(folder).unwrap();
    }
}
