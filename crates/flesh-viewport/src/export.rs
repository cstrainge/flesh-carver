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
use flesh_mesh::{Model, Texture, bake, write_fbx, write_obj};
use rayon::prelude::*;

/// How many pixels the textures of the skin have along each side.
const SIDE: usize = 2048;

/// Writes a creature for Blender, a game engine or a cloth tool. The ending of the file
/// picks the format. An `.fbx` gets a folder with textures next to it. In layers, every
/// layer gets a file, named after this one. Returns what to tell the artist.
pub fn export(
    name: &str,
    armature: &Armature,
    flesh: &Field,
    scars: &[Vec<Scar>],
    masks: &[MaskLabel],
    path: &Path,
    in_layers: bool,
) -> Result<String, Box<dyn Error>> {
    let masks = masks.iter().filter(|mask| mask.exports);
    let masks: Vec<_> = masks
        .map(|label| {
            let mut mask = Mask::new(label.name.clone(), flesh);
            mask.follow(flesh, scars);
            mask
        })
        .collect();
    if !in_layers {
        return write(&Model::new(name, armature, flesh)?, scars, &masks, path);
    }
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let ending = path.extension().unwrap_or_default().to_string_lossy();
    let layers = Model::layers(name, armature, flesh)?;
    if layers.len() < 2 {
        return Err("it has nothing hard in it that could be a layer of its own".into());
    }
    let told = layers.iter().map(|(layer, model)| {
        // A creature may come from someone else, and must not pick the folder.
        let layer = layer.replace(|c: char| !c.is_alphanumeric() && c != '-', "_");
        let file = format!("{stem}_{layer}.{ending}");
        write(model, scars, &masks, &path.with_file_name(file))
    });
    Ok(told.collect::<Result<Vec<_>, _>>()?.join(" "))
}

fn write(
    model: &Model,
    scars: &[Vec<Scar>],
    masks: &[Mask],
    path: &Path,
) -> Result<String, Box<dyn Error>> {
    let ending = path
        .extension()
        .and_then(OsStr::to_str)
        .map(str::to_lowercase);
    let file = path.file_name().unwrap_or_default().to_string_lossy();
    let mut told = format!("Exported {file} with {} quads", model.sizes()[0]);
    match ending.as_deref() {
        Some("obj") => {
            write_obj(model, 0, BufWriter::new(File::create(path)?))?;
            told += ".";
        }
        Some("fbx") => {
            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
            let folder = format!("{stem}_textures");
            let textures = bake(model, scars.iter().flatten(), masks, SIDE);
            let there = path.with_file_name(&folder);
            fs::create_dir_all(&there)?;
            let saved = textures.par_iter().map(|texture| save(texture, &there));
            saved.collect::<io::Result<()>>()?;
            let to = BufWriter::new(File::create(path)?);
            write_fbx(model, Some(&folder), to)?;
            told += &format!(". Its textures are in {folder}.");
        }
        _ => return Err("a mesh is an .fbx or an .obj file".into()),
    }
    for notice in &model.notices {
        told += &format!(" {notice}.");
    }
    Ok(told)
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
