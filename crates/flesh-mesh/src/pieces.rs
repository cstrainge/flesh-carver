//! Cuts a print that is larger than the printer into pieces that peg together.
//!
//! Everything is cut by flat planes, where the creature is thin if there is a choice. Each
//! face of a cut gets a peg on one side and a hole for it on the other.

use flesh_kernel::Vec3;
use rayon::prelude::*;

/// Pegs are at most this long, in millimeters, and this part of the longest piece.
const LONG: [f32; 2] = [8.0, 0.08];
/// Pegs thinner than this would snap off, in millimeters across.
const THIN: f32 = 2.0;
/// How much flesh there has to be around a hole, in millimeters.
const RIM: f32 = 0.8;
/// How much narrower a peg is at its end.
const TAPER: f32 = 0.15;
/// Where to cut is chosen among this many places for each piece.
const CHOICES: usize = 24;
/// A section is looked at in this many steps along each side.
const STEPS: usize = 128;

/// Which piece something is in, counted along each axis.
pub(crate) type Cell = [usize; 3];

/// Where a print is cut, and what holds it together. All lengths are those of the creature.
#[derive(Clone, Debug, Default)]
pub(crate) struct Cuts {
    /// Where the planes across each axis are.
    planes: [Vec<f32>; 3],
    pub pegs: Vec<Peg>,
    /// How much room there is around a peg in its hole.
    gap: f32,
    /// Faces that are too thin for a peg.
    pub bare: usize,
}

/// It stands on a cut, and goes up into the next piece along the axis.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Peg {
    axis: usize,
    at: Vec3,
    half: [f32; 2],
    long: f32,
    /// The piece that it is a part of.
    cell: Cell,
}

/// A part of a section that hangs together.
struct Region {
    /// In steps, squared.
    area: f32,
    /// Where it is thickest, and how thick.
    at: Vec3,
    deep: f32,
}

/// How far something is inside of the creature.
type Deep<'a> = &'a (dyn Fn(Vec3) -> f32 + Sync);

impl Peg {
    /// Negative inside. It has flat sides, so this also is as far from each of them.
    fn distance(&self, p: Vec3) -> f32 {
        let q = p - self.at;
        let up = q[self.axis];
        let narrow = 1.0 - TAPER * (up / self.long).clamp(0.0, 1.0);
        let [u, v] = beside(self.axis);
        // It has a root in its own piece.
        (q[u].abs() - narrow * self.half[0])
            .max(q[v].abs() - narrow * self.half[1])
            .max(-up - 0.5 * self.long)
            .max(up - self.long)
    }
}

/// The two other axes.
fn beside(axis: usize) -> [usize; 2] {
    [(axis + 1) % 3, (axis + 2) % 3]
}

impl Cuts {
    /// `deep` says how far a point is inside. `scale` is how many millimeters one unit gets,
    /// and no piece may be longer than `most` millimeters.
    pub fn new(deep: Deep, bounds: [Vec3; 2], scale: f32, most: f32, gap: f32) -> Self {
        let long = LONG[0].min(LONG[1] * most) / scale;
        let mut cuts = Self {
            gap: gap / scale,
            ..Self::default()
        };
        for axis in 0..3 {
            // Flakes between two cuts that cross count against a place.
            let inside = |p: Vec3| cuts.uncut(deep, axis, p);
            let found = planes(&inside, bounds, axis, most / scale - long, scale);
            cuts.planes[axis] = found;
        }
        let mut pegs = Vec::new();
        let mut bare = 0;
        for axis in 0..3 {
            let inside = |p: Vec3| cuts.uncut(deep, axis, p);
            for (which, plane) in cuts.planes[axis].iter().enumerate() {
                for region in regions(&inside, bounds, axis, *plane) {
                    let mut cell = cuts.cell(region.at);
                    cell[axis] = which;
                    match peg(&inside, &region, axis, long, [cuts.gap, scale]) {
                        Some(peg) => pegs.push(Peg { cell, ..peg }),
                        None => bare += 1,
                    }
                }
            }
        }
        (cuts.pegs, cuts.bare) = (pegs, bare);
        cuts
    }

    /// How far a point across an axis is inside, and from the planes that cross there.
    fn uncut(&self, deep: Deep, axis: usize, p: Vec3) -> f32 {
        let others = beside(axis).into_iter();
        let others = others.flat_map(|k| self.planes[k].iter().map(move |at| (k, at)));
        let away = others.map(|(k, at)| (p[k] - at).abs());
        away.fold(deep(p), f32::min)
    }

    pub fn cell(&self, p: Vec3) -> Cell {
        std::array::from_fn(|k| self.planes[k].partition_point(|at| *at <= p[k]))
    }

    /// The pieces that something may be in, from the ground up.
    pub fn cells(&self) -> Vec<Cell> {
        let count = [0, 1, 2].map(|k| self.planes[k].len() + 1);
        let all = (0..count.iter().product::<usize>()).map(|i| {
            let [x, y, z] = [
                i % count[0],
                i / count[0] / count[2],
                i / count[0] % count[2],
            ];
            [x, y, z]
        });
        all.collect()
    }

    /// The corners of the box that a piece is cut out of.
    pub fn room(&self, cell: Cell) -> [Vec3; 2] {
        let plane = |k: usize, i: Option<usize>| i.and_then(|i| self.planes[k].get(i)).copied();
        let low = [0, 1, 2].map(|k| plane(k, cell[k].checked_sub(1)).unwrap_or(f32::NEG_INFINITY));
        let high = [0, 1, 2].map(|k| plane(k, Some(cell[k])).unwrap_or(f32::INFINITY));
        [low.into(), high.into()]
    }

    /// How far pegs go beyond that box.
    pub fn reach(&self) -> f32 {
        self.pegs.iter().map(|peg| peg.long).fold(0.0, f32::max)
    }

    /// How far a point is from a piece, if it is this far from the whole.
    pub fn distance(&self, cell: Cell, p: Vec3, whole: f32) -> f32 {
        let [low, high] = self.room(cell);
        let mut away = whole.max((low - p).max(p - high).max_element());
        for peg in &self.pegs {
            let mut next = peg.cell;
            next[peg.axis] += 1;
            if peg.cell == cell {
                away = away.min(peg.distance(p));
            } else if next == cell {
                away = away.max(self.gap - peg.distance(p));
            }
        }
        away
    }

    /// How far a hollow with walls of some thickness may go at a point, which is not into
    /// pegs and the holes for them.
    pub fn free(&self, p: Vec3, wall: f32) -> f32 {
        let all = (0..3).flat_map(|k| self.planes[k].iter().map(move |at| (k, at)));
        let free = all.map(|(k, at)| match p[k] - at {
            up if up > 0.0 => up - self.reach() - self.gap - wall,
            down => -down - wall,
        });
        free.fold(f32::INFINITY, f32::min)
    }

    /// The nearest places on the cuts around a piece, and which way into it is.
    pub fn faces(&self, cell: Cell, p: Vec3) -> impl Iterator<Item = (Vec3, Vec3)> {
        let [low, high] = self.room(cell);
        let ends = [(low, 1.0), (high, -1.0)];
        let all = (0..3).flat_map(move |k| ends.map(|(end, way)| (k, end, way)));
        all.filter(|(k, end, _)| end[*k].is_finite())
            .map(move |(k, end, way)| {
                let mut on = p;
                on[k] = end[k];
                (on, Vec3::AXES[k] * way)
            })
    }

    /// How far a place on a cut is from every peg, along the cut.
    pub fn off_pegs(&self, on: Vec3) -> f32 {
        let near = self.pegs.iter().filter(|peg| {
            let up = on[peg.axis] - peg.at[peg.axis];
            up.abs() < 0.5 * peg.long
        });
        let off = near.map(|peg| {
            let [u, v] = beside(peg.axis);
            let q = on - peg.at;
            (q[u].abs() - peg.half[0]).max(q[v].abs() - peg.half[1])
        });
        off.fold(f32::INFINITY, f32::min)
    }
}

/// Where to cut across an axis, so that nothing is longer than `most`: as few times as
/// possible, and where there is little to cut.
fn planes(deep: Deep, bounds: [Vec3; 2], axis: usize, most: f32, scale: f32) -> Vec<f32> {
    let [low, high] = bounds.map(|end| end[axis]);
    let pieces = ((high - low) / most).ceil().max(1.0) as usize;
    if pieces == 1 {
        return Vec::new();
    }
    let count = pieces * CHOICES;
    let at = |i: usize| low + (high - low) * i as f32 / count as f32;
    let sections = (1..count).map(|i| {
        let regions = regions(deep, bounds, axis, at(i));
        let area: f32 = regions.iter().map(|region| region.area).sum();
        // Flakes and faces that nothing holds together.
        let thin = regions.iter().filter(|region| region.deep * scale < THIN);
        (area, thin.count())
    });
    let sections: Vec<_> = sections.collect();
    let widest = sections.iter().map(|(area, _)| *area).fold(1.0, f32::max);
    let cost = |i: usize| {
        let (area, thin) = sections[i - 1];
        area / widest + 0.5 * thin as f32
    };
    // The best way to get to every place with so many cuts.
    let longest = (most * count as f32 / (high - low)).floor() as usize;
    let longest = longest.max(CHOICES);
    let shortest = CHOICES / 3;
    let uneven = |long: usize| (long as f32 / CHOICES as f32 - 1.0).powi(2) * 0.2;
    let mut best: Vec<Vec<Option<(f32, usize)>>> = vec![vec![None; count + 1]; pieces + 1];
    best[0][0] = Some((0.0, 0));
    for piece in 1..=pieces {
        for end in 1..=count {
            if (piece == pieces) != (end == count) {
                continue;
            }
            let from = end.saturating_sub(longest)..=end.saturating_sub(shortest);
            let ways = from.filter_map(|start| {
                let (before, _) = best[piece - 1][start]?;
                let own = if end == count { 0.0 } else { cost(end) };
                Some((before + own + uneven(end - start), start))
            });
            best[piece][end] = ways.min_by(|a, b| a.0.total_cmp(&b.0));
        }
    }
    let mut cuts = Vec::new();
    let mut end = count;
    for piece in (1..=pieces).rev() {
        let Some((_, start)) = best[piece][end] else {
            break;
        };
        if start > 0 {
            cuts.push(at(start));
        }
        end = start;
    }
    cuts.reverse();
    cuts
}

/// The parts of the section at a place across an axis.
fn regions(deep: Deep, bounds: [Vec3; 2], axis: usize, plane: f32) -> Vec<Region> {
    let [low, high] = bounds;
    let [u, v] = beside(axis);
    let step = ((high - low)[u].max((high - low)[v]) / STEPS as f32).max(1e-6);
    let [wide, tall] = [u, v].map(|k| ((high - low)[k] / step) as usize + 1);
    let at = |i: usize| {
        let mut p = low;
        p[axis] = plane;
        p[u] += (i % wide) as f32 * step;
        p[v] += (i / wide) as f32 * step;
        p
    };
    let all = (0..wide * tall).into_par_iter();
    let inside: Vec<f32> = all.map(|i| deep(at(i))).collect();
    let mut seen: Vec<bool> = inside.iter().map(|deep| *deep <= 0.0).collect();
    let mut regions = Vec::new();
    for start in 0..seen.len() {
        if std::mem::replace(&mut seen[start], true) {
            continue;
        }
        let mut own = vec![start];
        let mut next = 0;
        while let Some(i) = own.get(next).copied() {
            next += 1;
            let (x, y) = (i % wide, i / wide);
            let near = [
                (x > 0).then(|| i - 1),
                (x + 1 < wide).then_some(i + 1),
                (y > 0).then(|| i.wrapping_sub(wide)),
                (y + 1 < tall).then_some(i + wide),
            ];
            for j in near.into_iter().flatten() {
                if !std::mem::replace(&mut seen[j], true) {
                    own.push(j);
                }
            }
        }
        let deepest = own.iter().copied();
        let deepest = deepest.max_by(|a, b| inside[*a].total_cmp(&inside[*b]));
        let deepest = deepest.unwrap_or(start);
        regions.push(Region {
            area: own.len() as f32,
            at: at(deepest),
            deep: inside[deepest],
        });
    }
    regions
}

/// The largest peg that fits in the middle of a region, with some flesh around its hole.
fn peg(deep: Deep, region: &Region, axis: usize, long: f32, [gap, scale]: [f32; 2]) -> Option<Peg> {
    let rim = gap + RIM / scale;
    let [u, v] = beside(axis);
    let mut wide = (0.5 * region.deep).min(0.6 * long);
    // Not square, so that it goes in only two ways.
    while 2.0 * 0.7 * wide * scale >= THIN {
        let half = [wide, 0.7 * wide];
        let long = long.min(2.5 * wide);
        let fits = (0..12).all(|i| {
            let mut p = region.at;
            p[u] += half[0] * [-1.0, 1.0][i & 1];
            p[v] += half[1] * [-1.0, 1.0][i >> 1 & 1];
            p[axis] += long * [-0.5, 0.0, 1.0][i >> 2];
            deep(p) > rim
        });
        if fits {
            return Some(Peg {
                axis,
                at: region.at,
                half,
                long,
                cell: [0; 3],
            });
        }
        wide *= 0.85;
    }
    None
}
