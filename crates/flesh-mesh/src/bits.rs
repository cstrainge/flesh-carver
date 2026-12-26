//! Small hard things whose shape is known: eyeballs and teeth.

use std::{collections::HashMap, f32::consts::FRAC_PI_4};

use flesh_kernel::{PosedEye, PosedHead, Vec3};
use glam::{IVec3, Vec2};

use crate::{Mesh, Shape, unwrap::Flat};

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

/// Where a quad of the cube is when the cube is unfolded: four sides in a row, with the top
/// and the bottom at the first.
fn unfolded(quad: [Vec3; 4]) -> [Vec2; 4] {
    let middle = quad.iter().sum::<Vec3>() * 0.25;
    let most = middle.abs().max_element();
    quad.map(|p| {
        if middle.y == most {
            Vec2::new(p.x, 2.0 - p.z)
        } else if middle.y == -most {
            Vec2::new(p.x, p.z - 2.0)
        } else if middle.z == most {
            Vec2::new(p.x, p.y)
        } else if middle.x == most {
            Vec2::new(2.0 - p.z, p.y)
        } else if middle.z == -most {
            Vec2::new(4.0 - p.x, p.y)
        } else {
            Vec2::new(6.0 + p.z, p.y)
        }
    })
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
    // The half that looks is one island, with the pupil right in the middle, and the other
    // half is another.
    let flats = quads.iter().map(|quad: &[u32; 4]| {
        let ways = quad.map(|i| spread(points[i as usize]).normalize());
        let front = if ways.iter().map(|way| way.z).sum::<f32>() > 0.0 {
            1.0
        } else {
            -1.0
        };
        Flat {
            island: u32::from(front < 0.0),
            corners: ways.map(|way| {
                let far = (way.z * front).clamp(-1.0, 1.0).acos() * eye.size;
                Vec2::new(way.x * front, way.y).normalize_or_zero() * far
            }),
        }
    });
    let flats = flats.collect();
    let points = normals.iter().map(|out| eye.center + *out * eye.size);
    Shape {
        uvs: Vec::new(),
        open: Vec::new(),
        mesh: Mesh {
            flats,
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
        uvs: Vec::new(),
        open: Vec::new(),
        normals: Vec::new(),
        weights: Vec::new(),
    };
    let sided = head
        .teeth
        .iter()
        .flat_map(|tooth| [(tooth, 1.0), (tooth, -1.0)]);
    for (which, (tooth, side)) in sided.enumerate() {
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
        // Unfolded like a box, with its sides in a row.
        let long = tooth.tip.distance(tooth.root) * head.posed.length;
        let wide = 0.25 * std::f32::consts::PI * tooth.at(0.5).1 * head.posed.length;
        shape.mesh.flats.extend(sides.iter().map(|quad| {
            let corners = quad.map(|i| cube[i as usize]);
            Flat {
                island: which as u32,
                corners: unfolded(corners)
                    .map(|p| Vec2::new(p.x * wide, p.y * wide.max(0.5 * long))),
            }
        }));
        let joint = joints[usize::from(tooth.is_lower)];
        let moved = cube.iter().map(|_| vec![(joint, 1.0)]);
        shape.weights.extend(moved);
    }
    shape.normals = shape.mesh.normals();
    shape
}
