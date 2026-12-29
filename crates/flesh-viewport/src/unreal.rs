//! Sending creatures into an Unreal project.
//!
//! A creature goes into `Saved/FleshCarver/NAME` of the project, with a file called `ready`
//! after everything else is there. A small plugin in the project, which is put there the first
//! time, brings it into the editor from then on. See `unreal/FleshCarver` in the repository.

use std::{
    error::Error,
    fs, io,
    path::{Path, PathBuf},
};

use flesh_mesh::{plain, unreal_file};

/// The plugin, with where each file goes.
const PLUGIN: [(&str, &str); 3] = [
    (
        "FleshCarver.uplugin",
        include_str!("../../../unreal/FleshCarver/FleshCarver.uplugin"),
    ),
    (
        "Content/Python/init_unreal.py",
        include_str!("../../../unreal/FleshCarver/Content/Python/init_unreal.py"),
    ),
    (
        "Content/Python/flesh_carver.py",
        include_str!("../../../unreal/FleshCarver/Content/Python/flesh_carver.py"),
    ),
];
/// How to tell our plugin from one of the same name.
const OURS: &str = "\"CreatedBy\": \"Flesh Carver\"";
const READY: &str = "ready";

/// An Unreal project on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    folder: PathBuf,
}

impl Project {
    /// Takes the project's file or its folder.
    pub fn open(path: &Path) -> Result<Self, Box<dyn Error>> {
        let is_project = |path: &Path| path.extension().is_some_and(|e| e == "uproject");
        if path.is_file() && is_project(path) {
            let folder = path.parent().filter(|folder| *folder != Path::new(""));
            let folder = folder.unwrap_or(Path::new(".")).to_owned();
            return Ok(Self { folder });
        }
        let mut files = fs::read_dir(path).into_iter().flatten().flatten();
        if files.any(|file| is_project(&file.path())) {
            let folder = path.to_owned();
            return Ok(Self { folder });
        }
        Err(format!("{} is not an Unreal project", path.display()).into())
    }

    /// What the folder is called, which is what people call the project.
    pub fn name(&self) -> String {
        let name = self.folder.file_name().unwrap_or_default();
        name.to_string_lossy().into_owned()
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Where the `.fbx` of a creature goes. Its name has to be a [name](name) for Unreal.
    pub fn file(&self, name: &str) -> PathBuf {
        self.folder_of(name).join(format!("{name}.fbx"))
    }

    fn folder_of(&self, name: &str) -> PathBuf {
        self.folder.join("Saved/FleshCarver").join(name)
    }

    /// Call it before the files are written, or the editor could take them half done.
    pub fn hold(&self, name: &str) -> io::Result<()> {
        fs::create_dir_all(self.folder_of(name))?;
        match fs::remove_file(self.folder_of(name).join(READY)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// Lets the editor have a creature whose files are all there. It learns what the moves are
    /// called, because Unreal picks names of its own when it reads them.
    pub fn release(&self, name: &str, moves: &[String]) -> io::Result<()> {
        let moves: Vec<_> = moves
            .iter()
            .map(|own| unreal_file(name, &plain(own)))
            .collect();
        let told = serde_json::json!({ "moves": moves });
        fs::write(self.folder_of(name).join(READY), told.to_string())
    }

    /// Puts the plugin into the project, or brings it up to date. Returns whether that changed
    /// anything, because an open editor only sees it after a restart.
    pub fn prepare(&self) -> Result<bool, Box<dyn Error>> {
        let folder = self.folder.join("Plugins/FleshCarver");
        if folder.exists() {
            let is_ours = fs::read_to_string(folder.join(PLUGIN[0].0))
                .is_ok_and(|plugin| plugin.contains(OURS));
            if !is_ours {
                let folder = folder.display();
                return Err(format!("{folder} belongs to something else").into());
            }
        }
        let mut has_changed = false;
        for (file, text) in PLUGIN {
            let path = folder.join(file);
            if fs::read_to_string(&path).is_ok_and(|there| there == text) {
                continue;
            }
            fs::create_dir_all(path.parent().expect("it is in the folder"))?;
            fs::write(path, text)?;
            has_changed = true;
        }
        Ok(has_changed)
    }
}

/// What a creature is called in Unreal, which takes few signs in names.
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

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("flesh-unreal-{}-{name}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn the_editor_gets_only_what_is_done() {
        let folder = folder("done");
        assert!(Project::open(&folder).is_err());
        fs::write(folder.join("Game.uproject"), "{}").unwrap();
        let project = Project::open(&folder.join("Game.uproject")).unwrap();
        assert_eq!(project, Project::open(&folder).unwrap());
        let ready = project.file("imp").with_file_name(READY);
        project.hold("imp").unwrap();
        assert!(!ready.exists());
        project.release("imp", &["look up".into()]).unwrap();
        let told = fs::read_to_string(&ready).unwrap();
        assert_eq!(told, r#"{"moves":["imp_look_up"]}"#);
        project.hold("imp").unwrap();
        assert!(!ready.exists());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_plugin_replaces_only_itself() {
        let folder = folder("plugin");
        fs::write(folder.join("Game.uproject"), "{}").unwrap();
        let project = Project::open(&folder).unwrap();
        assert!(project.prepare().unwrap());
        assert!(!project.prepare().unwrap());
        let plugin = folder.join("Plugins/FleshCarver/FleshCarver.uplugin");
        fs::write(&plugin, "{}").unwrap();
        assert!(project.prepare().is_err());
        assert_eq!(fs::read_to_string(plugin).unwrap(), "{}");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn names_fit_unreal() {
        assert_eq!(name("Nasty hound (2).b"), "Nasty_hound__2__b");
        assert_eq!(name("..."), "creature");
    }
}
