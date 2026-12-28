use std::collections::BinaryHeap;

use flesh_kernel::Vec3;
use rayon::prelude::*;

use crate::dense::Dense;

/// A height for every point of a surface that rises steadily from one tip of the
/// creature to all others. Its level lines are the loops around the limbs, and it has
/// saddles exactly where limbs part.
///
/// Deep in a limb without a tip of its own, heights only differ in their last digits. So
/// what goes above what is told by each point's place in their order. A level is a place in
/// that order too, and a whole number is right at a point.
pub(crate) struct Flow<'a> {
    pub dense: &'a Dense,
    height: Vec<f64>,
    place: Vec<u32>,
    /// All points from the lowest to the highest.
    pub order: Vec<u32>,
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
        let height = pour(dense, tips);
        let twin = |i: usize| dense.twin.get(i).map_or(i, |twin| *twin as usize);
        let height: Vec<f64> = (0..height.len())
            .map(|i| 0.5 * (height[i] + height[twin(i)]))
            .collect();
        let mut order: Vec<u32> = (0..height.len() as u32).collect();
        order.par_sort_unstable_by(|a, b| {
            // Twins come right after each other.
            let pair = |i: u32| (i.min(twin(i as usize) as u32), i);
            let [ha, hb] = [a, b].map(|i| height[*i as usize]);
            ha.total_cmp(&hb).then(pair(*a).cmp(&pair(*b)))
        });
        Self::ordered(dense, height, order)
    }

    fn ordered(dense: &'a Dense, height: Vec<f64>, order: Vec<u32>) -> Self {
        let mut place = vec![0; order.len()];
        for (at, i) in order.iter().enumerate() {
            place[*i as usize] = at as u32;
        }
        Self {
            dense,
            height,
            place,
            order,
        }
    }

    /// The same flow the other way.
    pub fn reversed(&self) -> Self {
        Self::ordered(
            self.dense,
            self.height.iter().map(|h| -h).collect(),
            self.order.iter().rev().copied().collect(),
        )
    }

    /// A level of this flow in the [`reversed`](Self::reversed) one.
    pub fn flipped(&self, level: f64) -> f64 {
        (self.order.len() - 1) as f64 - level
    }

    /// The level that a point is on.
    pub fn level(&self, i: u32) -> f64 {
        f64::from(self.place[i as usize])
    }

    /// The level halfway up between two others.
    pub fn between(&self, a: f64, b: f64) -> f64 {
        let goal = 0.5 * (self.height_at(a) + self.height_at(b));
        let above = self
            .order
            .partition_point(|i| self.height[*i as usize] < goal);
        (above as f64 - 0.5).clamp(a.min(b), a.max(b))
    }

    fn height_at(&self, level: f64) -> f64 {
        let last = self.order.len() - 1;
        let below = (level.max(0.0) as usize).min(last);
        let [a, b] = [below, (below + 1).min(last)].map(|k| self.height[self.order[k] as usize]);
        a + (b - a) * (level - below as f64).clamp(0.0, 1.0)
    }

    /// Whether `a` is below `b`. No two points are level.
    pub fn below(&self, a: u32, b: u32) -> bool {
        self.place[a as usize] < self.place[b as usize]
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
            if self.level(corner) > level {
                high = corner;
            } else {
                low = corner;
            }
            if (low, high) == from || crossings.len() > self.dense.points.len() {
                break;
            }
            crossings.push((low, high));
        }
        let height = self.height_at(level);
        let points = crossings.iter().map(|c| self.point(height, *c)).collect();
        Loop::new(level, crossings, points)
    }

    fn point(&self, height: f64, (low, high): Crossing) -> Vec3 {
        let [a, b] = [low, high].map(|i| self.height[i as usize]);
        let t = ((height - a) / (b - a).max(1e-300)).clamp(0.0, 1.0);
        self.dense.points[low as usize].lerp(self.dense.points[high as usize], t as f32)
    }

    /// Goes uphill from an edge to a higher level. `None` if there is a peak before it.
    pub fn climb(&self, (low, high): Crossing, level: f64) -> Option<Crossing> {
        let (mut low, mut high) = (low, high);
        while self.level(high) <= level {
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
        while self.level(low) > level {
            path.push(self.dense.points[low as usize]);
            let ring = self.dense.around[low as usize].iter().copied();
            let next = self.steepest(ring, false);
            if !self.below(next, low) {
                return path;
            }
            (high, low) = (low, next);
        }
        path.push(self.point(self.height_at(level), (low, high)));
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

/// The heights that let the same amount run down from every tip to the first one, by
/// conjugate gradients. Every other point is the weighted average of its neighbors. So
/// there are no peaks or pits but the tips, and every limb rises toward its tip.
fn pour(dense: &Dense, tips: &[u32]) -> Vec<f64> {
    let mut fixed = vec![false; dense.points.len()];
    fixed[tips[0] as usize] = true;
    let mut height = vec![0.0; dense.points.len()];
    let mut residual = height.clone();
    for tip in &tips[1..] {
        residual[*tip as usize] = 1.0;
    }
    let weight = |i: usize, k: usize| {
        let ring = &dense.around[i];
        let at = |k: usize| dense.points[ring[k % ring.len()] as usize];
        let (p, q) = (dense.points[i], at(k));
        let cotangent = |c: Vec3| {
            let (u, v) = (p - c, q - c);
            f64::from(u.dot(v)) / f64::from(u.cross(v).length()).max(1e-12)
        };
        // Kept above zero, or there could be peaks in odd places.
        (0.5 * (cotangent(at(k + ring.len() - 1)) + cotangent(at(k + 1)))).clamp(0.05, 20.0)
    };
    let rows = (0..dense.points.len()).into_par_iter().map(|i| {
        let ring = dense.around[i].iter().enumerate();
        ring.map(|(k, n)| (*n, weight(i, k))).collect()
    });
    let mut levels = vec![Net::new(rows.collect(), fixed)];
    while let Some(coarser) = levels.last_mut().and_then(Net::gather) {
        levels.push(coarser);
    }
    let net = &levels[0];
    let mut z = smooth(&levels, &residual);
    let mut way = z.clone();
    let mut size = dot(&residual, &z);
    let goal = size * 1e-22;
    for _ in 0..2000 {
        if size <= goal || size < 1e-28 {
            break;
        }
        let pushed = net.apply(&way);
        let step = size / dot(&way, &pushed);
        add(&mut height, step, &way);
        add(&mut residual, -step, &pushed);
        z = smooth(&levels, &residual);
        let next = dot(&residual, &z);
        let keep = next / size;
        way.par_iter_mut()
            .with_min_len(GRAIN)
            .zip(&z)
            .for_each(|(w, z)| *w = z + keep * *w);
        size = next;
    }
    height
}

/// How many numbers are worth handing to another thread.
const GRAIN: usize = 8192;

fn dot(a: &[f64], b: &[f64]) -> f64 {
    // Always the same parts, however many threads there are. Otherwise it would round
    // differently every time, and give another mesh.
    let parts = a.par_chunks(GRAIN).zip(b.par_chunks(GRAIN));
    let sums = parts.map(|(a, b)| a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>());
    sums.collect::<Vec<_>>().iter().sum()
}

fn add(to: &mut [f64], times: f64, what: &[f64]) {
    let pairs = to.par_iter_mut().with_min_len(GRAIN).zip(what);
    pairs.for_each(|(to, what)| *to += times * what);
}

/// Points with weighted links between them.
struct Net {
    /// All links in one row, and where those of each point start.
    links: Vec<(u32, f64)>,
    starts: Vec<usize>,
    total: Vec<f64>,
    fixed: Vec<bool>,
    /// The point of the next coarser net that each one is a part of.
    group: Vec<u32>,
}

impl Net {
    fn new(rows: Vec<Vec<(u32, f64)>>, fixed: Vec<bool>) -> Self {
        let mut starts = Vec::with_capacity(rows.len() + 1);
        starts.push(0);
        for row in &rows {
            starts.push(starts[starts.len() - 1] + row.len());
        }
        let total = rows.iter().map(|row| row.iter().map(|(_, w)| w).sum());
        Self {
            total: total.collect(),
            links: rows.into_iter().flatten().collect(),
            starts,
            fixed,
            group: Vec::new(),
        }
    }

    fn links(&self, i: usize) -> &[(u32, f64)] {
        &self.links[self.starts[i]..self.starts[i + 1]]
    }

    fn apply(&self, x: &[f64]) -> Vec<f64> {
        let row = |i: usize| {
            if self.fixed[i] {
                return 0.0;
            }
            let near: f64 = self.links(i).iter().map(|(j, w)| w * x[*j as usize]).sum();
            self.total[i] * x[i] - near
        };
        let all = (0..x.len()).into_par_iter().with_min_len(GRAIN / 4);
        all.map(row).collect()
    }

    /// A net of groups of neighbors. What is fixed is in none, but still holds the groups
    /// next to it.
    fn gather(&mut self) -> Option<Self> {
        const NONE: u32 = u32::MAX;
        let n = self.total.len();
        if n < 200 {
            return None;
        }
        let mut group = vec![NONE; n];
        let mut count = 0;
        // First whole neighborhoods, then what is left joins the one it is tied to most.
        for i in 0..n {
            let is_free = |j: usize| group[j] == NONE && !self.fixed[j];
            if is_free(i) && self.links(i).iter().all(|(j, _)| is_free(*j as usize)) {
                group[i] = count;
                for (j, _) in self.links(i) {
                    group[*j as usize] = count;
                }
                count += 1;
            }
        }
        for i in 0..n {
            if group[i] != NONE || self.fixed[i] {
                continue;
            }
            let near = self.links(i).iter().filter(|l| group[l.0 as usize] != NONE);
            group[i] = match near.max_by(|a, b| a.1.total_cmp(&b.1)) {
                Some((j, _)) => group[*j as usize],
                None => {
                    count += 1;
                    count - 1
                }
            };
        }
        let mut rows = vec![Vec::new(); count as usize];
        let mut held = vec![0.0; count as usize];
        for i in (0..n).filter(|i| group[*i] != NONE) {
            let own = group[i];
            for (j, w) in self.links(i) {
                match group[*j as usize] {
                    NONE => held[own as usize] += w,
                    other if other != own => rows[own as usize].push((other, *w)),
                    _ => {}
                }
            }
            // On coarser nets, a group can also be held from before.
            let before: f64 = self.links(i).iter().map(|(_, w)| w).sum();
            held[own as usize] += self.total[i] - before;
        }
        for row in &mut rows {
            row.sort_unstable_by_key(|(j, _)| *j);
            row.dedup_by(|b, a| {
                let is_same = a.0 == b.0;
                if is_same {
                    a.1 += b.1;
                }
                is_same
            });
        }
        self.group = group;
        let mut coarser = Self::new(rows, vec![false; count as usize]);
        for (total, held) in coarser.total.iter_mut().zip(held) {
            *total += held;
        }
        Some(coarser)
    }
}

/// Roughly undoes [`Net::apply`], by evening out on ever coarser nets. That is what gets
/// news from one end of the creature to the other in few steps.
fn smooth(levels: &[Net], residual: &[f64]) -> Vec<f64> {
    const PART: f64 = 0.7;
    let net = &levels[0];
    let settle = |x: &mut [f64], rest: &[f64]| {
        let all = x.par_iter_mut().with_min_len(GRAIN).enumerate();
        all.for_each(|(i, x)| {
            if !net.fixed[i] {
                *x += PART * rest[i] / net.total[i].max(1e-30);
            }
        });
    };
    let left = |x: &[f64]| -> Vec<f64> {
        let mut rest = net.apply(x);
        let all = rest.par_iter_mut().with_min_len(GRAIN).zip(residual);
        all.for_each(|(a, r)| *a = r - *a);
        rest
    };
    let mut x = vec![0.0; residual.len()];
    settle(&mut x, residual);
    if levels.len() == 1 {
        for _ in 0..40 {
            let rest = left(&x);
            settle(&mut x, &rest);
        }
        return x;
    }
    let rest = left(&x);
    let mut whole = vec![0.0; levels[1].total.len()];
    for (i, group) in net.group.iter().enumerate() {
        if *group != u32::MAX {
            whole[*group as usize] += rest[i];
        }
    }
    let mut lift = smooth(&levels[1..], &whole);
    // Twice, because it is cheap there and saves many rounds.
    let mut rest = levels[1].apply(&lift);
    rest.iter_mut().zip(&whole).for_each(|(a, r)| *a = r - *a);
    add(&mut lift, 1.0, &smooth(&levels[1..], &rest));
    // Groups move as one, which is too stiff, so they go a bit further.
    for (x, group) in x.iter_mut().zip(&net.group) {
        if *group != u32::MAX {
            *x += 1.6 * lift[*group as usize];
        }
    }
    let rest = left(&x);
    settle(&mut x, &rest);
    x
}
