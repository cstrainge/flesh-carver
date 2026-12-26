use std::io::{self, Write};

use crate::Model;

/// Writes one version of a creature as a Wavefront OBJ file, in meters, with y up. It has
/// the quads with their places in the textures and nothing else, which every tool can read.
pub fn write_obj(model: &Model, version: usize, mut to: impl Write) -> io::Result<()> {
    writeln!(to, "# {} from FleshCarver, in meters", model.name)?;
    let mut first = 1;
    let mut flat = 1;
    for piece in &model.pieces {
        let shape = &piece.versions[version];
        writeln!(to, "o {}", piece.name.replace(char::is_whitespace, "_"))?;
        for p in &shape.mesh.points {
            writeln!(to, "v {:.6} {:.6} {:.6}", p.x, p.y, p.z)?;
        }
        for n in &shape.normals {
            writeln!(to, "vn {:.4} {:.4} {:.4}", n.x, n.y, n.z)?;
        }
        writeln!(to, "s 1")?;
        let (places, corners) = shape.places();
        for p in &places {
            writeln!(to, "vt {:.6} {:.6}", p.x, p.y)?;
        }
        for (quad, corners) in shape.mesh.quads.iter().zip(corners.chunks(4)) {
            write!(to, "f")?;
            for (i, corner) in quad.iter().zip(corners) {
                write!(to, " {0}/{1}/{0}", i + first, corner + flat)?;
            }
            writeln!(to)?;
        }
        flat += places.len() as u32;
        first += shape.mesh.points.len() as u32;
    }
    to.flush()
}
