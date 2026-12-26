//! Small hard things whose shape is known: eyeballs and teeth.

use std::{collections::HashMap, f32::consts::FRAC_PI_4};

use flesh_kernel::{PosedEye, PosedHead, Vec3};
use glam::IVec3;

use crate::{Mesh, Shape};

/// A cube with so many quads along each edge. Its corners are at 1 and -1.
fn cube(count: i32) -> (Vec<Vec3>, Vec<[u32; 4]>) {
    let mut places = HashMap::new();
    let mut points = Vec::new();
    let mut quads = Vec::new();
    for (out, right) in [
        (IVec3::Z, IVec3::X),
        (-IVec3::Z, -IVec3::X),
        (IVec3::X, -IVec3::Z),
        (-IVec3::X, IVec3::Z),
        (IVec3::Y, IVec3::X),
        (-IVec3::Y, IVec3::X),
    ] {
        let up = out.cross(right);
        let mut point = |x: i32, y: i32| {
            let spot = out * count + right * (2 * x - count) + up * (2 * y - count);
            *places.entry(spot).or_insert_with(|| {
                points.push(spot.as_vec3() / count as f32);
                points.len() as u32 - 1
            })
        };
        for y in 0..count {
            for x in 0..count {
                let corners = [(x, y), (x + 1, y), (x + 1, y + 1), (x, y + 1)];
                quads.push(corners.map(|(x, y)| point(x, y)));
            }
        }
    }
    (points, quads)
}

/// Even steps on a cube would crowd at its corners on a ball.
fn spread(p: Vec3) -> Vec3 {
    (p * FRAC_PI_4).map(f32::tan)
}

/// An eyeball that one joint moves, as a cube that is blown up. One side is where it
/// looks.
pub(crate) fn ball(eye: &PosedEye, cuts: usize, joint: usize) -> Shape {
    let (points, quads) = cube(2 << cuts);
    let normals = points.iter().map(|p| eye.turn * spread(*p).normalize());
    let normals: Vec<Vec3> = normals.collect();
    let points = normals.iter().map(|out| eye.center + *out * eye.size);
    Shape {
        mesh: Mesh {
            points: points.collect(),
            quads,
            ..Mesh::default()
        },
        weights: vec![vec![(joint, 1.0)]; normals.len()],
        normals,
    }
}

/// All teeth of a head. The upper ones go with the first joint and the lower ones with the
/// second.
pub(crate) fn teeth(head: &PosedHead, count: usize, joints: [usize; 2]) -> Shape {
    let (cube, sides) = cube(count as i32);
    let mut shape = Shape {
        mesh: Mesh::default(),
        normals: Vec::new(),
        weights: Vec::new(),
    };
    let sided = head
        .teeth
        .iter()
        .flat_map(|tooth| [(tooth, 1.0), (tooth, -1.0)]);
    for (tooth, side) in sided {
        let along = (tooth.tip - tooth.root).normalize_or(Vec3::Y);
        // Turned so that the quads face out on either side.
        let right = along.cross(Vec3::Z).normalize_or(Vec3::X) * -side;
        let front = right.cross(along) * side;
        let place = |p: Vec3| {
            let (middle, wide) = tooth.at(0.5 + 0.5 * p.y);
            // Squares in a square become circles in a circle.
            let flat = Vec3::new(p.x, 0.0, p.z);
            let far = p.x.abs().max(p.z.abs());
            let out = spread(flat / far.max(1e-6)).normalize_or_zero() * far;
            let q = middle + (right * out.x + front * out.z) * wide;
            let q = match head.mouth {
                Some(mouth) if tooth.is_lower => mouth.dropped(q),
                _ => q,
            };
            head.posed.outside(Vec3::new(q.x * side, q.y, q.z))
        };
        let first = shape.mesh.points.len() as u32;
        shape.mesh.points.extend(cube.iter().map(|p| place(*p)));
        let quads = sides.iter().map(|quad| quad.map(|i| i + first));
        shape.mesh.quads.extend(quads);
        let joint = joints[usize::from(tooth.is_lower)];
        let moved = cube.iter().map(|_| vec![(joint, 1.0)]);
        shape.weights.extend(moved);
    }
    shape.normals = vec![Vec3::ZERO; shape.mesh.points.len()];
    for quad in &shape.mesh.quads {
        let [a, b, c, d] = quad.map(|i| shape.mesh.points[i as usize]);
        let out = (c - a).cross(d - b);
        quad.iter().for_each(|i| shape.normals[*i as usize] += out);
    }
    for normal in &mut shape.normals {
        *normal = normal.normalize_or(Vec3::Y);
    }
    shape
}
