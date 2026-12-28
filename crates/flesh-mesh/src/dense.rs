use crate::maps::{HashMap, HashSet};
use flesh_kernel::Vec3;
use rayon::prelude::*;

use crate::Surface;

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
    /// The same point on the other side of the creature, and itself for those in the middle.
    /// Empty if there is no other side.
    pub twin: Vec<u32>,
    /// Whether there is a second one like this across the middle, which was left out.
    pub is_one_of_two: bool,
    /// The face to the left of each directed edge.
    left: HashMap<(u32, u32), u32>,
}

impl Dense {
    /// Triangles about `cell` across. If the surface has two sides, so does this, point by
    /// point.
    pub fn new(surface: Surface, cell: f32) -> Self {
        let (center, radius) = surface.bounds();
        let low = center - Vec3::splat(radius + 2.0 * cell);
        let low = Vec3::new(surface.middle().unwrap_or(low.x), low.y, low.z);
        let has_sides = surface.middle().is_some();
        let grid = Grid::new(surface, low, cell, has_sides);

        type Corner = ((i64, i64), Vec3);
        let mut found: Vec<[Corner; 3]> = Vec::new();
        for base in &grid.cells {
            let corners = corners(*base);
            let value = corners.map(|c| grid.values[&c]);
            let cut = |a: usize, b: usize| -> Corner {
                let (na, nb) = (number(corners[a]), number(corners[b]));
                // The same way around from every cube, so that all agree exactly.
                let (a, b, na, nb) = if na < nb {
                    (a, b, na, nb)
                } else {
                    (b, a, nb, na)
                };
                let t = (value[a] / (value[a] - value[b])).clamp(0.02, 0.98);
                let p = grid.at(corners[a]).lerp(grid.at(corners[b]), t);
                ((na, nb), p)
            };
            for tetrahedron in TETRAHEDRA {
                cut_tetrahedron(tetrahedron, &value, &cut, &mut found);
            }
        }

        let mut ids = HashMap::default();
        let mut points = Vec::new();
        let faces = found.iter().map(|corners| {
            corners.map(|(edge, p)| {
                *ids.entry(edge).or_insert_with(|| {
                    points.push(p);
                    points.len() as u32 - 1
                })
            })
        });
        let mut faces: Vec<[u32; 3]> = faces.collect();
        let mut twin = Vec::new();
        if has_sides {
            let count = points.len() as u32;
            twin = (0..count).collect();
            for i in 0..count {
                let p = points[i as usize];
                if p.x > low.x {
                    twin[i as usize] = points.len() as u32;
                    twin.push(i);
                    points.push(Vec3::new(2.0 * low.x - p.x, p.y, p.z));
                }
            }
            let mirrored = faces
                .iter()
                .map(|[a, b, c]| [*a, *c, *b].map(|i| twin[i as usize]));
            faces = faces.iter().copied().chain(mirrored).collect();
        }
        Self::from_faces(points, faces, twin)
    }

    fn from_faces(points: Vec<Vec3>, faces: Vec<[u32; 3]>, twin: Vec<u32>) -> Self {
        let mut left = HashMap::with_capacity_and_hasher(faces.len() * 3, Default::default());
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
            twin,
            is_one_of_two: false,
            left,
        }
    }

    /// The same point on the other side. Without one, it is its own twin.
    pub fn twin(&self, i: u32) -> u32 {
        self.twin.get(i as usize).copied().unwrap_or(i)
    }

    /// The corner across from a directed edge, on its left.
    pub fn across(&self, a: u32, b: u32) -> u32 {
        third(self.faces[self.left[&(a, b)] as usize], a, b)
    }
}

/// The cubes of a lattice that a surface runs through.
struct Grid {
    low: Vec3,
    cell: f32,
    cells: Vec<[i32; 3]>,
    /// How far the corners of those cubes are from the surface.
    values: HashMap<[i32; 3], f32>,
}

impl Grid {
    /// Follows the surface from cube to cube, starting around each of its
    /// [`places`](Surface::places). If it `is_half`, it stops at `low` along x.
    fn new(surface: Surface, low: Vec3, cell: f32, is_half: bool) -> Self {
        let mut grid = Self {
            low,
            cell,
            cells: Vec::new(),
            values: HashMap::default(),
        };
        let mut open: Vec<[i32; 3]> = Vec::new();
        let far = (2.0 * surface.bounds().1 / cell) as i32 + 4;
        for (p, _) in surface.places() {
            let first = ((p - low) / cell).floor().as_ivec3().to_array();
            for corner in corners(first) {
                if is_half && corner[0] < 0 {
                    continue;
                }
                let is_inside = |i: &i32| {
                    let at = [corner[0] + i, corner[1], corner[2]];
                    surface.distance(grid.at(at)) < 0.0
                };
                if !is_inside(&0) {
                    continue;
                }
                let out = (1..far).find(|i| !is_inside(i));
                open.extend(out.map(|i| [corner[0] + i - 1, corner[1], corner[2]]));
                break;
            }
        }
        let mut seen: HashSet<[i32; 3]> = HashSet::default();
        open.retain(|cube| seen.insert(*cube));
        while !open.is_empty() {
            let mut new: Vec<[i32; 3]> = open.iter().flat_map(|cube| corners(*cube)).collect();
            new.retain(|corner| !grid.values.contains_key(corner));
            new.sort_unstable();
            new.dedup();
            let values = new.par_iter().map(|c| surface.distance(grid.at(*c)));
            let values: Vec<f32> = values.collect();
            grid.values.extend(new.into_iter().zip(values));
            let mut next = Vec::new();
            for cube in open {
                let inside = corners(cube).map(|c| grid.values[&c] < 0.0);
                if inside.iter().all(|is| *is == inside[0]) {
                    continue;
                }
                grid.cells.push(cube);
                for axis in 0..3 {
                    for side in 0..2 {
                        let mut on_side = (0..8).filter(|i| i >> axis & 1 == side);
                        let first = inside[on_side.next().expect("four corners")];
                        if on_side.all(|i| inside[i] == first) {
                            continue;
                        }
                        let mut beside = cube;
                        beside[axis] += 2 * side as i32 - 1;
                        if !(is_half && beside[0] < 0) && seen.insert(beside) {
                            next.push(beside);
                        }
                    }
                }
            }
            open = next;
        }
        grid
    }

    fn at(&self, corner: [i32; 3]) -> Vec3 {
        self.low + glam::IVec3::from_array(corner).as_vec3() * self.cell
    }
}

fn corners(cube: [i32; 3]) -> [[i32; 3]; 8] {
    std::array::from_fn(|i| std::array::from_fn(|axis| cube[axis] + (i >> axis & 1) as i32))
}

/// A lattice point as one number, so that an edge between two is a pair of them.
fn number(corner: [i32; 3]) -> i64 {
    let [x, y, z] = corner.map(|c| i64::from(c) + (1 << 19));
    ((z << 20 | y) << 20) | x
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
    /// The separate pieces it is made of, largest first. Crumbs are left out, and so is
    /// each piece that is the same as another one on the other side.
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
        let mut shells: Vec<Self> = Vec::new();
        for which in 0..count {
            let own: Vec<usize> = (0..shell.len()).filter(|i| shell[*i] == which).collect();
            let twin = |i: usize| self.twin.get(i).map(|twin| *twin as usize);
            let across = twin(own[0]).map_or(which, |twin| shell[twin]);
            if own.len() <= 300 || across < which {
                continue;
            }
            let mut index = vec![u32::MAX; self.points.len()];
            for (new, old) in own.iter().enumerate() {
                index[*old] = new as u32;
            }
            let points = own.iter().map(|i| self.points[*i]).collect();
            let faces = self.faces.iter();
            let faces = faces.filter(|face| shell[face[0] as usize] == which);
            let faces = faces.map(|face| face.map(|i| index[i as usize])).collect();
            let twins = if across == which {
                own.iter()
                    .filter_map(|i| twin(*i))
                    .map(|twin| index[twin])
                    .collect()
            } else {
                Vec::new()
            };
            shells.push(Self {
                is_one_of_two: across != which,
                ..Self::from_faces(points, faces, twins)
            });
        }
        shells.sort_by_key(|shell| std::cmp::Reverse(shell.points.len()));
        shells
    }

    /// How many handles it has, like that of a cup.
    pub fn handles(&self) -> i64 {
        1 - (self.points.len() as i64 - self.faces.len() as i64 / 2) / 2
    }

    /// The point closest to `p`, and how far it is.
    pub fn nearest(&self, p: Vec3) -> (u32, f32) {
        self.nearest_of(p, |_| true)
    }

    /// The same among some of them.
    pub fn nearest_of(&self, p: Vec3, fits: impl Fn(u32) -> bool) -> (u32, f32) {
        let away = |i: &u32| self.points[*i as usize].distance_squared(p);
        let points = (0..self.points.len() as u32).filter(|i| fits(*i));
        let best = points.min_by(|a, b| away(a).total_cmp(&away(b)));
        best.map_or((0, f32::INFINITY), |best| (best, away(&best).sqrt()))
    }
}
