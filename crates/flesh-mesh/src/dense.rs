use std::collections::HashMap;

use flesh_kernel::Vec3;
use rayon::prelude::*;

use crate::Surface;

/// Cells along one side of a block that is sampled or skipped as a whole.
const BLOCK: i32 = 8;
/// A cube cut into six tetrahedra around its diagonal. Neighboring cubes agree on how
/// their shared side is cut, so the surface through them has no holes.
const TETRAHEDRA: [[usize; 4]; 6] = [
    [0, 1, 3, 7],
    [0, 3, 2, 7],
    [0, 2, 6, 7],
    [0, 6, 4, 7],
    [0, 4, 5, 7],
    [0, 5, 1, 7],
];

/// A fine triangle mesh of a surface, only there to be measured. Every edge has
/// exactly two faces.
pub(crate) struct Dense {
    pub points: Vec<Vec3>,
    /// Counterclockwise from outside.
    pub faces: Vec<[u32; 3]>,
    /// The neighbors of each point, in order around it.
    pub around: Vec<Vec<u32>>,
    /// The face to the left of each directed edge.
    left: HashMap<(u32, u32), u32>,
}

impl Dense {
    /// Triangles about `cell` across.
    pub fn new(surface: Surface, cell: f32) -> Self {
        let (center, radius) = surface.bounds();
        let low = center - Vec3::splat(radius + 2.0 * cell);
        let blocks = ((2.0 * radius / cell + 4.0) as i32) / BLOCK + 1;
        let at = |c: [i32; 3]| low + Vec3::new(c[0] as f32, c[1] as f32, c[2] as f32) * cell;

        // A lattice point is a number, so that an edge between two is a pair of them.
        let side = i64::from(blocks * BLOCK + 1);
        let number =
            |c: [i32; 3]| (i64::from(c[2]) * side + i64::from(c[1])) * side + i64::from(c[0]);
        type Corner = ((i64, i64), Vec3);
        let triangles: Vec<[Corner; 3]> = (0..blocks * blocks * blocks)
            .into_par_iter()
            .flat_map_iter(|block| {
                let origin = [
                    block % blocks,
                    block / blocks % blocks,
                    block / blocks / blocks,
                ]
                .map(|c| c * BLOCK);
                let mut found = Vec::new();
                let middle = at(origin) + Vec3::splat(0.5 * BLOCK as f32 * cell);
                let half = 0.5 * BLOCK as f32 * cell * 3f32.sqrt();
                if surface.clearance(middle) > half {
                    return found.into_iter();
                }
                let n = BLOCK as usize + 1;
                let index = |c: [usize; 3]| (c[2] * n + c[1]) * n + c[0];
                let place = |c: [usize; 3]| std::array::from_fn(|i| origin[i] + c[i] as i32);
                let values: Vec<f32> = (0..n * n * n)
                    .map(|i| surface.distance(at(place([i % n, i / n % n, i / n / n]))))
                    .collect();
                for cube in 0..(n - 1) * (n - 1) * (n - 1) {
                    let m = n - 1;
                    let base = [cube % m, cube / m % m, cube / m / m];
                    let corners: [[usize; 3]; 8] = std::array::from_fn(|i| {
                        [
                            base[0] + (i & 1),
                            base[1] + (i >> 1 & 1),
                            base[2] + (i >> 2),
                        ]
                    });
                    let value = corners.map(|c| values[index(c)]);
                    if value.iter().all(|v| *v < 0.0) || value.iter().all(|v| *v >= 0.0) {
                        continue;
                    }
                    let cut = |a: usize, b: usize| -> Corner {
                        let (na, nb) = (number(place(corners[a])), number(place(corners[b])));
                        // The same way around from every cube, so that all agree exactly.
                        let (a, b, na, nb) = if na < nb {
                            (a, b, na, nb)
                        } else {
                            (b, a, nb, na)
                        };
                        let t = (value[a] / (value[a] - value[b])).clamp(0.02, 0.98);
                        (
                            (na, nb),
                            at(place(corners[a])).lerp(at(place(corners[b])), t),
                        )
                    };
                    for tetrahedron in TETRAHEDRA {
                        cut_tetrahedron(tetrahedron, &value, &cut, &mut found);
                    }
                }
                found.into_iter()
            })
            .collect();

        let mut ids = HashMap::new();
        let mut points = Vec::new();
        let faces = triangles.iter().map(|corners| {
            corners.map(|(edge, p)| {
                *ids.entry(edge).or_insert_with(|| {
                    points.push(p);
                    points.len() as u32 - 1
                })
            })
        });
        let faces: Vec<[u32; 3]> = faces.collect();
        Self::from_faces(points, faces)
    }

    fn from_faces(points: Vec<Vec3>, faces: Vec<[u32; 3]>) -> Self {
        let mut left = HashMap::with_capacity(faces.len() * 3);
        for (i, [a, b, c]) in faces.iter().enumerate() {
            for edge in [(*a, *b), (*b, *c), (*c, *a)] {
                left.insert(edge, i as u32);
            }
        }
        let mut first = vec![u32::MAX; points.len()];
        for [a, b, c] in &faces {
            first[*a as usize] = *b;
            first[*b as usize] = *c;
            first[*c as usize] = *a;
        }
        let around = first.iter().enumerate().map(|(i, first)| {
            let mut ring = Vec::with_capacity(6);
            let mut next = *first;
            while next != u32::MAX {
                ring.push(next);
                next = match left.get(&(i as u32, next)) {
                    Some(face) => third(faces[*face as usize], i as u32, next),
                    None => break,
                };
                if next == *first || ring.len() > 64 {
                    break;
                }
            }
            ring
        });
        let around = around.collect();
        Self {
            points,
            faces,
            around,
            left,
        }
    }

    /// The corner across from a directed edge, on its left.
    pub fn across(&self, a: u32, b: u32) -> u32 {
        third(self.faces[self.left[&(a, b)] as usize], a, b)
    }
}

fn third(face: [u32; 3], a: u32, b: u32) -> u32 {
    let other = face.into_iter().find(|c| *c != a && *c != b);
    other.expect("a face has three different corners")
}

/// Adds the one or two triangles where the surface passes through a tetrahedron.
fn cut_tetrahedron<C: Copy>(
    [a, b, c, d]: [usize; 4],
    value: &[f32; 8],
    cut: &impl Fn(usize, usize) -> C,
    found: &mut Vec<[C; 3]>,
) {
    let inside = [a, b, c, d].map(|i| value[i] < 0.0);
    let mut one = |tip: usize, [x, y, z]: [usize; 3], is_inside: bool| {
        let corners = [cut(tip, x), cut(tip, y), cut(tip, z)];
        found.push(if is_inside {
            [corners[0], corners[2], corners[1]]
        } else {
            corners
        });
    };
    // Seen from the tip, the other three go around counterclockwise.
    match inside {
        [i, j, k, l] if j == k && k == l && i != j => one(a, [b, d, c], i),
        [i, j, k, l] if i == k && k == l && j != i => one(b, [a, c, d], j),
        [i, j, k, l] if i == j && j == l && k != i => one(c, [a, d, b], k),
        [i, j, k, l] if i == j && j == k && l != i => one(d, [a, b, c], l),
        [i, j, k, l] if i == j && k == l && i != k => two([a, b], [c, d], i, cut, found),
        [i, j, k, l] if i == k && j == l && i != j => two([a, c], [d, b], i, cut, found),
        [i, j, k, l] if i == l && j == k && i != j => two([a, d], [b, c], i, cut, found),
        _ => {}
    }
}

fn two<C: Copy>(
    [a, b]: [usize; 2],
    [c, d]: [usize; 2],
    is_inside: bool,
    cut: &impl Fn(usize, usize) -> C,
    found: &mut Vec<[C; 3]>,
) {
    let mut square = [cut(a, c), cut(a, d), cut(b, d), cut(b, c)];
    if !is_inside {
        square.reverse();
    }
    found.push([square[0], square[1], square[2]]);
    found.push([square[0], square[2], square[3]]);
}

impl Dense {
    /// The separate pieces it is made of, largest first. Crumbs are left out.
    pub fn shells(self) -> Vec<Self> {
        let mut shell = vec![u32::MAX; self.points.len()];
        let mut count = 0;
        for start in 0..self.points.len() {
            if shell[start] != u32::MAX {
                continue;
            }
            let mut open = vec![start as u32];
            shell[start] = count;
            while let Some(i) = open.pop() {
                for n in &self.around[i as usize] {
                    if shell[*n as usize] == u32::MAX {
                        shell[*n as usize] = count;
                        open.push(*n);
                    }
                }
            }
            count += 1;
        }
        if count == 1 {
            return vec![self];
        }
        let mut shells: Vec<Self> = (0..count)
            .map(|which| {
                let mut index = vec![u32::MAX; self.points.len()];
                let mut points = Vec::new();
                for (i, p) in self.points.iter().enumerate() {
                    if shell[i] == which {
                        index[i] = points.len() as u32;
                        points.push(*p);
                    }
                }
                let faces = self
                    .faces
                    .iter()
                    .filter(|face| shell[face[0] as usize] == which);
                let faces = faces.map(|face| face.map(|i| index[i as usize])).collect();
                Self::from_faces(points, faces)
            })
            .filter(|shell| shell.points.len() > 60)
            .collect();
        shells.sort_by_key(|shell| std::cmp::Reverse(shell.points.len()));
        shells
    }

    /// The point closest to `p`, and how far it is.
    pub fn nearest(&self, p: Vec3) -> (u32, f32) {
        let away = |i: &usize| self.points[*i].distance_squared(p);
        let best = (0..self.points.len()).min_by(|a, b| away(a).total_cmp(&away(b)));
        let best = best.expect("a shell has points");
        (best as u32, away(&best).sqrt())
    }
}
