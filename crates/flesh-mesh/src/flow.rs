use std::collections::BinaryHeap;

use flesh_kernel::Vec3;
use rayon::prelude::*;

use crate::dense::Dense;

/// A height for every point of a surface that rises steadily from one tip of the
/// creature to all others. Its level lines are the loops around the limbs, and it has
/// saddles exactly where limbs part.
pub(crate) struct Flow<'a> {
    pub dense: &'a Dense,
    pub height: Vec<f64>,
}

/// An edge of the dense mesh from a point below some level to one above it.
pub(crate) type Crossing = (u32, u32);

/// One closed level line. All run the same way around: to the left of uphill, seen from
/// outside.
#[derive(Clone)]
pub(crate) struct Loop {
    pub level: f64,
    pub crossings: Vec<Crossing>,
    pub points: Vec<Vec3>,
    /// How far along each point is.
    along: Vec<f32>,
    pub length: f32,
}

impl Loop {
    pub fn new(level: f64, crossings: Vec<Crossing>, points: Vec<Vec3>) -> Self {
        let mut along = Vec::with_capacity(points.len());
        let mut length = 0.0;
        for (i, p) in points.iter().enumerate() {
            along.push(length);
            length += p.distance(points[(i + 1) % points.len()]);
        }
        Self {
            level,
            crossings,
            points,
            along,
            length,
        }
    }

    pub fn holds(&self, crossing: Crossing) -> bool {
        self.crossings.contains(&crossing)
    }

    /// The point this far along, going around as often as it takes.
    pub fn at(&self, along: f32) -> Vec3 {
        let along = along.rem_euclid(self.length.max(1e-12));
        let i = self.along.partition_point(|a| *a <= along).max(1) - 1;
        let next = self.points[(i + 1) % self.points.len()];
        let end = self.along.get(i + 1).copied().unwrap_or(self.length);
        let t = (along - self.along[i]) / (end - self.along[i]).max(1e-12);
        self.points[i].lerp(next, t.clamp(0.0, 1.0))
    }

    /// How far along the closest point to `p` is.
    pub fn nearest(&self, p: Vec3) -> f32 {
        let mut best = (f32::INFINITY, 0.0);
        for (i, a) in self.points.iter().enumerate() {
            let b = self.points[(i + 1) % self.points.len()];
            let side = b - *a;
            let t = ((p - *a).dot(side) / side.length_squared().max(1e-20)).clamp(0.0, 1.0);
            let away = p.distance_squared(a.lerp(b, t));
            if away < best.0 {
                best = (away, self.along[i] + t * side.length());
            }
        }
        best.1
    }

    pub fn middle(&self) -> Vec3 {
        (0..16)
            .map(|i| self.at(self.length * i as f32 / 16.0))
            .sum::<Vec3>()
            / 16.0
    }

    /// How far this loop is from another one next to it, on average.
    pub fn gap(&self, other: &Self) -> f32 {
        let samples = (0..16).map(|i| {
            let p = self.at(self.length * i as f32 / 16.0);
            p.distance(other.at(other.nearest(p)))
        });
        samples.sum::<f32>() / 16.0
    }
}

impl<'a> Flow<'a> {
    /// `tips` are points of the mesh, the first of which is where the flow starts.
    pub fn new(dense: &'a Dense, tips: &[u32]) -> Self {
        let far = distances(dense, tips[0]);
        let mut fixed = vec![false; dense.points.len()];
        let mut height = far;
        for tip in tips {
            fixed[*tip as usize] = true;
        }
        relax(dense, &fixed, &mut height);
        Self { dense, height }
    }

    /// The same flow the other way.
    pub fn reversed(&self) -> Self {
        Self {
            dense: self.dense,
            height: self.height.iter().map(|h| -h).collect(),
        }
    }

    /// Whether `a` is below `b`. No two points are level.
    pub fn below(&self, a: u32, b: u32) -> bool {
        let (ha, hb) = (self.height[a as usize], self.height[b as usize]);
        ha < hb || (ha == hb && a < b)
    }

    /// The neighbors above a point (or below it), one entry for each run of them, with
    /// the steepest neighbor of that run.
    pub fn sides(&self, i: u32, above: bool) -> Vec<u32> {
        let ring = &self.dense.around[i as usize];
        let fits = |n: u32| self.below(i, n) == above;
        let Some(start) = (0..ring.len())
            .find(|k| fits(ring[*k]) && !fits(ring[(k + ring.len() - 1) % ring.len()]))
        else {
            return if fits(ring[0]) {
                vec![self.steepest(ring.iter().copied(), above)]
            } else {
                vec![]
            };
        };
        let mut runs: Vec<Vec<u32>> = Vec::new();
        let mut inside = false;
        for k in 0..ring.len() {
            let n = ring[(start + k) % ring.len()];
            if !fits(n) {
                inside = false;
                continue;
            }
            if !inside {
                runs.push(Vec::new());
                inside = true;
            }
            runs.last_mut().expect("just added").push(n);
        }
        runs.into_iter()
            .map(|run| self.steepest(run.into_iter(), above))
            .collect()
    }

    fn steepest(&self, among: impl Iterator<Item = u32>, above: bool) -> u32 {
        let best = among.reduce(|a, b| if self.below(a, b) == above { b } else { a });
        best.expect("a run has at least one point")
    }

    /// The level line through an edge.
    pub fn trace(&self, level: f64, from: Crossing) -> Loop {
        let mut crossings = vec![from];
        let (mut low, mut high) = from;
        loop {
            let corner = self.dense.across(low, high);
            if self.height[corner as usize] > level {
                high = corner;
            } else {
                low = corner;
            }
            if (low, high) == from || crossings.len() > self.dense.points.len() {
                break;
            }
            crossings.push((low, high));
        }
        let points = crossings.iter().map(|c| self.point(level, *c)).collect();
        Loop::new(level, crossings, points)
    }

    fn point(&self, level: f64, (low, high): Crossing) -> Vec3 {
        let [a, b] = [low, high].map(|i| self.height[i as usize]);
        let t = ((level - a) / (b - a).max(1e-300)).clamp(0.0, 1.0);
        self.dense.points[low as usize].lerp(self.dense.points[high as usize], t as f32)
    }

    /// Goes uphill from an edge to a higher level. `None` if there is a peak before it.
    pub fn climb(&self, (low, high): Crossing, level: f64) -> Option<Crossing> {
        let (mut low, mut high) = (low, high);
        while self.height[high as usize] <= level {
            let ring = self.dense.around[high as usize].iter().copied();
            let next = self.steepest(ring, true);
            if !self.below(high, next) {
                return None;
            }
            (low, high) = (high, next);
        }
        Some((low, high))
    }

    /// The way down from a point, starting with a given neighbor, to a level.
    pub fn descend(&self, from: u32, first: u32, level: f64) -> Vec<Vec3> {
        let mut path = vec![self.dense.points[from as usize]];
        let (mut high, mut low) = (from, first);
        while self.height[low as usize] > level {
            path.push(self.dense.points[low as usize]);
            let ring = self.dense.around[low as usize].iter().copied();
            let next = self.steepest(ring, false);
            if !self.below(next, low) {
                return path;
            }
            (high, low) = (low, next);
        }
        path.push(self.point(level, (low, high)));
        path
    }
}

/// How far every point is from one of them, over the edges of the mesh.
pub(crate) fn distances(dense: &Dense, from: u32) -> Vec<f64> {
    let mut far = vec![f64::INFINITY; dense.points.len()];
    far[from as usize] = 0.0;
    // Ordered by a whole number of nanometers.
    let mut open = BinaryHeap::from([(std::cmp::Reverse(0u64), from)]);
    while let Some((std::cmp::Reverse(at), i)) = open.pop() {
        if at as f64 > far[i as usize] * 1e9 + 1.0 {
            continue;
        }
        for n in &dense.around[i as usize] {
            let step = dense.points[i as usize].distance(dense.points[*n as usize]);
            let to = far[i as usize] + f64::from(step);
            if to < far[*n as usize] {
                far[*n as usize] = to;
                open.push((std::cmp::Reverse((to * 1e9) as u64), *n));
            }
        }
    }
    far
}

/// Makes every point that is not `fixed` the weighted average of its neighbors, by
/// conjugate gradients. A height like that has no peaks or pits anywhere else.
fn relax(dense: &Dense, fixed: &[bool], height: &mut [f64]) {
    let n = height.len();
    let links: Vec<Vec<(u32, f64)>> = (0..n)
        .into_par_iter()
        .map(|i| {
            let ring = &dense.around[i];
            let at = |k: usize| dense.points[ring[k % ring.len()] as usize];
            let p = dense.points[i];
            let weight = |k: usize| {
                let q = at(k);
                let cotangent = |c: Vec3| {
                    let (u, v) = (p - c, q - c);
                    f64::from(u.dot(v)) / f64::from(u.cross(v).length()).max(1e-12)
                };
                // Kept above zero, or there could be peaks in odd places.
                (0.5 * (cotangent(at(k + ring.len() - 1)) + cotangent(at(k + 1)))).clamp(0.05, 20.0)
            };
            (0..ring.len()).map(|k| (ring[k], weight(k))).collect()
        })
        .collect();
    let total: Vec<f64> = links
        .iter()
        .map(|l| l.iter().map(|(_, w)| w).sum())
        .collect();
    let apply = |x: &[f64]| -> Vec<f64> {
        let row = |i: usize| {
            if fixed[i] {
                return 0.0;
            }
            let near: f64 = links[i].iter().map(|(j, w)| w * x[*j as usize]).sum();
            total[i] * x[i] - near
        };
        (0..n).into_par_iter().map(row).collect()
    };
    let dot = |a: &[f64], b: &[f64]| -> f64 { a.par_iter().zip(b).map(|(a, b)| a * b).sum() };
    let mut residual: Vec<f64> = apply(height).iter().map(|r| -r).collect();
    let smooth = |r: &[f64]| -> Vec<f64> { r.iter().zip(&total).map(|(r, t)| r / t).collect() };
    let mut z = smooth(&residual);
    let mut way = z.clone();
    let mut size = dot(&residual, &z);
    let goal = size * 1e-20;
    for _ in 0..6000 {
        if size <= goal || size < 1e-26 {
            break;
        }
        let pushed = apply(&way);
        let step = size / dot(&way, &pushed);
        height
            .par_iter_mut()
            .zip(&way)
            .for_each(|(h, w)| *h += step * w);
        residual
            .par_iter_mut()
            .zip(&pushed)
            .for_each(|(r, p)| *r -= step * p);
        z = smooth(&residual);
        let next = dot(&residual, &z);
        let keep = next / size;
        way.par_iter_mut()
            .zip(&z)
            .for_each(|(w, z)| *w = z + keep * *w);
        size = next;
    }
}
