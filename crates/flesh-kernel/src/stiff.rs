//! Sculpted clay that keeps its shape while the flesh under it bends.
//!
//! The artist paints which clay is solid. Each patch of that paint is one piece, which goes
//! along with the flesh under its middle and turns as a whole. What lies between the patches
//! takes up all of the stretching.

use std::collections::HashMap;

use glam::{Quat, Vec3};

use crate::{Mask, clay::spread};

/// How much paint makes clay solid.
const ENOUGH: f32 = 0.5;
/// Fewer places than this are no patch.
const CRUMB: usize = 6;
/// The most nodes along a side of the grid of a patch.
const MOST_NODES: f32 = 28.0;
/// How far around a patch the clay goes over into soft clay, for the size of the patch, and
/// at least and at most in voxels.
const AROUND: f32 = 2.0;
const LEAST_AROUND: f32 = 2.0;
const MOST_AROUND: f32 = 20.0;

/// All solid patches of a creature's clay, on the mold.
#[derive(Clone, Debug, PartialEq)]
pub struct Stiff {
    patches: Vec<StiffPatch>,
}

/// One piece of solid clay.
#[derive(Clone, Debug, PartialEq)]
pub struct StiffPatch {
    /// The place on the skin that carries it, and the way out there.
    pub center: Vec3,
    pub out: Vec3,
    /// How far from there it matters.
    pub radius: f32,
    /// A grid that says how solid the clay is, from 0 to 255: where it starts, how far its
    /// nodes are apart and how many there are.
    pub low: Vec3,
    pub step: f32,
    pub size: [usize; 3],
    pub grid: Vec<u8>,
    /// Some places at its rim, and how far there is to go from there to soft clay at least.
    rim: Vec<Vec3>,
    margin: f32,
}

/// A place on the skin where the clay is solid, and the way out.
type Spot = (Vec3, Vec3);

impl Stiff {
    /// Finds the patches of a mask. `high` is how far the clay stands out at most. `None` if
    /// there are none.
    pub fn new(mask: &Mask, high: f32) -> Option<Self> {
        let paint = mask.clay(None)?;
        let voxel = paint.voxel();
        let high = high + 2.0 * voxel;
        let spots = patches(&painted(mask), voxel);
        let rounds: Vec<(Vec3, f32)> = spots.iter().map(|spots| round(spots)).collect();
        let numbers: Vec<usize> = (0..spots.len()).collect();
        let patches = spread(&numbers, |i| {
            let (middle, radius) = rounds[*i];
            let most = (AROUND * radius).clamp(LEAST_AROUND * voxel, MOST_AROUND * voxel);
            let is_near = |j: &usize| {
                let (other, size) = rounds[*j];
                j != i && other.distance(middle) < size + radius + 2.0 * most + high
            };
            let others: Vec<Spot> = numbers
                .iter()
                .filter(|j| is_near(j))
                .flat_map(|j| spots[*j].iter().copied())
                .collect();
            patch(&spots[*i], &others, most, high, voxel)
        });
        (!patches.is_empty()).then_some(Self { patches })
    }

    pub fn patches(&self) -> &[StiffPatch] {
        &self.patches
    }
}

/// All places on the skin with enough paint.
fn painted(mask: &Mask) -> Vec<Spot> {
    let Some(paint) = mask.clay(None) else {
        return Vec::new();
    };
    let voxel = paint.voxel();
    let found = spread(&paint.sculpted_bricks(), |middle| {
        let nodes = (0..512).map(|i| {
            let at = [i % 8, i / 8 % 8, i / 64].map(|n| n as f32 - 3.5);
            *middle + Vec3::from_array(at) * voxel
        });
        let on_skin = nodes.filter_map(|q| {
            let (away, slope) = paint.base(q)?;
            let is_painted = away.abs() < 0.87 * voxel && paint.paint_at(q) >= ENOUGH;
            let out = slope.normalize_or(Vec3::Y);
            is_painted.then(|| (q - out * away, out))
        });
        on_skin.collect::<Vec<_>>()
    });
    found.concat()
}

/// Splits them into those that hang together.
fn patches(spots: &[Spot], voxel: f32) -> Vec<Vec<Spot>> {
    // A little more than they are apart, or rounding could leave an empty cell in between.
    let key = |p: Vec3| (p / (1.1 * voxel)).floor().to_array().map(|x| x as i32);
    let mut cells: HashMap<[i32; 3], Vec<usize>> = HashMap::new();
    for (i, (p, _)) in spots.iter().enumerate() {
        cells.entry(key(*p)).or_default().push(i);
    }
    let mut is_taken = vec![false; spots.len()];
    let mut all = Vec::new();
    for first in 0..spots.len() {
        if std::mem::replace(&mut is_taken[first], true) {
            continue;
        }
        let mut patch = vec![first];
        let mut next = 0;
        while let Some(i) = patch.get(next).copied() {
            next += 1;
            let at = key(spots[i].0);
            for n in 0..27 {
                let way = [n % 3 - 1, n / 3 % 3 - 1, n / 9 - 1];
                let there = cells.get(&[0, 1, 2].map(|axis| at[axis] + way[axis]));
                for j in there.into_iter().flatten() {
                    if !std::mem::replace(&mut is_taken[*j], true) {
                        patch.push(*j);
                    }
                }
            }
        }
        all.push(patch.into_iter().map(|i| spots[i]).collect());
    }
    gather(all, voxel)
}

/// Adds crumbs at the rim of a patch to it, and leaves out those that are on their own.
fn gather(patches: Vec<Vec<Spot>>, voxel: f32) -> Vec<Vec<Spot>> {
    let is_crumb = |patch: &Vec<Spot>| patch.len() < CRUMB;
    let (crumbs, mut whole): (Vec<_>, Vec<_>) = patches.into_iter().partition(is_crumb);
    let rounds: Vec<_> = whole.iter().map(|patch| round(patch)).collect();
    for spot in crumbs.into_iter().flatten() {
        let near = whole.iter().zip(&rounds).enumerate();
        let near =
            near.filter(|(_, (_, (middle, size)))| spot.0.distance(*middle) < size + 3.0 * voxel);
        let away = near.map(|(i, (patch, _))| {
            let away = patch.iter().map(|(p, _)| p.distance(spot.0));
            (i, away.fold(f32::INFINITY, f32::min))
        });
        let nearest = away.min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((i, _)) = nearest.filter(|(_, away)| *away < 3.0 * voxel) {
            whole[i].push(spot);
        }
    }
    whole
}

/// The middle of some places, and how far they are from it.
fn round(spots: &[Spot]) -> (Vec3, f32) {
    let sum: Vec3 = spots.iter().map(|(p, _)| *p).sum();
    let middle = sum / spots.len().max(1) as f32;
    let away = spots.iter().map(|(p, _)| p.distance(middle));
    (middle, away.fold(0.0, f32::max))
}

/// How far a place is from some others along the skin. Up to `high` above or below them
/// does not count.
fn away(q: Vec3, spots: &[Spot], high: f32) -> f32 {
    let from = |(p, out): &Spot| {
        let v = q - *p;
        let up = v.dot(*out);
        (v - *out * up).length() + (up.abs() - high).max(0.0)
    };
    spots.iter().map(from).fold(f32::INFINITY, f32::min)
}

fn patch(spots: &[Spot], others: &[Spot], most: f32, high: f32, voxel: f32) -> StiffPatch {
    let (middle, _) = round(spots);
    let nearest = |a: &&Spot, b: &&Spot| a.0.distance(middle).total_cmp(&b.0.distance(middle));
    let (center, out) = *spots.iter().min_by(nearest).expect("a patch has a place");
    let more = most + high;
    let low = spots.iter().fold(Vec3::INFINITY, |low, (p, _)| low.min(*p)) - more;
    let end = spots
        .iter()
        .fold(Vec3::NEG_INFINITY, |end, (p, _)| end.max(*p))
        + more;
    let wide = end - low;
    let step = (wide.max_element() / (MOST_NODES - 1.0)).max(0.5 * voxel);
    let size = wide
        .to_array()
        .map(|wide| (wide / step).ceil() as usize + 1);
    // The places stand for a little of the skin around them.
    let part = 0.6 * voxel;
    let solid = |q: Vec3| {
        let own = (away(q, spots, high) - part).max(0.0);
        if own == 0.0 {
            return 1.0;
        }
        if own >= most {
            return 0.0;
        }
        // It ends where the next patch starts, so that the two share all there is in between.
        // Any shorter, and clay that is stretched would fold over at the rim.
        let other = (away(q, others, high) - part).max(0.0);
        let left = 1.0 - (own / most.min(own + other)).min(1.0);
        left * left * (3.0 - 2.0 * left)
    };
    let mut grid = Vec::with_capacity(size.iter().product());
    for z in 0..size[2] {
        for y in 0..size[1] {
            for x in 0..size[0] {
                let q = low + Vec3::new(x as f32, y as f32, z as f32) * step;
                grid.push((255.0 * solid(q)).round() as u8);
            }
        }
    }
    // The furthest places each way around the middle.
    let side = out.any_orthonormal_vector();
    let front = out.cross(side);
    let rim = (0..8).filter_map(|i| {
        let (sin, cos) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
        let way = side * cos + front * sin;
        let furthest = spots
            .iter()
            .max_by(|a, b| way.dot(a.0).total_cmp(&way.dot(b.0)));
        furthest.map(|(p, _)| *p)
    });
    let rim: Vec<Vec3> = rim.collect();
    let gap = rim.iter().map(|p| away(*p, others, high) - part);
    StiffPatch {
        center,
        out,
        radius: spots
            .iter()
            .map(|(p, _)| p.distance(center))
            .fold(0.0, f32::max)
            + more,
        low,
        step,
        size,
        grid,
        margin: gap.fold(most, f32::min).max(voxel),
        rim,
    }
}

impl StiffPatch {
    /// How solid the clay is at a place on the mold, from 0 to 1.
    pub fn at(&self, q: Vec3) -> f32 {
        let from = (q - self.low) / self.step;
        let last = Vec3::from(self.size.map(|n| n as f32 - 1.0));
        if from.min_element() < 0.0 || (last - from).min_element() <= 0.0 {
            return 0.0;
        }
        let base = from.floor();
        let t = from - base;
        let [x, y, z] = base.to_array().map(|x| x as usize);
        let node = |i: usize| {
            let [dx, dy, dz] = [i & 1, i >> 1 & 1, i >> 2];
            let at = x + dx + self.size[0] * (y + dy + self.size[1] * (z + dz));
            f32::from(self.grid[at]) / 255.0
        };
        let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let row = |i: usize| mix(node(i), node(i + 1), t.x);
        let sheet = |i: usize| mix(row(i), row(i + 2), t.y);
        mix(sheet(0), sheet(4), t.z)
    }
}

/// Where a patch is in some pose.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StiffNow {
    /// Where its [center](StiffPatch::center) is.
    pub center: Vec3,
    /// How it is turned from how it was on the mold.
    pub turn: Quat,
}

impl StiffNow {
    /// Where a place that goes along with it was on the mold.
    pub(crate) fn to_mold(self, patch: &StiffPatch, p: Vec3) -> Vec3 {
        patch.center + self.turn.inverse() * (p - self.center)
    }

    /// How much faster places on the mold go by than here, right next to it. `soft` tells
    /// where a place on the mold is now if nothing is solid.
    pub(crate) fn stretch(self, patch: &StiffPatch, soft: impl Fn(Vec3) -> Vec3) -> f32 {
        let off = patch.rim.iter().map(|q| {
            let held = self.center + self.turn * (*q - patch.center);
            soft(*q).distance(held)
        });
        1.5 * off.fold(0.0, f32::max) / patch.margin
    }
}
