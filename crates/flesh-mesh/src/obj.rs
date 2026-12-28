use std::io::{self, Write};

use crate::Model;

/// Writes one version of a creature as a Wavefront OBJ file, with y up. It has
/// the quads with their places in the textures and nothing else, which every tool can read.
pub fn write_obj(model: &Model, version: usize, mut to: impl Write) -> io::Result<()> {
    let unit = model.size.unit.unwrap_or(1.0);
    let scale = model.size.scale / unit;
    writeln!(to, "# {} from FleshCarver, 1 is {unit} m", model.name)?;
    // As fine for an ant as for a giant.
    let size = model.open.bounding_sphere().1 * scale;
    let digits = (5 - size.max(1e-9).log10().floor() as i32).clamp(0, 15) as usize;
    let mut first = 1;
    let mut flat = 1;
    let mut facing = 1;
    for piece in &model.pieces {
        let shape = &piece.versions[version];
        writeln!(to, "o {}", piece.name.replace(char::is_whitespace, "_"))?;
        for p in &shape.mesh.points {
            let [x, y, z] = (*p * scale).to_array();
            writeln!(to, "v {x:.digits$} {y:.digits$} {z:.digits$}")?;
        }
        let mut normals = shape.normals.clone();
        let quads = shape.mesh.quads.iter().enumerate();
        let ways = quads.map(|(k, quad)| {
            [0, 1, 2, 3].map(|corner| {
                let normal = shape.normal(k, corner);
                if normal == shape.normals[quad[corner] as usize] {
                    return quad[corner];
                }
                normals.push(normal);
                normals.len() as u32 - 1
            })
        });
        let ways: Vec<[u32; 4]> = ways.collect();
        for n in &normals {
            writeln!(to, "vn {:.4} {:.4} {:.4}", n.x, n.y, n.z)?;
        }
        writeln!(to, "s 1")?;
        let (places, corners) = shape.places();
        for p in &places {
            writeln!(to, "vt {:.6} {:.6}", p.x, p.y)?;
        }
        let quads = shape.mesh.quads.iter().zip(&ways);
        for ((quad, ways), corners) in quads.zip(corners.chunks(4)) {
            write!(to, "f")?;
            for ((i, way), corner) in quad.iter().zip(ways).zip(corners) {
                write!(to, " {}/{}/{}", i + first, corner + flat, way + facing)?;
            }
            writeln!(to)?;
        }
        flat += places.len() as u32;
        facing += normals.len() as u32;
        first += shape.mesh.points.len() as u32;
    }
    to.flush()
}
