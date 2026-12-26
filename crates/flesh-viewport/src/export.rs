//! Handing creatures to other tools.

use std::{error::Error, ffi::OsStr, fs::File, io::BufWriter, path::Path};

use flesh_kernel::{Armature, Field};
use flesh_mesh::{Model, write_fbx, write_obj};

/// Writes a creature for Blender, a game engine or a cloth tool. The ending of the file
/// picks the format. Returns what to tell the artist.
pub fn export(
    name: &str,
    armature: &Armature,
    flesh: &Field,
    path: &Path,
) -> Result<String, Box<dyn Error>> {
    let model = Model::new(name, armature, flesh)?;
    let ending = path
        .extension()
        .and_then(OsStr::to_str)
        .map(str::to_lowercase);
    match ending.as_deref() {
        Some("obj") => write_obj(&model, 0, BufWriter::new(File::create(path)?))?,
        Some("fbx") => write_fbx(&model, BufWriter::new(File::create(path)?))?,
        _ => return Err("a mesh is an .fbx or an .obj file".into()),
    }
    let file = path.file_name().unwrap_or_default().to_string_lossy();
    let mut told = format!("Exported {file} with {} quads.", model.sizes()[0]);
    for notice in &model.notices {
        told += &format!(" {notice}.");
    }
    Ok(told)
}
