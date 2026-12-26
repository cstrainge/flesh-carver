use std::io::{self, Write};

use crate::Model;

/// Writes one version of a creature as a Wavefront OBJ file, in meters, with y up. It has
/// the quads and nothing else, which every tool can read.
pub fn write_obj(model: &Model, version: usize, mut to: impl Write) -> io::Result<()> {
    writeln!(to, "# {} from FleshCarver, in meters", model.name)?;
    let mut first = 1;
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
        for quad in &shape.mesh.quads {
            let [a, b, c, d] = quad.map(|i| i + first);
            writeln!(to, "f {a}//{a} {b}//{b} {c}//{c} {d}//{d}")?;
        }
        first += shape.mesh.points.len() as u32;
    }
    to.flush()
}
