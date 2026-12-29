//! Sending creatures into an Unreal project.
//!
//! A creature goes into `Saved/FleshCarver/NAME` of the project, with a file called `ready`
//! after everything else is there. A small plugin in the project, which is put there the first
//! time, brings it into the editor from then on. See `unreal/FleshCarver` in the repository.

use std::{
    env,
    error::Error,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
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
/// Tells the plugin that a project has no level of its own yet.
const NEW: &str = "Saved/FleshCarver/new";
/// What Unreal writes into a new project, so that light and shadow look as they do in one that it
/// made itself.
const LOOK: &str = "\
[/Script/Engine.RendererSettings]
r.AllowStaticLighting=False
r.GenerateMeshDistanceFields=True
r.DynamicGlobalIlluminationMethod=1
r.ReflectionMethod=1
r.SkinCache.CompileShaders=True
r.Shadow.Virtual.Enable=1

[/Script/WindowsTargetPlatform.WindowsTargetSettings]
DefaultGraphicsRHI=DefaultGraphicsRHI_DX12
-D3D12TargetedShaderFormats=PCD3D_SM5
+D3D12TargetedShaderFormats=PCD3D_SM6
";

/// An Unreal project on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    folder: PathBuf,
}

/// An Unreal Engine on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Engine {
    /// What projects say to ask for it.
    called: String,
    /// Like 5.9.
    version: (u64, u64),
    folder: PathBuf,
}

impl Engine {
    /// The newest one that can be found. `known` is where the artist said that one is.
    pub fn newest(known: Option<PathBuf>) -> Option<Self> {
        let folder = |name: &str| env::var_os(name).map(PathBuf::from);
        let [list, usual] = if cfg!(windows) {
            let list = folder("ProgramData").map(|list| list.join("Epic"));
            let usual = folder("ProgramFiles").map(|usual| usual.join("Epic Games"));
            [list, usual]
        } else {
            let list = folder("HOME").map(|home| home.join("Library/Application Support/Epic"));
            [list, Some("/Users/Shared/Epic Games".into())]
        };
        let list = list.map(|list| list.join("UnrealEngineLauncher/LauncherInstalled.dat"));
        let list = list.and_then(|list| fs::read_to_string(list).ok());
        let [builds, mut folders] = registered();
        folders.extend(known.map(|known| (String::new(), known)));
        let others = listed(&list.unwrap_or_default()).into_iter();
        let others = others.chain(usual.map(|usual| inside(&usual)).unwrap_or_default());
        folders.extend(others.map(|folder| (String::new(), folder)));
        Self::newest_of(builds.into_iter().chain(folders))
    }

    /// The newest of these folders, each with its name if it has one, and the first of those that
    /// are equally new. They may be long gone.
    fn newest_of(all: impl IntoIterator<Item = (String, PathBuf)>) -> Option<Self> {
        let all = all
            .into_iter()
            .filter_map(|(name, folder)| Self::at(name, folder));
        let mut newest: Option<Self> = None;
        for engine in all {
            if newest
                .as_ref()
                .is_none_or(|newest| engine.version > newest.version)
            {
                newest = Some(engine);
            }
        }
        newest
    }

    fn at(name: String, folder: PathBuf) -> Option<Self> {
        let told = fs::read_to_string(folder.join("Engine/Build/Build.version")).ok()?;
        let told: serde_json::Value = serde_json::from_str(&told).ok()?;
        let [major, minor] = ["MajorVersion", "MinorVersion"].map(|part| told[part].as_u64());
        let version = (major?, minor?);
        let called = match name.is_empty() {
            true => format!("{}.{}", version.0, version.1),
            false => name,
        };
        let engine = Self {
            called,
            version,
            folder,
        };
        engine.editor().exists().then_some(engine)
    }

    /// The one that somebody means who picks this folder, which may be around it or in it.
    pub fn around(picked: &Path) -> Option<Self> {
        let above = picked.ancestors().map(Path::to_owned);
        let all = above.chain(inside(picked));
        let mut all = all.filter_map(|folder| Self::at(String::new(), folder));
        all.next()
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    fn editor(&self) -> PathBuf {
        self.folder.join(match () {
            () if cfg!(windows) => "Engine/Binaries/Win64/UnrealEditor.exe",
            () if cfg!(target_os = "macos") => "Engine/Binaries/Mac/UnrealEditor.app",
            () => "Engine/Binaries/Linux/UnrealEditor",
        })
    }

    /// Opens a project and does not wait for it.
    pub fn edit(&self, project: &Project) -> Result<(), Box<dyn Error>> {
        let file = project.file_of_project()?;
        let mut open = if cfg!(target_os = "macos") {
            let mut open = Command::new("open");
            open.arg("-n").arg("-a").arg(self.editor()).arg("--args");
            open
        } else {
            Command::new(self.editor())
        };
        open.arg(file).spawn()?;
        Ok(())
    }
}

fn inside(folder: &Path) -> Vec<PathBuf> {
    let there = fs::read_dir(folder).into_iter().flatten().flatten();
    there.map(|entry| entry.path()).collect()
}

/// Where the launcher's list of all that it installed says that engines are.
fn listed(list: &str) -> Vec<PathBuf> {
    let list: serde_json::Value = serde_json::from_str(list).unwrap_or_default();
    let all = list["InstallationList"].as_array().into_iter().flatten();
    let engines = all.filter(|entry| {
        let name = entry["AppName"].as_str();
        name.is_some_and(|name| name.starts_with("UE_"))
    });
    let folders = engines.filter_map(|entry| Some(entry["InstallLocation"].as_str()?.into()));
    folders.collect()
}

/// The engines that Windows knows of: those with names of their own, then the others.
#[cfg(windows)]
fn registered() -> [Vec<(String, PathBuf)>; 2] {
    use winreg::{
        RegKey,
        enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
    };
    let mut named = Vec::new();
    let builds = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(builds) = builds.open_subkey(r"SOFTWARE\Epic Games\Unreal Engine\Builds") {
        for (name, _) in builds.enum_values().flatten() {
            if let Ok(folder) = builds.get_value::<String, _>(&name) {
                named.push((name, folder.into()));
            }
        }
    }
    let mut others = Vec::new();
    let all = RegKey::predef(HKEY_LOCAL_MACHINE);
    if let Ok(all) = all.open_subkey(r"SOFTWARE\EpicGames\Unreal Engine") {
        for version in all.enum_keys().flatten() {
            let engine = all.open_subkey(version);
            let folder = engine.and_then(|e| e.get_value::<String, _>("InstalledDirectory"));
            others.extend(folder.map(|folder| (String::new(), folder.into())));
        }
    }
    [named, others]
}

#[cfg(not(windows))]
fn registered() -> [Vec<(String, PathBuf)>; 2] {
    Default::default()
}

impl Project {
    /// Makes an empty one in a new folder called like the file that was picked.
    pub fn create(picked: &Path, engine: &Engine) -> Result<Self, Box<dyn Error>> {
        let name = project_name(&picked.file_stem().unwrap_or_default().to_string_lossy());
        let folder = picked.with_file_name(&name);
        if folder.exists() {
            return Err(format!("there already is a {name}. Pick another name").into());
        }
        let project = serde_json::json!({
            "FileVersion": 3,
            "EngineAssociation": engine.called,
            "Category": "",
            "Description": "",
        });
        fs::create_dir_all(folder.join("Config"))?;
        fs::create_dir_all(folder.join("Content"))?;
        fs::write(folder.join("Config/DefaultEngine.ini"), LOOK)?;
        fs::create_dir_all(folder.join("Saved/FleshCarver"))?;
        fs::write(folder.join(NEW), "")?;
        let text = serde_json::to_string_pretty(&project)?;
        fs::write(folder.join(format!("{name}.uproject")), text)?;
        Ok(Self { folder })
    }

    fn file_of_project(&self) -> Result<PathBuf, Box<dyn Error>> {
        let files = fs::read_dir(&self.folder)?
            .flatten()
            .map(|file| file.path());
        let mut files = files.filter(|file| file.extension().is_some_and(|e| e == "uproject"));
        Ok(files.next().ok_or("it has no .uproject file")?)
    }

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

/// What a project is called, which Unreal wants to begin with a letter and to have no other
/// signs than `_`.
fn project_name(called: &str) -> String {
    let name = name(called).replace('-', "_");
    match name.starts_with(|c: char| c.is_ascii_alphabetic()) {
        true => name,
        false => format!("Game_{name}"),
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
    fn a_new_project_is_one_that_can_be_sent_to() {
        let folder = folder("new");
        let engine = Engine {
            called: "5.9".into(),
            version: (5, 9),
            folder: folder.clone(),
        };
        let picked = folder.join("Monster mash-2.uproject");
        let project = Project::create(&picked, &engine).unwrap();
        assert_eq!(project.name(), "Monster_mash_2");
        assert_eq!(project, Project::open(project.folder()).unwrap());
        let text = fs::read_to_string(project.file_of_project().unwrap()).unwrap();
        assert!(text.contains(r#""EngineAssociation": "5.9""#), "{text}");
        assert!(project.prepare().unwrap());
        fs::write(project.folder().join("mine"), "").unwrap();
        assert!(Project::create(&picked, &engine).is_err());
        assert!(project.folder().join("mine").exists());
        fs::remove_dir_all(folder).unwrap();
    }

    fn install(folder: &Path, version: (u64, u64)) {
        let engine = Engine {
            called: String::new(),
            version,
            folder: folder.to_owned(),
        };
        fs::create_dir_all(engine.editor().parent().unwrap()).unwrap();
        fs::write(engine.editor(), "").unwrap();
        fs::create_dir_all(folder.join("Engine/Build")).unwrap();
        let (major, minor) = version;
        let told = format!(r#"{{"MajorVersion": {major}, "MinorVersion": {minor}}}"#);
        fs::write(folder.join("Engine/Build/Build.version"), told).unwrap();
    }

    #[test]
    fn the_newest_engine_that_is_still_there_wins() {
        let folder = folder("engines");
        let at = |name: &str| folder.join(name);
        install(&at("UE_5.9"), (5, 9));
        install(&at("own"), (5, 10));
        // Taken off again, but some of it stayed.
        install(&at("half"), (5, 11));
        fs::remove_dir_all(at("half/Engine/Binaries")).unwrap();
        let all = [
            ("5.9", "UE_5.9"),
            ("{a-build-of-my-own}", "own"),
            ("", "own"),
            ("", "half"),
            ("", "gone"),
        ];
        let find = |all: &[(&str, &str)]| {
            Engine::newest_of(
                all.iter()
                    .map(|(name, folder)| ((*name).into(), at(folder))),
            )
        };
        assert_eq!(find(&all).unwrap().called, "{a-build-of-my-own}");
        assert_eq!(find(&all[..1]).unwrap().called, "5.9");
        assert_eq!(find(&all[2..]).unwrap().called, "5.10");
        assert_eq!(find(&all[3..]), None);

        let list = r#"{"InstallationList": [
            {"InstallLocation": "D:\\Epic\\UE_5.9", "AppName": "UE_5.9"},
            {"InstallLocation": "D:\\Epic\\Bridge", "AppName": "Bridge"}
        ]}"#;
        assert_eq!(listed(list), [Path::new(r"D:\Epic\UE_5.9")]);
        assert!(listed("").is_empty());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn any_folder_around_an_engine_will_do() {
        let folder = folder("around");
        let engine = folder.join("UE_5.9");
        install(&engine, (5, 9));
        for picked in [&folder, &engine, &engine.join("Engine/Binaries")] {
            assert_eq!(Engine::around(picked).unwrap().folder(), engine);
        }
        assert_eq!(Engine::around(&std::env::temp_dir().join("nowhere")), None);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn names_fit_unreal() {
        assert_eq!(project_name("3 worms"), "Game_3_worms");
        assert_eq!(name("Nasty hound (2).b"), "Nasty_hound__2__b");
        assert_eq!(name("..."), "creature");
    }
}
