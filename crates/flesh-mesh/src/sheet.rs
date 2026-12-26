use std::collections::HashMap;

use flesh_kernel::{PosedPlate, Vec3};
use glam::Vec2;

use crate::{Density, Mesh, unwrap::Flat};

/// The fewest and the most quads across a plate in the coarsest mesh.
const ACROSS: [usize; 2] = [2, 12];
/// Rounds of evening out the lines of a sheet.
const ROUNDS: usize = 300;
/// How far a line moves each round of the way to where it should be.
const EASE: f32 = 0.8;

/// Meshes of a plate, from the coarsest to the finest. Its shape is known exactly, so its
/// quads are laid like tiles, with rows along its edges. `None` if it has too many holes
/// for that, or is a rod.
pub(crate) fn sheet(plate: &PosedPlate, density: Density) -> Option<Vec<Mesh>> {
    if plate.is_rod || plate.holes.len() > 1 {
        return None;
    }
    let ends = [
        plate.holes.first().copied().unwrap_or(plate.path.len()),
        plate.path.len(),
    ];
    let rim = Rim::new(&plate.path[..ends[0]])?;
    let finest = 1 << density.cuts;
    let count = |long: f32| {
        let [fewest, most] = ACROSS;
        finest * ((long / density.edge).round() as usize).clamp(fewest, most)
    };
    let mut grid = if ends[0] < ends[1] {
        Grid::around(&rim, &Rim::new(&plate.path[ends[0]..])?, count)
    } else {
        Grid::within(&rim, count)
    };
    for _ in 0..ROUNDS {
        grid.ease();
    }
    let steps = (0..=density.cuts).rev().map(|cut| 1 << cut);
    Some(
        steps
            .map(|step| grid.thickened(plate, step, finest / step))
            .collect(),
    )
}

/// A closed line in the plane of a plate, counterclockwise.
struct Rim {
    points: Vec<Vec3>,
    /// How far along the line each point is, and the start again.
    along: Vec<f32>,
}

impl Rim {
    fn new(path: &[Vec3]) -> Option<Self> {
        let mut points: Vec<Vec3> = path.iter().map(|p| p.with_z(0.0)).collect();
        points.dedup_by(|a, b| a.distance(*b) < 1e-7);
        let next = points.iter().cycle().skip(1);
        let area: f32 = points.iter().zip(next).map(|(a, b)| a.cross(*b).z).sum();
        if points.len() < 3 || area.abs() < 1e-10 {
            return None;
        }
        if area < 0.0 {
            points.reverse();
        }
        let mut along = vec![0.0];
        for i in 0..points.len() {
            along.push(along[i] + points[i].distance(points[(i + 1) % points.len()]));
        }
        Some(Self { points, along })
    }

    fn length(&self) -> f32 {
        self.along[self.points.len()]
    }

    /// The point at a part of the way around.
    fn at(&self, part: f32) -> Vec3 {
        let at = part.rem_euclid(1.0) * self.length();
        let i = self.along.partition_point(|to| *to <= at);
        let i = i.clamp(1, self.points.len()) - 1;
        let long = (self.along[i + 1] - self.along[i]).max(1e-12);
        let next = self.points[(i + 1) % self.points.len()];
        self.points[i].lerp(next, (at - self.along[i]) / long)
    }

    /// The middle, and the way it is longest.
    fn axis(&self) -> (Vec3, Vec3) {
        const COUNT: usize = 128;
        let points: Vec<Vec3> = (0..COUNT)
            .map(|i| self.at(i as f32 / COUNT as f32))
            .collect();
        let middle = points.iter().sum::<Vec3>() / COUNT as f32;
        let (mut x, mut y) = (0.0, 0.0);
        for p in points {
            let p = p - middle;
            x += p.x * p.x - p.y * p.y;
            y += 2.0 * p.x * p.y;
        }
        let angle = 0.5 * f32::atan2(y, x);
        (middle, Vec3::new(angle.cos(), angle.sin(), 0.0))
    }
}

/// Rows and columns of points in the plane of a plate.
struct Grid {
    points: Vec<Vec3>,
    wide: usize,
    high: usize,
    /// Whether the last column meets the first, as around a hole.
    is_ring: bool,
}

impl Grid {
    /// Four sides laid along the rim, where they come closest to a rectangle.
    fn within(rim: &Rim, count: impl Fn(f32) -> usize) -> Self {
        const TRIES: usize = 128;
        let (middle, long) = rim.axis();
        let short = Vec3::Z.cross(long);
        let extent = |way: Vec3| {
            let far = rim.points.iter().map(|p| (*p - middle).dot(way).abs());
            far.fold(0.0, f32::max)
        };
        let half = [extent(long), extent(short)];
        let [wide, high] = half.map(|half| count(2.0 * half));
        let around = 2 * (wide + high);
        // Where the points around the rectangle are, from its lowest corner.
        let spot = |i: usize| -> (usize, usize) {
            match i {
                i if i < wide => (i, 0),
                i if i < wide + high => (wide, i - wide),
                i if i < 2 * wide + high => (2 * wide + high - i, high),
                i => (0, around - i),
            }
        };
        let corners = |i: usize| {
            let (x, y) = spot(i);
            let [x, y] = [x as f32 / wide as f32, y as f32 / high as f32].map(|v| 2.0 * v - 1.0);
            middle + long * (x * half[0]) + short * (y * half[1])
        };
        let misfit = |start: f32| -> f32 {
            let points = (0..around).map(|i| {
                let on = rim.at(start + i as f32 / around as f32);
                on.distance_squared(corners(i))
            });
            points.sum()
        };
        let starts = (0..TRIES).map(|i| i as f32 / TRIES as f32);
        let start = starts.min_by(|a, b| misfit(*a).total_cmp(&misfit(*b)));
        let start = start.unwrap_or(0.0);

        let mut grid = Self {
            points: vec![Vec3::ZERO; (wide + 1) * (high + 1)],
            wide,
            high,
            is_ring: false,
        };
        for i in 0..around {
            let (x, y) = spot(i);
            let at = grid.index(x, y);
            grid.points[at] = rim.at(start + i as f32 / around as f32);
        }
        // Every point starts where the lines between opposite sides suggest.
        for y in 1..high {
            for x in 1..wide {
                let (u, v) = (x as f32 / wide as f32, y as f32 / high as f32);
                let on = |x, y| grid.points[grid.index(x, y)];
                let across = on(0, y).lerp(on(wide, y), u) + on(x, 0).lerp(on(x, high), v);
                let twice = on(0, 0)
                    .lerp(on(wide, 0), u)
                    .lerp(on(0, high).lerp(on(wide, high), u), v);
                let at = grid.index(x, y);
                grid.points[at] = across - twice;
            }
        }
        grid
    }

    /// Columns from the edge of a hole to the rim.
    fn around(rim: &Rim, hole: &Rim, count: impl Fn(f32) -> usize) -> Self {
        const TRIES: usize = 128;
        let wide = count(0.5 * (rim.length() + hole.length())).max(count(0.0) * 3);
        let part = |i: usize| i as f32 / wide as f32;
        let gap = |shift: f32| -> f32 {
            let gaps =
                (0..wide).map(|i| rim.at(part(i)).distance_squared(hole.at(part(i) + shift)));
            gaps.sum()
        };
        let shifts = (0..TRIES).map(|i| i as f32 / TRIES as f32);
        let shift = shifts.min_by(|a, b| gap(*a).total_cmp(&gap(*b)));
        let shift = shift.unwrap_or(0.0);
        let high = count((gap(shift) / wide as f32).sqrt());
        let rows = (0..=high).flat_map(|y| {
            let out = 1.0 - y as f32 / high as f32;
            (0..wide).map(move |x| hole.at(part(x) + shift).lerp(rim.at(part(x)), out))
        });
        Self {
            points: rows.collect(),
            wide,
            high,
            is_ring: true,
        }
    }

    fn columns(&self) -> usize {
        self.wide + usize::from(!self.is_ring)
    }

    fn index(&self, x: usize, y: usize) -> usize {
        y * self.columns() + if self.is_ring { x % self.wide } else { x }
    }

    /// Evens out the lines without letting them cross, not even around an inward bend
    /// (Winslow's method).
    fn ease(&mut self) {
        let columns = if self.is_ring {
            0..self.wide
        } else {
            1..self.wide
        };
        for y in 1..self.high {
            for x in columns.clone() {
                let on = |dx: usize, dy: usize| {
                    let x = if self.is_ring {
                        x + self.wide + dx - 1
                    } else {
                        x + dx - 1
                    };
                    self.points[self.index(x, y + dy - 1)]
                };
                let across = (on(2, 1) - on(0, 1)) * 0.5;
                let up = (on(1, 2) - on(1, 0)) * 0.5;
                let (a, b, c) = (up.length_squared(), across.dot(up), across.length_squared());
                let turn = (on(2, 2) - on(0, 2) - on(2, 0) + on(0, 0)) * 0.25;
                let sum = (on(2, 1) + on(0, 1)) * a + (on(1, 2) + on(1, 0)) * c - turn * (2.0 * b);
                let at = self.index(x, y);
                let better = sum / (2.0 * (a + c)).max(1e-20);
                self.points[at] = self.points[at].lerp(better, EASE);
            }
        }
    }

    /// The points along the edges, by index, with the sheet on the left.
    fn edges(&self) -> Vec<Vec<usize>> {
        let row = |y: usize| (0..self.wide).map(move |x| self.index(x, y));
        if self.is_ring {
            return vec![row(0).collect(), row(self.high).rev().collect()];
        }
        let (wide, high) = (self.wide, self.high);
        let right = (0..high).map(|y| self.index(wide, y));
        let top = (1..=wide).rev().map(|x| self.index(x, high));
        let left = (1..=high).rev().map(|y| self.index(0, y));
        vec![row(0).chain(right).chain(top).chain(left).collect()]
    }

    /// Both faces of the plate and the round edge between them, which has `bend` quads
    /// from one to the other. Uses every `step`th line.
    fn thickened(&self, plate: &PosedPlate, step: usize, bend: usize) -> Mesh {
        let coarse = Self {
            points: (0..=self.high / step)
                .flat_map(|y| {
                    let count = self.wide / step + usize::from(!self.is_ring);
                    (0..count).map(move |x| self.points[self.index(x * step, y * step)])
                })
                .collect(),
            wide: self.wide / step,
            high: self.high / step,
            is_ring: self.is_ring,
        };
        let r = plate.thickness;
        let put = |p: Vec3, off: Vec3| plate.outside(plate.on_sheet(p) + off * r);
        let mut mesh = Mesh::default();
        // The front and the edge lie flat as one island, and the back as another.
        let flat = |island: u32, corners: [Vec3; 4]| Flat {
            island,
            corners: corners.map(|p| Vec2::new(if island == 0 { p.x } else { -p.x }, p.y)),
        };
        for side in [Vec3::Z, -Vec3::Z] {
            mesh.points
                .extend(coarse.points.iter().map(|p| put(*p, side)));
        }
        let back = coarse.points.len() as u32;
        for y in 0..coarse.high {
            for x in 0..coarse.wide {
                let corners = [(x, y), (x + 1, y), (x + 1, y + 1), (x, y + 1)];
                let [a, b, c, d] = corners.map(|(x, y)| coarse.index(x, y) as u32);
                let [p, q, s, t] = [a, b, c, d].map(|i| coarse.points[i as usize]);
                mesh.flats.push(flat(0, [p, q, s, t]));
                mesh.flats.push(flat(1, [t, s, q, p]));
                mesh.quads.push([a, b, c, d]);
                mesh.quads.push([d, c, b, a].map(|i| i + back));
            }
        }
        // The way out is that of the finest lines, so that all versions lie flat alike.
        let mut outs = HashMap::new();
        for edge in self.edges() {
            for (i, spot) in edge.iter().enumerate() {
                let at = |i: usize| self.points[edge[i % edge.len()]];
                let ways = [at(i) - at(i + edge.len() - 1), at(i + 1) - at(i)];
                let along: Vec3 = ways.map(Vec3::normalize_or_zero).iter().sum();
                outs.insert(*spot, along.cross(Vec3::Z).normalize_or_zero());
            }
        }
        let place = |i: usize| {
            let columns = coarse.columns();
            self.index(i % columns * step, i / columns * step)
        };
        for edge in coarse.edges() {
            let count = edge.len();
            // From the front to the back, round the outside.
            let at = |i: usize| coarse.points[edge[i % count]];
            let out = |i: usize| outs[&place(edge[i % count])];
            let angle = |k: usize| std::f32::consts::PI * k as f32 / bend as f32;
            let lines: Vec<Vec<u32>> = (0..=bend)
                .map(|k| match k {
                    0 => edge.iter().map(|i| *i as u32).collect(),
                    k if k == bend => edge.iter().map(|i| *i as u32 + back).collect(),
                    k => {
                        let (sin, cos) = angle(k).sin_cos();
                        let first = mesh.points.len() as u32;
                        let line = (0..count).map(|i| put(at(i), out(i) * sin + Vec3::Z * cos));
                        mesh.points.extend(line);
                        (first..first + count as u32).collect()
                    }
                })
                .collect();
            for (k, pair) in lines.windows(2).enumerate() {
                for i in 0..count {
                    let next = (i + 1) % count;
                    mesh.quads
                        .push([pair[0][next], pair[0][i], pair[1][i], pair[1][next]]);
                    let corners = [(next, k), (i, k), (i, k + 1), (next, k + 1)];
                    let rolled = corners.map(|(i, k)| at(i) + out(i) * (r * angle(k)));
                    mesh.flats.push(flat(0, rolled));
                }
            }
        }
        mesh
    }
}
