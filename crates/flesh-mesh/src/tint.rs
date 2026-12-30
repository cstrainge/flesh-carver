//! What a creature's looks come to at every place of its surface, for a view that has no time to
//! work that out for each pixel.
//!
//! The surface of the resting body lies in small bricks of a grid, and plates have bricks of their
//! own that move along with them. [`bake`](crate::bake) works out the same for textures.

use std::collections::{HashMap, HashSet};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use flesh_kernel::{Clay, Field, Scar, Vec3};
use glam::IVec3;
use rayon::prelude::*;

use crate::{
    Coats,
    bake::{Ground, Near, Seams},
};

/// Steps of the grid along each side of a brick, and the nodes that those are between.
pub const STEPS: usize = 4;
pub const NODES: usize = STEPS + 1;
/// Nodes of a brick.
pub const BRICK: usize = NODES * NODES * NODES;

/// How many bricks go in one piece of a file.
const PIECE: usize = 256;

/// The looks on a creature.
#[derive(Clone, Debug)]
pub struct Tint {
    /// How far it is from one node to the next.
    pub step: f32,
    pub bricks: Vec<Brick>,
}

/// The looks in a small cube somewhere on the surface. The nodes are in order of x, then y, then
/// z.
#[derive(Clone, Debug)]
pub struct Brick {
    /// The plate that it is on, or `None` for the skin.
    pub plate: Option<Arc<str>>,
    /// Which one it is along each axis, on the resting body or in the frame of the plate.
    pub at: [i32; 3],
    /// The color that looks add, and how much is left of what is under them.
    pub colors: Box<[[u8; 4]; BRICK]>,
    /// How rough and how much like metal they make it, both as much as they cover.
    pub surfaces: Box<[[u8; 4]; BRICK]>,
}

impl Tint {
    /// `field` is the creature at rest with all sculpting on it, and `along` about how many steps
    /// of the grid it is long. `None` once `is_off` says to stop.
    ///
    /// If only some places can look different from a tint from `before`, given as spheres, all
    /// others are taken from that one.
    pub fn new(
        field: &Field,
        scars: &[Vec<Scar>],
        coats: &Coats,
        along: f32,
        before: Option<(&Self, &[(Vec3, f32)])>,
        is_off: &AtomicBool,
    ) -> Option<Self> {
        let (low, high) = field.bounding_box();
        // It stays the same when sculpting makes the creature a little larger.
        let long = (high - low).max_element().max(1e-3).log2();
        let step = (0.25 * (4.0 * long).round()).exp2() / along;
        let before = before.filter(|(before, _)| before.step == step);
        let mut tint = Self {
            step,
            bricks: Vec::new(),
        };
        if coats.is_blank() {
            return Some(tint);
        }
        let is_touched = |p: Vec3, radius: f32| {
            before.is_none_or(|(_, spots)| {
                spots
                    .iter()
                    .any(|(middle, reach)| p.distance(*middle) < radius + reach)
            })
        };
        let strands = scars.iter().flatten();
        let strands = strands.filter(|scar| scar.brush().is_none());
        let strands: Vec<_> = strands.map(|scar| scar.strand(field)).collect();
        // It is measured a lot.
        let field = &field.clone().with_shortcuts();
        let ground = Ground::new(field, &strands, coats, Vec::new());
        // Around solid limbs the skin swells up.
        let swelling = field.plates().iter().map(|plate| plate.bulge);
        let swelling = swelling.fold(0.0, f32::max);
        // Paint is on the body without clay.
        let height = |clay: Option<&Clay>| clay.map_or(0.0, |clay| clay.high().max(clay.depth()));
        let sizes = ground.relief_sizes();
        let has_relief = !sizes.is_empty();
        let asks_depth = ground.asks_depth();
        let skin_corner = |p: Vec3, out: Vec3| Corner {
            relief: ground.reliefs(p, out, &sizes, |p| ground.skin_distance(p)),
            depth: ground.depth(p, out, asks_depth),
        };
        // Skin is drawn up to what came through it. Once that moves, the skin under it shows too.
        let pierced = field.plates().iter().filter(|plate| plate.peel > 0.0);
        let pierced: Vec<_> = pierced.map(|plate| (plate.center, plate.reach())).collect();
        let to_skin = |p: Vec3| {
            let whole = ground.skin_distance(p);
            // Measuring it once more is slow, and further away it makes no difference.
            let is_near = |(middle, reach): &(Vec3, f32)| p.distance(*middle) < reach + whole.abs();
            if !pierced.iter().any(is_near) {
                return whole;
            }
            let shown = field.shown_skin(p);
            if shown.abs() < whole.abs() {
                shown
            } else {
                whole
            }
        };
        let on_skin = Sheet {
            plate: None,
            distance: &to_skin,
            is_steep: coats.inside.cuts.is_some() && field.coat().is_some(),
            outside: &|p| p,
            is_touched: &is_touched,
            spots: coats.spots(None).map(|spots| {
                let clay = height(field.coat().map(|coat| &**coat.clay()));
                (spots, clay + swelling)
            }),
            sizes: &sizes,
            corner: (has_relief || asks_depth != [false; 2]).then_some(&skin_corner),
            seams: &|p, radius| ground.seams_near(p, radius, None),
            look: &|p, out, near| ground.skin_tint(p, out, near),
        };
        tint.bricks = on_skin.bricks([low, high], step, is_off)?;
        for (i, plate) in field.plates().iter().enumerate() {
            let reach = Vec3::splat(plate.radius + 2.0 * plate.thickness);
            let middle = plate.inside(plate.center);
            let plate_corner = |p: Vec3, out: Vec3| Corner {
                relief: ground.reliefs(p, out, &sizes, |p| ground.plate_distance(i, p)),
                depth: [0.0; 2],
            };
            let spots = coats.spots(Some(&plate.name));
            let shell = field.shells().get(i).and_then(|shell| shell.as_deref());
            let on_plate = Sheet {
                plate: Some(plate.name.clone()),
                distance: &|q| ground.plate_distance(i, plate.outside(q)),
                is_steep: coats.inside.cuts.is_some() && shell.is_some(),
                outside: &|q| plate.outside(q),
                is_touched: &is_touched,
                spots: spots.map(|spots| (spots, height(shell))),
                sizes: &sizes,
                corner: has_relief.then_some(&plate_corner),
                seams: &|p, radius| ground.seams_near(p, radius, Some(i)),
                look: &|p, out, near| ground.plate_tint(i, p, out, near),
            };
            let space = [middle - reach, middle + reach];
            tint.bricks.extend(on_plate.bricks(space, step, is_off)?);
        }
        if let Some((old, _)) = before {
            let side = tint.side();
            let radius = 0.5 * 3f32.sqrt() * side;
            let is_kept = |brick: &&Brick| {
                let middle = (IVec3::from_array(brick.at).as_vec3() + 0.5) * side;
                match &brick.plate {
                    None => !is_touched(middle, radius),
                    Some(name) => {
                        let plate = field.plate(name);
                        plate.is_some_and(|plate| !is_touched(plate.outside(middle), radius))
                    }
                }
            };
            tint.bricks
                .extend(old.bricks.iter().filter(is_kept).cloned());
        }
        Some(tint)
    }

    /// How many pieces [`pack`](Self::pack) makes of it.
    pub fn pieces(&self) -> usize {
        1 + self.bricks.len().div_ceil(PIECE)
    }

    /// One piece of it, to keep in a file.
    pub fn pack(&self, piece: usize) -> Vec<u8> {
        let mut bytes = Vec::new();
        let Some(piece) = piece.checked_sub(1) else {
            bytes.extend(self.step.to_le_bytes());
            return bytes;
        };
        for brick in self.bricks.iter().skip(piece * PIECE).take(PIECE) {
            // No name is empty, so that says it is the skin.
            let name = brick.plate.as_deref().unwrap_or_default();
            bytes.extend((name.len() as u32).to_le_bytes());
            bytes.extend(name.as_bytes());
            bytes.extend(brick.at.iter().flat_map(|at| at.to_le_bytes()));
            bytes.extend(brick.colors.iter().flatten());
            bytes.extend(brick.surfaces.iter().flatten());
        }
        bytes
    }

    /// Puts all [pieces](Self::pack) together again. `None` if they do not make sense.
    pub fn unpack(pieces: &[Vec<u8>]) -> Option<Self> {
        let (first, rest) = pieces.split_first()?;
        let step = f32::from_le_bytes(first.as_slice().try_into().ok()?);
        let unpacked = rest.par_iter().map(|piece| {
            let mut left = piece.as_slice();
            let mut bricks = Vec::new();
            while !left.is_empty() {
                let size = u32::from_le_bytes(*left.split_off(..4)?.first_chunk()?);
                let name = std::str::from_utf8(left.split_off(..size as usize)?).ok()?;
                let mut at = [0; 3];
                for at in &mut at {
                    *at = i32::from_le_bytes(*left.split_off(..4)?.first_chunk()?);
                }
                let mut shades = || {
                    let (all, _) = left.split_off(..4 * BRICK)?.as_chunks();
                    Some(Box::new(*all.first_chunk()?))
                };
                bricks.push(Brick {
                    plate: (!name.is_empty()).then(|| name.into()),
                    at,
                    colors: shades()?,
                    surfaces: shades()?,
                });
            }
            Some(bricks)
        });
        let bricks = unpacked.collect::<Option<Vec<_>>>()?.concat();
        Some(Self { step, bricks })
    }

    /// How far it is from one brick to the next.
    pub fn side(&self) -> f32 {
        STEPS as f32 * self.step
    }
}

/// How far down in a fold a point is and how far out on an edge, for each size that looks ask for.
pub(crate) type Relief = Vec<[f32; 2]>;

/// What is found out only at the corners of a brick, as it is slow and changes little.
pub(crate) struct Corner {
    pub relief: Relief,
    /// How thin the flesh is and how much bone is close below.
    pub depth: [f32; 2],
}

type LookAt<'a> = dyn Fn(Vec3, Vec3, Near) -> Stain + Sync + 'a;

/// What a look comes to at a point: a color and how much is left of what is under it, how rough
/// it is and how much of a metal.
pub(crate) type Stain = (Vec3, f32, f32, f32);

/// A surface that gets bricks. All points are in its own frame.
struct Sheet<'a> {
    plate: Option<Arc<str>>,
    distance: &'a (dyn Fn(Vec3) -> f32 + Sync),
    /// Where a point is on the creature.
    outside: &'a (dyn Fn(Vec3) -> Vec3 + Sync),
    /// Whether something was cut into it.
    is_steep: bool,
    /// Whether anything within this far of a point of the creature may have changed.
    is_touched: &'a (dyn Fn(Vec3, f32) -> bool + Sync),
    /// Balls around all that has a look, if that is not everywhere, and how much further from
    /// there the surface can be.
    spots: Option<(Vec<(Vec3, f32)>, f32)>,
    /// The sizes of folds and edges that looks ask for.
    sizes: &'a [u8],
    /// Finds out about a corner, if looks ask for any of that.
    corner: Option<&'a (dyn Fn(Vec3, Vec3) -> Corner + Sync)>,
    /// Finds what can make a seam within this far of a point.
    seams: &'a (dyn Fn(Vec3, f32) -> Seams + Sync),
    /// Takes a point of the creature and which way is out there, and what is known about its
    /// brick.
    look: &'a LookAt<'a>,
}

/// Finds out which cubes are near any look, for bricks and for each size above them.
///
/// A look that reaches far, over thick clay or with a wide brush, is near millions of bricks.
/// So each one is only written down at a size of which it takes up a few.
struct Looks {
    /// The first and the last brick that each look is near, along each axis.
    boxes: Vec<[IVec3; 2]>,
    /// For each size, starting with bricks: which looks are written down in a cube.
    written: Vec<HashMap<IVec3, Vec<u32>>>,
    /// For each size, the cubes with a smaller one in them that has looks written down.
    above: Vec<HashSet<IVec3>>,
}

impl Looks {
    /// How many cubes a look is written down in at most, along each axis.
    const MOST: i32 = 8;

    fn new(boxes: Vec<[IVec3; 2]>, largest: u32) -> Self {
        let mut written = vec![HashMap::<_, Vec<_>>::new(); largest as usize + 1];
        for (look, &[first, last]) in (0..).zip(&boxes) {
            let is_small =
                |size: &u32| ((last >> *size) - (first >> *size)).max_element() < Self::MOST;
            let size = (0..largest).find(is_small).unwrap_or(largest);
            let [a, b] = [first >> size, last >> size];
            for x in a.x..=b.x {
                for y in a.y..=b.y {
                    for z in a.z..=b.z {
                        let cube = written[size as usize].entry(IVec3::new(x, y, z));
                        cube.or_default().push(look);
                    }
                }
            }
        }
        let mut above = vec![HashSet::new()];
        for (cubes, inside) in written[..largest as usize].iter().enumerate() {
            let all = inside.keys().chain(&above[cubes]);
            let next = all.map(|at| *at >> 1).collect();
            above.push(next);
        }
        Self {
            boxes,
            written,
            above,
        }
    }

    /// Whether this cube may be near a look. About bricks it is sure.
    fn may_be_near(&self, at: IVec3, size: u32) -> bool {
        let is_in = |look: &u32| {
            let [first, last] = self.boxes[*look as usize];
            size > 0 || at.cmpge(first).all() && at.cmple(last).all()
        };
        let larger = (0..).zip(&self.written[size as usize..]);
        self.above[size as usize].contains(&at)
            || larger.into_iter().any(|(more, cubes)| {
                let looks = cubes.get(&(at >> more));
                looks.is_some_and(|looks| looks.iter().any(is_in))
            })
    }
}

impl Sheet<'_> {
    fn bricks(&self, space: [Vec3; 2], step: f32, is_off: &AtomicBool) -> Option<Vec<Brick>> {
        let side = STEPS as f32 * step;
        let [low, high] = space.map(|p| (p / side).floor().as_ivec3());
        // Cubes that halve until they are bricks, without those that have no surface in them.
        let widest = (high - low).max_element().max(0) as u32 + 1;
        let mut wide = widest.next_power_of_two() as i32;
        let mut cubes = vec![low];
        let looks = self.spots.as_ref().map(|(spots, more)| {
            let boxes = spots.par_iter().map(|(middle, reach)| {
                [-1.0, 1.0].map(|way| {
                    let p = (*middle + Vec3::splat(way * (reach + more))) / side;
                    (p.floor().as_ivec3() - low).clamp(IVec3::ZERO, high - low)
                })
            });
            Looks::new(boxes.collect(), wide.ilog2())
        });
        loop {
            let radius = 0.5 * side * wide as f32 * 3f32.sqrt();
            cubes = cubes
                .into_par_iter()
                .filter(|at| {
                    if looks
                        .as_ref()
                        .is_some_and(|looks| !looks.may_be_near((*at - low) / wide, wide.ilog2()))
                    {
                        return false;
                    }
                    let middle = (at.as_vec3() + 0.5 * wide as f32) * side;
                    // Distances are not exact everywhere, and posed skin can be a bit elsewhere.
                    let half = 0.5 * wide as f32 * side;
                    (self.is_touched)((self.outside)(middle), radius)
                        && self.has_surface(middle, half, 1.6 * radius + step)
                })
                .collect();
            if wide == 1 {
                break;
            }
            wide /= 2;
            let parts = (0..8).map(|i| IVec3::new(i & 1, i >> 1 & 1, i >> 2) * wide);
            let parts: Vec<_> = parts.collect();
            let split = cubes
                .iter()
                .flat_map(|at| parts.iter().map(move |part| *at + *part));
            cubes = split.collect();
        }
        let bricks: Vec<_> = cubes
            .into_par_iter()
            .filter_map(|at| self.brick(at, step, is_off))
            .collect();
        (!is_off.load(Ordering::Relaxed)).then_some(bricks)
    }

    /// Whether the surface may go through a cube that reaches `half` its size to each side. It
    /// does if it is measured to be within `room` of the middle.
    fn has_surface(&self, middle: Vec3, half: f32, room: f32) -> bool {
        let away = (self.distance)(middle);
        if away.abs() < room {
            return true;
        }
        // Beside the steep walls of a cut everything is measured to be much too far away. But
        // a wall that goes through has corners on both sides of it.
        const STEEPEST: f32 = 12.0;
        // One that only touches a corner has it just inside.
        const BEYOND: f32 = 1.25;
        self.is_steep
            && away.abs() < STEEPEST * room
            && (0..8).any(|i| {
                let way =
                    Vec3::from_array([i & 1, i >> 1 & 1, i >> 2].map(|n| 2.0 * n as f32 - 1.0));
                (self.distance)(middle + BEYOND * half * way).signum() != away.signum()
            })
    }

    /// `None` if there is nothing to see in it.
    fn brick(&self, at: IVec3, step: f32, is_off: &AtomicBool) -> Option<Brick> {
        if is_off.load(Ordering::Relaxed) {
            return None;
        }
        let corner = at.as_vec3() * (STEPS as f32 * step);
        let node = |i: usize| {
            let at = [i % NODES, i / NODES % NODES, i / NODES / NODES];
            Vec3::from_array(at.map(|n| n as f32))
        };
        // Skin is slow to measure and changes little from node to node, so every other one is
        // enough.
        const FEW: usize = STEPS / 2 + 1;
        let few: [f32; FEW * FEW * FEW] = std::array::from_fn(|i| {
            let at = [i % FEW, i / FEW % FEW, i / FEW / FEW];
            let at = Vec3::from_array(at.map(|n| 2.0 * n as f32));
            (self.distance)(corner + at * step)
        });
        let measured = |at: Vec3| {
            let at = 0.5 * at;
            let low = at.floor().min(Vec3::splat(FEW as f32 - 2.0));
            let t = at - low;
            let [x, y, z] = low.to_array().map(|n| n as usize);
            let line = |y: usize, z: usize| {
                let i = x + FEW * (y + FEW * z);
                (few[i] + (few[i + 1] - few[i]) * t.x, (few[i + 1] - few[i]))
            };
            let mix = |a: (f32, f32), b: (f32, f32), t: f32| {
                (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
            };
            let [a, b, c, d] = [
                line(y, z),
                line(y + 1, z),
                line(y, z + 1),
                line(y + 1, z + 1),
            ];
            let [near, far] = [mix(a, b, t.y), mix(c, d, t.y)];
            let (away, along_x) = mix(near, far, t.z);
            let along_y = (b.0 - a.0) + ((d.0 - c.0) - (b.0 - a.0)) * t.z;
            (
                away,
                Vec3::new(along_x, along_y, far.0 - near.0) / (2.0 * step),
            )
        };
        // What is near the surface, for the folds and edges there.
        let onto = |at: Vec3| {
            let (away, steep) = measured(at);
            let out = steep.normalize_or(Vec3::Y);
            // What shows there is what the surface next to it looks like.
            let off = (away / steep.length().max(0.5)).clamp(-4.0 * step, 4.0 * step);
            (corner + at * step - out * off, out)
        };
        let world = |(on, out): (Vec3, Vec3)| {
            let p = (self.outside)(on);
            (p, (self.outside)(on + out) - p)
        };
        let corners: Option<[Corner; 8]> = self.corner.map(|find| {
            std::array::from_fn(|i| {
                let at = [i & 1, i >> 1 & 1, i >> 2].map(|n| (n * STEPS) as f32);
                let (p, out) = world(onto(Vec3::from_array(at)));
                find(p, out)
            })
        });
        let side = STEPS as f32 * step;
        // Nodes are moved onto the surface, by up to a brick.
        let radius = 0.5 * 3f32.sqrt() * side + side;
        let seams = (self.seams)((self.outside)(corner + 0.5 * side), radius);
        let mut colors = Box::new([[0, 0, 0, 255]; BRICK]);
        let mut surfaces = Box::new([[0; 4]; BRICK]);
        let mut is_blank = true;
        for i in 0..BRICK {
            let (p, out) = world(onto(node(i)));
            let near = Near {
                sizes: self.sizes,
                corners: corners.as_ref(),
                seams: &seams,
                part: node(i) / STEPS as f32,
            };
            let (color, keep, rough, metal) = (self.look)(p, out, near);
            if keep > 0.998 {
                continue;
            }
            is_blank = false;
            let bits = |v: f32| (255.0 * v.clamp(0.0, 1.0)).round() as u8;
            // Dark colors need more steps than there are, so they are squeezed.
            let [r, g, b] = color.to_array().map(|v| bits(v.max(0.0).sqrt()));
            colors[i] = [r, g, b, bits(keep)];
            surfaces[i] = [bits(rough), bits(metal), 0, 0];
        }
        (!is_blank).then(|| Brick {
            plate: self.plate.clone(),
            at: at.to_array(),
            colors,
            surfaces,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_bricks_near_looks_of_any_reach() {
        let last = IVec3::splat(63);
        let near = |middle: IVec3, reach: i32| {
            [middle - reach, middle + reach].map(|at| at.clamp(IVec3::ZERO, last))
        };
        let boxes = vec![
            near(IVec3::new(9, 50, 20), 2),
            near(IVec3::new(40, 11, 31), 13),
            near(IVec3::new(60, 60, 60), 7),
        ];
        let looks = Looks::new(boxes.clone(), 6);
        for i in 0..64 * 64 * 64 {
            let at = IVec3::new(i % 64, i / 64 % 64, i / 64 / 64);
            let is_near = |[a, b]: &[IVec3; 2]| at.cmpge(*a).all() && at.cmple(*b).all();
            let is_near = boxes.iter().any(is_near);
            assert_eq!(looks.may_be_near(at, 0), is_near, "{at}");
            // None may get lost on the way down to it.
            assert!(!is_near || (0..=6).all(|size| looks.may_be_near(at >> size, size)));
        }
    }

    /// Paint over thick clay took all the memory there is.
    #[test]
    fn looks_that_reach_across_the_creature_take_little_room() {
        let everywhere = [IVec3::ZERO, IVec3::splat(223)];
        let looks = Looks::new(vec![everywhere; 5000], 8);
        let written = looks.written.iter().flat_map(HashMap::values);
        assert!(written.map(Vec::len).sum::<usize>() <= 5000 * 512);
    }

    /// Bricks were missing there, so the walls of a wound had spots in the color of the skin.
    #[test]
    fn steep_walls_get_all_their_bricks() {
        // A wall that leans, with everything measured to be ten times as far away.
        let wall = |p: Vec3| p.dot(Vec3::new(0.8, 0.6, 0.0)) - 0.31;
        let steep = |p: Vec3| 10.0 * wall(p);
        let stain = |_: Vec3, _: Vec3, _: Near| (Vec3::ONE, 0.0, 0.5, 0.0);
        let bricks = |is_steep: bool| {
            let sheet = Sheet {
                plate: None,
                distance: &steep,
                is_steep,
                outside: &|p| p,
                is_touched: &|_, _| true,
                spots: None,
                sizes: &[],
                corner: None,
                seams: &|_, _| Seams::default(),
                look: &stain,
            };
            let step = 0.05 / STEPS as f32;
            let space = [Vec3::ZERO, Vec3::splat(0.5)];
            let bricks = sheet.bricks(space, step, &AtomicBool::new(false)).unwrap();
            bricks.iter().map(|brick| brick.at).collect::<HashSet<_>>()
        };
        let missing = |bricks: &HashSet<[i32; 3]>| {
            let across = (0..400).map(|i| 0.0012 * i as f32);
            let points = across.map(|y| Vec3::new((0.31 - 0.6 * y) / 0.8, y, 0.237));
            let points = points.filter(|p| p.cmpgt(Vec3::ZERO).all() && p.x < 0.5);
            let at = points.map(|p| (p / 0.05).floor().as_ivec3().to_array());
            at.filter(|at| !bricks.contains(at)).count()
        };
        assert!(missing(&bricks(false)) > 0);
        assert_eq!(missing(&bricks(true)), 0);
    }
}
