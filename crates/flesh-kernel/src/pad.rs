//! Fat that is painted on.
//!
//! The artist paints where it is and says what kind it is: how thick, how loose, how it hangs
//! and how lumpy. It holds the skin out from below, so sculpting stays on top of it, and it
//! swings by its own rules when the body moves.

use std::{collections::HashMap, sync::Arc};

use glam::Vec3;

use crate::{
    Field, Mask,
    clay::spread,
    memo::{Digest, Key},
    noise,
};

/// How thick the thickest is, relative to the limb.
const THICKEST: f32 = 1.1;
/// How much thicker hanging fat is at the bottom of its patch than it would be, and how much
/// is left at the top.
const BOTTOM: f32 = 2.2;
const TOP: f32 = 0.1;
/// How broad lumps are and how much of the thickness they take or add, relative to the limb
/// and to how thick the fat is.
const LUMP: f32 = 0.42;
const UNEVEN: f32 = 0.35;
/// Less paint than this is none.
const FAINT: f32 = 0.02;

/// What some fat is like. All go from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FatKind {
    /// How far it holds the skin out where all of the paint is.
    pub thick: f32,
    /// How much it swings, whatever the rest of the creature does.
    pub loose: f32,
    /// How much of it has sunk to the bottom of where it is painted.
    pub hang: f32,
    pub lumps: f32,
}

/// One of the numbers of a [`FatKind`], and its word in the creature's file.
pub type FatNumber = (&'static str, fn(&mut FatKind) -> &mut f32);

impl FatKind {
    pub const ALL: [FatNumber; 4] = [
        ("thick", |kind| &mut kind.thick),
        ("loose", |kind| &mut kind.loose),
        ("hang", |kind| &mut kind.hang),
        ("lumps", |kind| &mut kind.lumps),
    ];

    /// The same with every number where it can be.
    pub fn within(mut self) -> Self {
        for (_, field) in Self::ALL {
            let number = field(&mut self);
            *number = if number.is_finite() {
                number.clamp(0.0, 1.0)
            } else {
                0.0
            };
        }
        self
    }
}

/// Where paint of one mask is on the resting skin.
#[derive(Debug)]
pub struct Smear {
    spots: Vec<Spot>,
    cells: HashMap<[i32; 3], Vec<u32>>,
    step: f32,
    /// Stands for all of the spots.
    key: Key,
    /// Stands for the body that it is on.
    body: Key,
}

#[derive(Clone, Copy, Debug)]
struct Spot {
    at: Vec3,
    out: Vec3,
    paint: f32,
    /// How high it is in its patch, from 0 at the bottom to 1.
    high: f32,
}

impl Smear {
    /// `None` if there is no paint on the skin. `rest` is the body at rest that the mask is on.
    pub fn new(mask: &Mask, rest: &Field) -> Option<Self> {
        let paint = mask.clay(None)?;
        let step = paint.voxel();
        let found = spread(&paint.sculpted_bricks(), |middle| {
            let nodes = (0..512).map(|i| {
                let at = [i % 8, i / 8 % 8, i / 64].map(|n| n as f32 - 3.5);
                *middle + Vec3::from_array(at) * step
            });
            let on_skin = nodes.filter_map(|q| {
                let (away, slope) = paint.base(q)?;
                let out = slope.normalize_or(Vec3::Y);
                (away.abs() < 0.87 * step).then(|| Spot {
                    at: q - out * away,
                    out,
                    paint: paint.paint_at(q),
                    high: 0.5,
                })
            });
            on_skin.collect::<Vec<_>>()
        });
        let spots = found.concat();
        if !spots.iter().any(|spot| spot.paint > FAINT) {
            return None;
        }
        let mut cells: HashMap<_, Vec<u32>> = HashMap::new();
        for (i, spot) in spots.iter().enumerate() {
            cells.entry(cell(spot.at, step)).or_default().push(i as u32);
        }
        let mut digest = Digest::new();
        digest.number(step);
        for spot in &spots {
            digest.point(spot.at).number(spot.paint);
        }
        let key = digest.key();
        let mut smear = Self {
            spots,
            cells,
            step,
            key,
            body: stamp(rest),
        };
        smear.stack();
        Some(smear)
    }

    /// Whether the body at rest is still what it was made for.
    pub fn fits(&self, rest: &Field) -> bool {
        self.body == stamp(rest)
    }

    /// Finds out what hangs together, and how high each spot is in that.
    fn stack(&mut self) {
        let mut is_taken: Vec<bool> = self.spots.iter().map(|s| s.paint <= FAINT).collect();
        for first in 0..self.spots.len() {
            if std::mem::replace(&mut is_taken[first], true) {
                continue;
            }
            let mut patch = vec![first];
            let mut next = 0;
            while let Some(i) = patch.get(next).copied() {
                next += 1;
                for j in self.around(self.spots[i].at) {
                    if !std::mem::replace(&mut is_taken[j], true) {
                        patch.push(j);
                    }
                }
            }
            let heights = patch.iter().map(|i| self.spots[*i].at.y);
            let (low, high) = heights.fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), y| {
                (a.min(y), b.max(y))
            });
            for i in patch {
                let spot = &mut self.spots[i];
                spot.high = (spot.at.y - low) / (high - low).max(self.step);
            }
        }
    }

    /// Those in the cells around a place.
    fn around(&self, p: Vec3) -> impl Iterator<Item = usize> + '_ {
        let [x, y, z] = cell(p, self.step);
        (0..27)
            .map(move |n| [x + n % 3 - 1, y + n / 3 % 3 - 1, z + n / 9 - 1])
            .filter_map(|at| self.cells.get(&at))
            .flatten()
            .map(|i| *i as usize)
    }

    /// How much paint there is at a place on the resting skin, and how high that is in its
    /// patch.
    fn at(&self, p: Vec3, out: Vec3) -> (f32, f32) {
        let (mut paint, mut high, mut all, mut painted) = (0.0, 0.0, 0.0, 0.0);
        let reach = 2.0 * self.step;
        for i in self.around(p) {
            let spot = &self.spots[i];
            let near = (1.0 - spot.at.distance_squared(p) / (reach * reach)).max(0.0);
            // Not from the next finger.
            let share = near * near * spot.out.dot(out).max(0.0);
            all += share;
            paint += share * spot.paint;
            painted += share * spot.paint;
            high += share * spot.paint * spot.high;
        }
        if painted <= 0.0 {
            return (0.0, 0.5);
        }
        // Beyond the last bricks there is none.
        (paint / all.max(0.2), high / painted)
    }
}

/// Stands for a body at rest, without what is on it.
pub(crate) fn stamp(rest: &Field) -> Key {
    let mut digest = Digest::new();
    for key in rest.rest_keys() {
        digest.put(key);
    }
    digest.key()
}

/// Cells are as wide as spots are looked for.
fn cell(p: Vec3, step: f32) -> [i32; 3] {
    (p / (2.0 * step)).floor().to_array().map(|x| x as i32)
}

/// Fat of one kind on a creature.
#[derive(Clone, Debug)]
pub struct Pad {
    pub smear: Arc<Smear>,
    pub kind: FatKind,
}

impl Pad {
    /// How far it holds the skin out at a place on the resting body, where the limb is this
    /// thick.
    pub(crate) fn height(&self, p: Vec3, out: Vec3, limb: f32) -> f32 {
        let (paint, high) = self.smear.at(p, out);
        if paint <= 0.0 {
            return 0.0;
        }
        let FatKind { thick, hang, .. } = self.kind;
        let low = 1.0 - high;
        let sunk = TOP + (BOTTOM - TOP) * low * low * (3.0 - 2.0 * low);
        let sunk = 1.0 + (sunk - 1.0) * hang;
        THICKEST * thick * limb * paint * sunk
    }

    /// How much lumps add to that or take away.
    pub(crate) fn lump(&self, p: Vec3, out: Vec3, limb: f32) -> f32 {
        if self.kind.lumps <= 0.0 {
            return 0.0;
        }
        let uneven = noise::perlin((p / (LUMP * limb)).to_array(), 7);
        UNEVEN * self.kind.lumps * uneven * self.height(p, out, limb)
    }

    /// How much of the flesh there is of this kind, from 0 to 1.
    pub(crate) fn share(&self, p: Vec3, out: Vec3) -> f32 {
        self.smear.at(p, out).0.clamp(0.0, 1.0)
    }

    /// Stands for the shape that it gives the skin.
    pub(crate) fn digest(&self, digest: &mut Digest) {
        let FatKind {
            thick,
            hang,
            lumps,
            loose: _,
        } = self.kind;
        digest.put(self.smear.key).numbers([thick, hang, lumps]);
    }
}
