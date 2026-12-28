//! Handing creatures to other tools.

use std::{
    error::Error,
    ffi::OsStr,
    fs::{self, File},
    io::{self, BufWriter},
    path::Path,
};

use flesh_creature::MaskLabel;
use flesh_kernel::{Armature, Field, Mask, Scar};
use flesh_mesh::{Model, Print, Size, Solid, Texture, bake, write_fbx, write_obj};
use rayon::prelude::*;

/// What to write, and how fine.
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// A file for each layer, named after the one that was asked for.
    pub in_layers: bool,
    /// Which level of detail an `.obj` has, from 0, the finest, to 2. An `.fbx` has them all.
    pub version: usize,
    /// How many times larger the real creature is, and the unit of the file.
    pub size: Size,
    /// How many pixels the textures have along each side.
    pub side: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            in_layers: false,
            version: 0,
            size: Size::default(),
            side: 2048,
        }
    }
}

/// Writes a creature for Blender, a game engine or a cloth tool. The ending of the file
/// picks the format. `original` is what it is a [variant](crate::Studio::original) of. An `.fbx` gets a folder with textures next to it. Returns what to tell
/// the artist.
pub fn export(
    name: &str,
    armature: &Armature,
    original: Option<&Armature>,
    flesh: &Field,
    scars: &[Vec<Scar>],
    masks: &[MaskLabel],
    path: &Path,
    settings: &Settings,
) -> Result<String, Box<dyn Error>> {
    let masks = masks.iter().filter(|mask| mask.exports);
    let masks: Vec<_> = masks
        .map(|label| {
            let mut mask = Mask::new(label.name.clone(), flesh);
            mask.follow(flesh, scars);
            mask
        })
        .collect();
    if !settings.in_layers {
        let mut model = Model::variant(name, armature, original, flesh)?;
        model.size = settings.size;
        return write(&model, scars, &masks, path, settings);
    }
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let ending = path.extension().unwrap_or_default().to_string_lossy();
    let mut layers = Model::layers(name, armature, original, flesh)?;
    for (_, model) in &mut layers {
        model.size = settings.size;
    }
    if layers.len() < 2 {
        return Err("it has nothing hard in it that could be a layer of its own".into());
    }
    let told = layers.iter().map(|(layer, model)| {
        // A creature may come from someone else, and must not pick the folder.
        let layer = layer.replace(|c: char| !c.is_alphanumeric() && c != '-', "_");
        let file = format!("{stem}_{layer}.{ending}");
        write(model, scars, &masks, &path.with_file_name(file), settings)
    });
    Ok(told.collect::<Result<Vec<_>, _>>()?.join(" "))
}

/// Writes a creature as one solid for a resin printer. `flesh` is how it
/// [stands](crate::Studio::standing_flesh). Returns what to tell the artist.
pub fn print(flesh: &Field, print: &Print, path: &Path) -> Result<String, Box<dyn Error>> {
    let solid = Solid::new(flesh, print)?;
    solid.write_stl(BufWriter::new(File::create(path)?))?;
    let file = path.file_name().unwrap_or_default().to_string_lossy();
    let mut told = format!(
        "Exported {file}, {:.0} mm at its longest, with {:.0} ml of resin",
        print.size,
        solid.volume.max(1.0)
    );
    if solid.drains > 0 {
        told += &format!(" and {} drain holes", solid.drains);
    }
    for notice in &solid.notices {
        told += &format!(". {notice}");
    }
    Ok(told + ".")
}

fn write(
    model: &Model,
    scars: &[Vec<Scar>],
    masks: &[Mask],
    path: &Path,
    settings: &Settings,
) -> Result<String, Box<dyn Error>> {
    let ending = path
        .extension()
        .and_then(OsStr::to_str)
        .map(str::to_lowercase);
    let version = match ending.as_deref() {
        Some("obj") => settings.version,
        _ => 0,
    };
    let file = path.file_name().unwrap_or_default().to_string_lossy();
    let mut told = format!("Exported {file} with {} quads", model.sizes()[version]);
    match ending.as_deref() {
        Some("obj") => {
            whole(path, |to| write_obj(model, version, to))?;
            told += ".";
        }
        Some("fbx") => {
            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
            let folder = format!("{stem}_textures");
            let textures = bake(model, scars.iter().flatten(), masks, settings.side);
            let there = path.with_file_name(&folder);
            fs::create_dir_all(&there)?;
            let saved = textures.par_iter().map(|texture| save(texture, &there));
            saved.collect::<io::Result<()>>()?;
            whole(path, |to| write_fbx(model, Some(&folder), to))?;
            told += &format!(". Its textures are in {folder}.");
        }
        _ => return Err("a mesh is an .fbx or an .obj file".into()),
    }
    for notice in &model.notices {
        told += &format!(" {notice}.");
    }
    Ok(told)
}

/// Writes a file in one step. A build that is stopped halfway must not take half a mesh for
/// a finished one the next time.
fn whole(path: &Path, write: impl FnOnce(BufWriter<&File>) -> io::Result<()>) -> io::Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".part");
    let part = path.with_file_name(name);
    let written = File::create(&part)
        .and_then(|file| write(BufWriter::new(&file)))
        .and_then(|()| fs::rename(&part, path));
    if written.is_err() {
        // The first error matters more than a leftover file.
        let _ = fs::remove_file(&part);
    }
    written
}

fn save(texture: &Texture, folder: &Path) -> io::Result<()> {
    let to = BufWriter::new(File::create(folder.join(texture.file()))?);
    let side = texture.side as u32;
    let mut png = png::Encoder::new(to, side, side);
    png.set_color(match texture.channels {
        1 => png::ColorType::Grayscale,
        _ => png::ColorType::Rgb,
    });
    if texture.shows == "color" {
        png.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    }
    let mut png = png.write_header()?;
    png.write_image_data(&texture.pixels)?;
    png.finish()?;
    Ok(())
}
