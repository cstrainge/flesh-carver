//! Sending creatures into a Godot project.
//!
//! A creature is written into `.flesh_carver/NAME` of the project, which Godot doesn't look
//! into. Once it is whole it goes to `creatures/NAME`, and Godot imports it even without help. A
//! small add-on in the project does that at once, and puts the creature into the open scene. See
//! `crates/flesh-viewport/godot` in the repository.

use std::{
    env,
    error::Error,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

use crate::{
    engines::{READY, hold, install, name},
    export::Played,
};

/// The add-on, with where each file goes.
const ADDON: [(&str, &str); 3] = [
    (
        "plugin.cfg",
        include_str!("../godot/flesh_carver/plugin.cfg"),
    ),
    ("plugin.gd", include_str!("../godot/flesh_carver/plugin.gd")),
    ("skin.gd", include_str!("../godot/flesh_carver/skin.gd")),
];
/// How to tell our add-on from one of the same name.
const OURS: &str = "author=\"Flesh Carver\"";
const ENABLED: &str = "res://addons/flesh_carver/plugin.cfg";
const PROJECT: &str = "project.godot";
const INBOX: &str = ".flesh_carver";
/// Tells the add-on that a project has nothing in its scene yet.
const NEW: &str = "new";
/// What our materials show. The rest is for painting programs, and Godot would take minutes to
/// read all of it.
const SHOWN: [&str; 4] = ["_color.png", "_normal.png", "_orm.png", "_subsurface.png"];

/// A floor, a sun and a sky, with a camera that the add-on points at the creature.
const SCENE: &str = include_str!("../godot/main.tscn");

/// A Godot project on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    folder: PathBuf,
}

/// The Godot program on this computer. It needs no installer, so it can be anywhere.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Engine {
    program: PathBuf,
}

impl Engine {
    /// `known` is where the artist said that it is.
    pub fn find(known: Option<PathBuf>) -> Option<Self> {
        let ending = env::consts::EXE_SUFFIX;
        let paths = env::var_os("PATH").unwrap_or_default();
        let on_path = env::split_paths(&paths).flat_map(|folder| {
            ["godot", "godot4"].map(|name| folder.join(name.to_owned() + ending))
        });
        let usual = ["Godot", "Godot_mono"].map(|name| format!("/Applications/{name}.app").into());
        let usual = usual.into_iter().filter(|_| cfg!(target_os = "macos"));
        let mut all = known.into_iter().chain(usual).chain(on_path);
        all.find_map(|program| Self::at(&program))
    }

    /// The one that somebody means who picks this file.
    pub fn at(program: &Path) -> Option<Self> {
        let called = program.file_name()?.to_str()?;
        if !called.to_lowercase().contains("godot") || !program.exists() {
            return None;
        }
        // Next to it is one that only opens a second window full of text.
        let plain = program.with_file_name(called.replace("_console", ""));
        let program = if plain.exists() { &plain } else { program };
        Some(Self {
            program: program.to_owned(),
        })
    }

    pub fn program(&self) -> &Path {
        &self.program
    }

    /// Opens a project and does not wait for it.
    pub fn edit(&self, project: &Project) -> Result<(), Box<dyn Error>> {
        let mut open = if self.program.extension().is_some_and(|e| e == "app") {
            let mut open = Command::new("open");
            open.arg("-n").arg("-a").arg(&self.program).arg("--args");
            open
        } else {
            Command::new(&self.program)
        };
        let folder = fs::canonicalize(&project.folder)?;
        // Windows gives a path back that few programs take.
        let folder = folder.to_string_lossy().replace(r"\\?\", "");
        open.arg("--editor").arg("--path").arg(folder).spawn()?;
        Ok(())
    }
}

impl Project {
    /// Makes one in a new folder called like the file that was picked, with a scene for the
    /// creature to stand in.
    pub fn create(picked: &Path) -> Result<Self, Box<dyn Error>> {
        let called = name(&picked.file_stem().unwrap_or_default().to_string_lossy());
        let folder = picked.with_file_name(&called);
        if folder.exists() {
            return Err(format!("there already is a {called}. Pick another name").into());
        }
        fs::create_dir_all(folder.join(INBOX))?;
        let project = format!(
            "config_version=5\n\n[application]\n\nconfig/name=\"{called}\"\n\
             run/main_scene=\"res://main.tscn\"\n\
             config/features=PackedStringArray(\"Forward Plus\")\n"
        );
        fs::write(folder.join(PROJECT), project)?;
        fs::write(folder.join("main.tscn"), SCENE)?;
        fs::write(folder.join(".gitignore"), ".godot/\n")?;
        fs::write(folder.join(INBOX).join(NEW), "")?;
        Ok(Self { folder })
    }

    /// Takes the project's file or its folder.
    pub fn open(path: &Path) -> Result<Self, Box<dyn Error>> {
        let folder = match path.file_name() {
            Some(file) if file == PROJECT => match path.parent() {
                Some(folder) if folder != Path::new("") => folder,
                _ => Path::new("."),
            },
            _ => path,
        };
        let Ok(text) = fs::read_to_string(folder.join(PROJECT)) else {
            return Err(format!("{} is not a Godot project", path.display()).into());
        };
        let mut lines = text.lines().filter_map(|line| line.split_once('='));
        let version = lines.find(|(key, _)| key.trim() == "config_version");
        let version = version.and_then(|(_, version)| version.trim().parse::<u32>().ok());
        if version.is_some_and(|version| version < 5) {
            return Err("that project is for Godot 3, and creatures need Godot 4".into());
        }
        Ok(Self {
            folder: folder.to_owned(),
        })
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Where the `.glb` of a creature is written.
    pub fn file(&self, name: &str) -> PathBuf {
        self.waiting(name).join(format!("{name}.glb"))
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

    /// Lets Godot have a creature whose files are all there.
    pub fn release(&self, name: &str, moves: &[Played]) -> io::Result<()> {
        let from = self.waiting(name);
        let to = self.folder.join("creatures").join(name);
        let textures = format!("{name}_textures");
        fs::create_dir_all(to.join(&textures))?;
        for file in fs::read_dir(from.join(&textures))? {
            let file = file?.path();
            let called = file.file_name().unwrap_or_default().to_string_lossy();
            if SHOWN.iter().any(|shown| called.ends_with(shown)) {
                let there = to.join(&textures).join(&*called);
                fs::rename(&file, &there)?;
                // Godot keeps in here how to read it, and the artist may have changed that.
                let how = to.join(&textures).join(format!("{called}.import"));
                if !how.exists() {
                    let normal = called.replace("_orm.", "_normal.");
                    let has_normal = from.join(&textures).join(&normal).exists()
                        || to.join(&textures).join(&normal).exists();
                    let normal = has_normal.then(|| format!("{}/{textures}/{normal}", res(name)));
                    fs::write(how, reading(&called, normal.as_deref()))?;
                }
            } else {
                fs::remove_file(&file)?;
            }
        }
        // The body comes last, so that it never shows textures that aren't there.
        let body = format!("{name}.glb");
        fs::rename(from.join(&body), to.join(&body))?;
        let moves: Vec<&str> = moves.iter().map(|own| &*own.name).collect();
        let told = serde_json::json!({ "moves": moves });
        fs::write(from.join(READY), told.to_string())
    }

    /// Puts the add-on into the project and turns it on, or brings it up to date. Returns
    /// whether that changed anything, because an open editor only sees it after a restart.
    pub fn prepare(&self) -> Result<bool, Box<dyn Error>> {
        let folder = self.folder.join("addons/flesh_carver");
        let mut has_changed = install(&folder, &ADDON, OURS)?;
        let path = self.folder.join(PROJECT);
        let text = fs::read_to_string(&path)?;
        if let Some(text) = with_addon(&text) {
            // In one step, because nobody can do without this file.
            let part = self.folder.join("project.godot.part");
            fs::write(&part, text)?;
            fs::rename(part, path)?;
            has_changed = true;
        }
        Ok(has_changed)
    }
}

/// Where Godot finds a creature.
fn res(name: &str) -> String {
    format!("res://creatures/{name}")
}

/// How Godot has to read a texture. Without this it takes them for flat pictures, notices
/// when the creature is first drawn that they are not, and reads all of them again. `normal`
/// is what goes with it: from far away, bumps that are too small to see make it rougher.
fn reading(file: &str, normal: Option<&str>) -> String {
    let is_normal = file.ends_with("_normal.png");
    let mut text = format!(
        "[remap]\n\nimporter=\"texture\"\ntype=\"CompressedTexture2D\"\n\n[params]\n\n\
         compress/mode=2\ncompress/normal_map={}\nmipmaps/generate=true\n\
         detect_3d/compress_to=0\n",
        // 1 is on and 2 is off.
        if is_normal { 1 } else { 2 }
    );
    match normal {
        // Green is how rough it is.
        Some(normal) if file.ends_with("_orm.png") => {
            text += &format!("roughness/mode=3\nroughness/src_normal=\"{normal}\"\n");
        }
        _ => text += "roughness/mode=1\n",
    }
    text
}

/// The project's file with our add-on turned on, or `None` if it is.
fn with_addon(text: &str) -> Option<String> {
    const SECTION: &str = "[editor_plugins]";
    const LIST: &str = "enabled=PackedStringArray(";
    // The file may come from Windows.
    let end = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let own = format!("\"{ENABLED}\"");
    let Some(section) = text.find(SECTION) else {
        let text = text.trim_end();
        return Some(format!(
            "{text}{end}{end}{SECTION}{end}{end}{LIST}{own}){end}"
        ));
    };
    let inside = section + SECTION.len();
    let after = text[inside..]
        .find("\n[")
        .map_or(text.len(), |next| inside + next);
    let Some(list) = text[inside..after].find(LIST) else {
        let (before, after) = text.split_at(inside);
        return Some(format!("{before}{end}{end}{LIST}{own}){after}"));
    };
    let start = inside + list + LIST.len();
    let others = &text[start..after];
    let others = &others[..others.find(')')?];
    if others.contains(&own) {
        return None;
    }
    let comma = if others.trim().is_empty() { "" } else { ", " };
    let (before, after) = text.split_at(start);
    Some(format!("{before}{own}{comma}{after}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = env::temp_dir().join(format!("flesh-godot-{}-{name}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn godot_gets_only_what_is_done() {
        let folder = folder("done");
        assert!(Project::open(&folder).is_err());
        fs::write(folder.join(PROJECT), "config_version=4\n").unwrap();
        assert!(Project::open(&folder).is_err(), "that is Godot 3");
        fs::write(folder.join(PROJECT), "config_version=5\n").unwrap();
        let project = Project::open(&folder.join(PROJECT)).unwrap();
        assert_eq!(project, Project::open(&folder).unwrap());

        for body in ["old", "new"] {
            project.hold("imp").unwrap();
            assert!(!folder.join(".flesh_carver/imp/ready").exists());
            let textures = folder.join(".flesh_carver/imp/imp_textures");
            fs::create_dir_all(&textures).unwrap();
            fs::write(textures.join("skin_color.png"), body).unwrap();
            fs::write(textures.join("skin_limb.png"), body).unwrap();
            fs::write(project.file("imp"), body).unwrap();
            project
                .release(
                    "imp",
                    &[Played {
                        name: "look up".into(),
                        loops: false,
                    }],
                )
                .unwrap();
            let there = |file: &str| fs::read_to_string(folder.join("creatures/imp").join(file));
            assert_eq!(there("imp.glb").unwrap(), body);
            assert_eq!(there("imp_textures/skin_color.png").unwrap(), body);
            assert!(there("imp_textures/skin_limb.png").is_err());
            let how = folder.join("creatures/imp/imp_textures/skin_color.png.import");
            if body == "old" {
                assert!(
                    fs::read_to_string(&how)
                        .unwrap()
                        .contains("compress/mode=2")
                );
                fs::write(how, "mine").unwrap();
            } else {
                assert_eq!(fs::read_to_string(how).unwrap(), "mine");
            }
        }
        let told = fs::read_to_string(folder.join(".flesh_carver/imp/ready")).unwrap();
        assert_eq!(told, r#"{"moves":["look up"]}"#);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn turning_it_on_leaves_all_else_alone() {
        let on = |text: &str| {
            let text = with_addon(text).unwrap();
            assert_eq!(with_addon(&text), None, "once is enough");
            text
        };
        let own = "\"res://addons/flesh_carver/plugin.cfg\"";
        let list = |others: &str| format!("enabled=PackedStringArray({own}{others})");
        assert_eq!(
            on("a=1\n"),
            format!("a=1\n\n[editor_plugins]\n\n{}\n", list(""))
        );
        assert_eq!(
            on("a=1\r\n\r\n[editor_plugins]\r\n\r\n[rendering]\r\n"),
            format!(
                "a=1\r\n\r\n[editor_plugins]\r\n\r\n{}\r\n\r\n[rendering]\r\n",
                list("")
            )
        );
        let other = "\"res://addons/other/plugin.cfg\"";
        assert_eq!(
            on(&format!(
                "[editor_plugins]\n\nenabled=PackedStringArray({other})\n\n[input]\nb=2\n"
            )),
            format!(
                "[editor_plugins]\n\n{}\n\n[input]\nb=2\n",
                list(&format!(", {other}"))
            )
        );
    }

    #[test]
    fn a_new_project_is_one_that_can_be_sent_to() {
        let folder = folder("new");
        let picked = folder.join("Monster mash.godot");
        let project = Project::create(&picked).unwrap();
        assert_eq!(project, Project::open(project.folder()).unwrap());
        assert!(project.prepare().unwrap());
        assert!(!project.prepare().unwrap());
        assert!(Project::create(&picked).is_err());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn only_godot_is_godot() {
        let folder = folder("program");
        let at = |name: &str| {
            fs::write(folder.join(name), "").unwrap();
            Engine::at(&folder.join(name))
        };
        assert_eq!(at("notepad.exe"), None);
        assert!(at("Godot_v4.8_console.exe").is_some());
        let plain = at("Godot_v4.8.exe");
        assert!(plain.is_some());
        assert_eq!(at("Godot_v4.8_console.exe"), plain);
        assert_eq!(Engine::at(&folder.join("godot-gone")), None);
        fs::remove_dir_all(folder).unwrap();
    }
}
