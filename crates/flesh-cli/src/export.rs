//! `export`: creatures in, files for a game engine out.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

use flesh_creature::Document;
use flesh_viewport::export::{Settings, export};

use crate::{
    Failure, Problem,
    args::{creatures, fat, number, slider, unit, value},
    creature::{Changes, studio},
    each,
};

pub const USAGE: &str = "\
Usage: flesh-carver export CREATURE... [options]

Makes a mesh of each creature at rest. A folder stands for all .flesh files in it. Files
that were exported before are replaced, creatures never are.

  --out FILE         Where to put it, for a single creature. Ends in .fbx or .obj
  --out-dir FOLDER   Where to put them, named after the creatures. The folder is made if
                     need be. Without either, they go next to their creatures
  --format fbx|obj   With --out-dir or neither: fbx (default) has bones, textures and all
                     levels of detail, obj has quads alone
  --set NAME=VALUE   Move a slider first. Can be repeated. The creature's file stays as it is
  --fat AMOUNT       From -1, skin and bones, to 1, plump
  --layers           Bones and flesh in a file each
  --lod N            For obj: which level of detail, from 0, the finest (default), to 2
  --unit UNIT        mm, cm, m, in or ft, for a tool that expects something else than
                     centimeters in an .fbx, which says so itself, and meters in an .obj
  --texture-size N   Pixels along each side of a texture (default 2048)
  --strict           Fail if anything in a creature cannot be read, instead of leaving it out";

pub fn run(args: Vec<String>) -> Result<(), Problem> {
    let mut args = args.into_iter();
    let mut named = Vec::new();
    let mut changes = Changes::default();
    let mut settings = Settings::default();
    let (mut out, mut folder, mut format, mut strict) = (None, None, None, false);
    let mut lod = None;
    while let Some(flag) = args.next() {
        let mut value = || value(&flag, &mut args);
        match &*flag {
            "--out" => out = Some(PathBuf::from(value()?)),
            "--out-dir" => folder = Some(PathBuf::from(value()?)),
            "--format" => format = Some(value()?),
            "--set" => changes.sliders.push(slider(&flag, &value()?)?),
            "--fat" => changes.fat = Some(fat(&value()?)?),
            "--layers" => settings.in_layers = true,
            "--lod" => lod = Some(number::<usize>(&flag, &value()?)?),
            "--texture-size" => settings.side = number(&flag, &value()?)?,
            "--unit" => settings.size.unit = Some(unit(&value()?)?),
            "--strict" => strict = true,
            _ if flag.starts_with('-') => return Err(format!("unknown option {flag:?}").into()),
            _ => named.push(flag.into()),
        }
    }
    if !(16..=8192).contains(&settings.side) {
        return Err("--texture-size goes from 16 to 8192".to_owned().into());
    }
    if out.is_some() && (folder.is_some() || format.is_some()) {
        let problem = "--out names the whole file, so leave out --out-dir and --format";
        return Err(problem.to_owned().into());
    }
    let ending = match &out {
        Some(out) => out.extension().unwrap_or_default().to_string_lossy().into(),
        None => format.unwrap_or("fbx".into()),
    };
    let ending = ending.to_lowercase();
    if ending != "fbx" && ending != "obj" {
        return Err("a mesh is an .fbx or an .obj file".to_owned().into());
    }
    if let Some(lod) = lod {
        if ending == "fbx" {
            return Err("an .fbx has all levels of detail, so leave out --lod"
                .to_owned()
                .into());
        }
        if lod > 2 {
            return Err("--lod goes from 0 to 2".to_owned().into());
        }
        settings.version = lod;
    }

    let from = creatures(named)?;
    if out.is_some() && from.len() > 1 {
        let problem = "--out is for a single creature. Use --out-dir for several";
        return Err(problem.to_owned().into());
    }
    let jobs: Vec<(PathBuf, PathBuf)> = from
        .into_iter()
        .map(|from| {
            let to = out.clone().unwrap_or_else(|| {
                let mut file = from.file_stem().unwrap_or_default().to_owned();
                file.push(format!(".{ending}"));
                match &folder {
                    Some(folder) => folder.join(file),
                    None => from.with_file_name(file),
                }
            });
            (from, to)
        })
        .collect();
    let mut taken = HashMap::new();
    for (from, to) in &jobs {
        // Some disks take `Imp` and `imp` for the same file.
        if let Some(other) = taken.insert(to.to_string_lossy().to_lowercase(), from) {
            let [other, from, to] = [other, from, to].map(|path| path.display());
            return Err(format!("{other} and {from} would both become {to}").into());
        }
    }
    each(
        &jobs,
        |(from, _)| from,
        |(from, to)| one(from, to, &changes, &settings, strict),
    )
}

fn one(
    from: &Path,
    to: &Path,
    changes: &Changes,
    settings: &Settings,
    strict: bool,
) -> Result<(), Failure> {
    // Before anything is changed, so that all variants of a file have the same bones.
    let original = Document::open(from)?.original();
    let studio = studio(from, changes, strict)?;
    let mut settings = *settings;
    settings.size.scale = studio.scale();
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder)
            .map_err(|error| format!("cannot make {}: {error}", folder.display()))?;
    }
    // The same name that the window gives it.
    let name = from.file_stem().unwrap_or_default().to_string_lossy();
    let told = export(
        &name,
        studio.armature(),
        original.as_ref(),
        &studio.resting_flesh(),
        studio.strokes(),
        studio.masks(),
        to,
        &settings,
    )
    .map_err(|error| format!("cannot export to {}: {error}", to.display()))?;
    println!("{}: {told}", from.display());
    Ok(())
}
