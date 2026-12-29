//! Flesh that is pressed flat where it meets the floor.
//!
//! Under all that touches the floor lies a map. Each place on it says how far the flesh above is
//! pushed up, and how far to the sides because it has to go somewhere. Both are most at the
//! floor, and fade out on the way up to the bone. So what lies on the floor is flat, and bone
//! goes where the pose has it, through the floor if need be.
//!
//! The flesh itself does not change. As with [`Drift`](crate::Drift) it is measured where it
//! came from.

use glam::{Vec2, Vec3};
use rayon::prelude::*;

use crate::{Field, Floor};

/// Places along the longer side of the map.
const PLACES: usize = 96;
/// The least from one to the next, relative to the thinnest limb that is down there.
const FINEST: f32 = 0.06;
/// Free places around what touches the floor, relative to its own size.
const ROOM: f32 = 0.35;
/// How much of the flesh between the skin and the bone gives way at most, for the softest flesh.
const GIVE: f32 = 0.6;
/// How far up the push goes where there is no bone, relative to how thick the limb is.
const DEEP: f32 = 0.8;
/// How much of what is pressed away comes out at the sides.
const KEPT: f32 = 0.8;
/// The most that it is spread or squeezed along the floor. At 1 it would fold over itself.
const STEEPEST: f32 = 0.6;
/// The most that the push up changes from place to place along the floor.
const STEEP: f32 = 1.2;
/// How often the push to the sides is evened out, and how eagerly.
const ROUNDS: usize = 60;
const EAGER: f32 = 1.85;
/// Along the longer side of the map, for what [`Press::reach`] tells apart.
const PATCHES: usize = 5;
/// Skin that is this near is as good as reached.
const NEAR: f32 = 1e-4;

/// How the floor pushes the flesh of a posed creature.
#[derive(Clone, Debug)]
pub struct Press {
    middle: Vec3,
    /// Along the floor, and up from it.
    along: [Vec3; 2],
    up: Vec3,
    low: Vec2,
    side: f32,
    counts: [usize; 2],
    /// For each place, along the first side first: how far to both sides and how far up the
    /// flesh is pushed at the floor, and how high above the floor that ends.
    places: Vec<[f32; 4]>,
    slope: f32,
    most: f32,
    high: f32,
    /// How far below the floor the skin over each place would be without it.
    sunk: Vec<f32>,
}

/// A limb that comes near the floor.
struct Limb {
    /// Along the floor.
    ends: [Vec2; 2],
    highs: [f32; 2],
    /// No skin of it is further from the line between them.
    thick: f32,
    radius: f32,
}

impl Limb {
    /// How low it can be at most over a place on the floor, if it is there at all.
    fn lowest(&self, at: Vec2) -> Option<f32> {
        let ([a, b], [low, high]) = (self.ends, self.highs);
        let line = b - a;
        let t = (at - a).dot(line) / line.length_squared().max(1e-12);
        let t = t.clamp(0.0, 1.0);
        let off = self.thick * self.thick - (a + line * t).distance_squared(at);
        if off <= 0.0 {
            return None;
        }
        // One that is not level is cut at a slant.
        let tilt = (high - low) / line.length().max(1e-6);
        let least = low.min(high) - self.thick;
        Some((low + (high - low) * t - (off * (1.0 + tilt * tilt)).sqrt()).max(least))
    }
}

/// What is above a place on the floor.
#[derive(Clone, Copy, Default)]
struct Column {
    /// How far the skin would be below the floor.
    sunk: f32,
    /// How far it is pushed up.
    push: f32,
    /// Where the push ends.
    high: f32,
}

impl Press {
    /// How a floor pushes flesh that is posed so. `bones` is what is hard in it, posed the same
    /// way. `soft` goes from 0 for flesh that never gives way to 1. `None` if nothing touches the floor.
    pub fn new(flesh: &Field, bones: &Field, floor: &Floor, soft: f32) -> Option<Self> {
        let (middle, along, up) = (floor.middle(), floor.along(), floor.up());
        let flat = |p: Vec3| Vec2::from(along.map(|way| (p - middle).dot(way)));
        // The skin can be a bit further out than the limbs.
        let (_, high) = flesh.bounding_box();
        let limbs = flesh
            .parts()
            .iter()
            .map(|part| part.posed.bounding_sphere());
        let top = limbs.fold(Vec3::NEG_INFINITY, |top, (at, r)| top.max(at + r));
        let swell = (high - top).max_element().max(0.0);
        let (mut low, mut end) = (Vec2::INFINITY, Vec2::NEG_INFINITY);
        let mut thinnest = f32::INFINITY;
        let mut down = Vec::new();
        for part in flesh.parts() {
            let ends = [part.posed.start(), part.posed.end()];
            let [r0, r1] = part.posed.radii();
            let (_, reach) = part.posed.bounding_sphere();
            let thick = reach - 0.5 * ends[0].distance(ends[1]) + swell;
            let lowest = ends
                .iter()
                .map(|p| floor.above(*p))
                .fold(f32::INFINITY, f32::min);
            if lowest >= thick {
                continue;
            }
            for p in ends {
                low = low.min(flat(p) - thick);
                end = end.max(flat(p) + thick);
            }
            thinnest = thinnest.min(r0.min(r1));
            down.push(Limb {
                ends: ends.map(flat),
                highs: ends.map(|p| floor.above(p)),
                thick,
                radius: r0.max(r1),
            });
        }
        if down.is_empty() {
            return None;
        }
        let room = ROOM * (end - low).min_element();
        (low, end) = (low - room, end + room);
        let size = end - low;
        let side = (size.max_element() / PLACES as f32).max(FINEST * thinnest);
        let counts = [size.x, size.y].map(|size| (size / side).ceil() as usize + 1);
        let spot =
            |i: usize| low + side * Vec2::new((i % counts[0]) as f32, (i / counts[0]) as f32);
        let share = GIVE * soft.clamp(0.0, 1.0);
        if share <= 0.0 {
            return None;
        }
        let look = |i: usize| -> Option<Column> {
            let at = spot(i);
            let under = down
                .iter()
                .filter_map(|limb| Some((limb.lowest(at)?, limb.radius)));
            let (lowest, thick) = under.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))?;
            let foot = middle + along[0] * at.x + along[1] * at.y;
            let skin = climb(flesh, foot, up, [lowest, 0.0])?;
            let most = skin + DEEP * thick;
            let bone = climb(bones, foot, up, [skin, most]).unwrap_or(most);
            // Hardly more than what there is to give.
            let give = share * (bone - skin);
            let push = -skin / (1.0 + (-skin / give.max(1e-9)).powi(4)).powf(0.25);
            Some(Column {
                sunk: -skin,
                push,
                high: bone,
            })
        };
        let columns: Vec<Option<Column>> = (0..counts[0] * counts[1])
            .into_par_iter()
            .map(look)
            .collect();
        if columns.iter().flatten().all(|column| column.sunk < NEAR) {
            return None;
        }
        let mut press = Self {
            middle,
            along,
            up,
            low,
            side,
            counts,
            places: Vec::new(),
            slope: 0.0,
            most: 0.0,
            high: 0.0,
            sunk: columns
                .iter()
                .map(|column| column.map_or(0.0, |column| column.sunk))
                .collect(),
        };
        press.places = press.push(&columns);
        press.measure();
        Some(press)
    }

    /// What is pushed up has to come out at the sides, as if the flesh were water between the
    /// floor and the bone.
    fn push(&self, columns: &[Option<Column>]) -> Vec<[f32; 4]> {
        let [nx, ny] = self.counts;
        let is_inside = |i: usize| {
            let (x, y) = (i % nx, i / nx);
            (1..nx - 1).contains(&x) && (1..ny - 1).contains(&y)
        };
        let squeezed: Vec<f32> = columns
            .iter()
            .map(|column| {
                let column = column.unwrap_or_default();
                let left = (column.high + column.sunk - column.push).max(1e-6);
                KEPT * (column.push / left).min(1.0)
            })
            .collect();
        let mut level = vec![0.0f32; columns.len()];
        for _ in 0..ROUNDS {
            for odd in [0, 1] {
                for i in (0..columns.len()).filter(|i| (i % nx + i / nx) % 2 == odd) {
                    if is_inside(i) {
                        let around = level[i - 1] + level[i + 1] + level[i - nx] + level[i + nx];
                        let wanted = 0.25 * (around + self.side * self.side * squeezed[i]);
                        level[i] += EAGER * (wanted - level[i]);
                    }
                }
            }
        }
        let mut outs: Vec<Vec2> = (0..columns.len())
            .map(|i| {
                if !is_inside(i) {
                    return Vec2::ZERO;
                }
                let fall = |next: usize| (level[i - next] - level[i + next]) / (2.0 * self.side);
                Vec2::new(fall(1), fall(nx))
            })
            .collect();
        let edges = [1, nx].into_iter().flat_map(|next| {
            let pairs = outs.windows(next + 1);
            pairs.map(move |pair| pair[next].distance(pair[0]))
        });
        let steep = edges.fold(0.0, f32::max) / self.side;
        if steep > STEEPEST {
            outs.iter_mut().for_each(|out| *out *= STEEPEST / steep);
        }
        let highs = self.highs(columns);
        let push = |i: usize| columns[i].unwrap_or_default().push;
        // What comes from further in was as deep as it is there.
        let brought = (0..columns.len()).map(|i| {
            let from = Vec2::new((i % nx) as f32, (i / nx) as f32) - outs[i] / self.side;
            let most = Vec2::new(nx as f32, ny as f32) - 1.001;
            let from = from.clamp(Vec2::ZERO, most);
            let (x, y) = (from.x as usize, from.y as usize);
            let t = from - from.floor();
            let row = |j: usize| push(j) + (push(j + 1) - push(j)) * t.x;
            let (a, b) = (row(x + nx * y), row(x + nx * (y + 1)));
            a + (b - a) * t.y
        });
        let mut pushes: Vec<f32> = brought.collect();
        self.ease(&mut pushes);
        let places = outs.iter().zip(pushes).zip(highs);
        places
            .map(|((out, push), high)| [out.x, out.y, push, high])
            .collect()
    }

    /// Lets the push run out beside what is pressed, where it would stop too suddenly.
    fn ease(&self, pushes: &mut [f32]) {
        let [nx, ny] = self.counts;
        let (one, two) = (
            STEEP * self.side,
            STEEP * self.side * std::f32::consts::SQRT_2,
        );
        let count = pushes.len();
        let mut see = |i: usize, is_back: bool| {
            let (x, y) = (i % nx, i / nx);
            let (is_first, is_last) = (x == 0, x + 1 == nx);
            let mut most = pushes[i];
            let mut from = |is_there: bool, j: usize, less: f32| {
                if is_there {
                    most = most.max(pushes[j] - less);
                }
            };
            if is_back {
                from(!is_last, i + 1, one);
                from(y + 1 < ny, i + nx, one);
                from(y + 1 < ny && !is_last, i + nx + 1, two);
                from(y + 1 < ny && !is_first, i + nx - 1, two);
            } else {
                from(!is_first, i.wrapping_sub(1), one);
                from(y > 0, i.wrapping_sub(nx), one);
                from(y > 0 && !is_first, i.wrapping_sub(nx + 1), two);
                from(y > 0 && !is_last, (i + 1).wrapping_sub(nx), two);
            }
            pushes[i] = most;
        };
        (0..count).for_each(|i| see(i, false));
        (0..count).rev().for_each(|i| see(i, true));
    }

    /// Where the push ends, carried on to where nothing touches the floor.
    fn highs(&self, columns: &[Option<Column>]) -> Vec<f32> {
        let [nx, ny] = self.counts;
        let mut highs: Vec<f32> = columns.iter().map(|c| c.map_or(0.0, |c| c.high)).collect();
        let mut known: Vec<bool> = columns.iter().map(Option::is_some).collect();
        let mut rim: Vec<usize> = (0..highs.len()).filter(|i| known[*i]).collect();
        while !rim.is_empty() {
            let mut next: Vec<usize> = Vec::new();
            for i in rim {
                let (x, y) = (i % nx, i / nx);
                let mut add = |is_there: bool, j: usize| {
                    if is_there && !known[j] {
                        next.push(j);
                    }
                };
                add(x > 0, i.wrapping_sub(1));
                add(x + 1 < nx, i + 1);
                add(y > 0, i.wrapping_sub(nx));
                add(y + 1 < ny, i + nx);
            }
            next.sort_unstable();
            next.dedup();
            let found = next.iter().map(|i| {
                let (x, y) = (i % nx, i / nx);
                let (mut sum, mut count) = (0.0, 0.0);
                for b in y.saturating_sub(1)..=(y + 1).min(ny - 1) {
                    for a in x.saturating_sub(1)..=(x + 1).min(nx - 1) {
                        if known[a + nx * b] {
                            sum += highs[a + nx * b];
                            count += 1.0;
                        }
                    }
                }
                sum / f32::max(count, 1.0)
            });
            let found: Vec<f32> = found.collect();
            for (i, high) in next.iter().zip(found) {
                (highs[*i], known[*i]) = (high, true);
            }
            rim = next;
        }
        highs
    }

    fn measure(&mut self) {
        let [nx, _] = self.counts;
        let least = self
            .places
            .iter()
            .map(|place| place[3])
            .filter(|high| *high > 0.0);
        let least = least.fold(f32::INFINITY, f32::min);
        // It ends at least a bit above the floor, or it would tear there.
        for place in &mut self.places {
            place[3] = place[3]
                .max(1.5 * place[2])
                .max(self.side)
                .max(least.min(self.side));
        }
        let away = |place: &[f32; 4]| Vec3::new(place[0], place[1], place[2]).length();
        self.most = self.places.iter().map(away).fold(0.0, f32::max);
        self.high = self.places.iter().map(|place| place[3]).fold(0.0, f32::max);
        let up = self.places.iter().map(|place| 1.5 * away(place) / place[3]);
        let up = up.fold(0.0, f32::max);
        let edges = [1, nx].into_iter().flat_map(|next| {
            let pairs = self.places.windows(next + 1);
            pairs.map(move |pair| {
                let [a, b] = [pair[0], pair[next]].map(|p| Vec3::new(p[0], p[1], p[2]));
                (b - a).length()
            })
        });
        let across = edges.fold(0.0, f32::max) / self.side;
        self.slope = (up * up + 2.0 * across.powi(2)).sqrt();
    }

    /// Where the flesh at `p` would be without the floor.
    pub fn from(&self, p: Vec3) -> Vec3 {
        let off = p - self.middle;
        let high = off.dot(self.up);
        if high >= self.high {
            return p;
        }
        let flat = Vec2::from(self.along.map(|way| off.dot(way)));
        let [x, y, push, end] = self.at(flat);
        // From all of it at the floor to nothing at the top.
        let t = (high / end.max(1e-9)).clamp(0.0, 1.0);
        let share = 1.0 - t * t * (3.0 - 2.0 * t);
        p - (self.along[0] * x + self.along[1] * y + self.up * push) * share
    }

    fn at(&self, flat: Vec2) -> [f32; 4] {
        let [nx, ny] = self.counts;
        let last = Vec2::new(nx as f32, ny as f32) - 1.5;
        let at = (flat - self.low) / self.side;
        // Nothing is pushed beyond the map.
        if at.cmplt(Vec2::ZERO).any() || at.cmpgt(last + 0.5).any() {
            return [0.0; 4];
        }
        let at = at.clamp(Vec2::splat(0.5), last - 1e-3);
        let middle = (at + 0.5).floor();
        let t = at - middle;
        let weights = [
            0.5 * (0.5 - t) * (0.5 - t),
            0.75 - t * t,
            0.5 * (0.5 + t) * (0.5 + t),
        ];
        let first = middle.x as usize - 1 + nx * (middle.y as usize - 1);
        let mut sum = [0.0; 4];
        for (j, up) in weights.iter().enumerate() {
            for (i, side) in weights.iter().enumerate() {
                let place = &self.places[first + i + nx * j];
                for (sum, value) in sum.iter_mut().zip(place) {
                    *sum += side.x * up.y * value;
                }
            }
        }
        sum
    }

    /// The most that it changes per unit travelled.
    pub fn slope(&self) -> f32 {
        self.slope
    }

    /// Spheres around all the flesh that is pushed further than `least`, and by more than that
    /// further or less than by `other`, as middles and radii. Some two dozen at most.
    pub fn reach(&self, other: Option<&Self>, least: f32) -> Vec<(Vec3, f32)> {
        let [nx, ny] = self.counts;
        let patch = nx.max(ny).div_ceil(PATCHES);
        let mut spheres = Vec::new();
        for y in (0..ny).step_by(patch) {
            for x in (0..nx).step_by(patch) {
                let (mut high, mut low) = (0.0f32, 0.0f32);
                let mut is_pushed = false;
                // One more on each side, because each place counts for those next to it.
                for j in y.saturating_sub(1)..(y + patch + 1).min(ny) {
                    for i in x.saturating_sub(1)..(x + patch + 1).min(nx) {
                        let [out, aside, up, end] = self.places[i + nx * j];
                        if Vec3::new(out, aside, up).length_squared() > least * least {
                            is_pushed |=
                                other.is_none_or(|other| self.differs(other, [i, j], least));
                            high = high.max(end);
                            low = low.max(up).max(self.sunk[i + nx * j]);
                        }
                    }
                }
                if !is_pushed {
                    continue;
                }
                // To where it was, and a bit more for what comes from the side.
                let deep = low + self.side;
                let wide = self.side * (patch as f32 + 1.0);
                let flat = self.low
                    + self.side * (Vec2::new(x as f32, y as f32) + 0.5 * (patch as f32 - 1.0));
                let at = self.middle
                    + self.along[0] * flat.x
                    + self.along[1] * flat.y
                    + self.up * 0.5 * (high - deep);
                let radius = Vec3::new(wide, wide, high + deep).length() * 0.5;
                spheres.push((at, radius));
            }
        }
        spheres
    }

    /// Whether flesh over a place goes elsewhere than with another floor or pose.
    fn differs(&self, other: &Self, [i, j]: [usize; 2], least: f32) -> bool {
        let flat = self.low + self.side * Vec2::new(i as f32, j as f32);
        let foot = self.middle + self.along[0] * flat.x + self.along[1] * flat.y;
        let end = self.places[i + self.counts[0] * j][3];
        [0.0, 0.5].into_iter().any(|share| {
            let p = foot + self.up * share * end;
            self.from(p).distance_squared(other.from(p)) > least * least
        })
    }

    /// The same numbers for the graphics card, in rows of four. The first row says where the
    /// map lies, and each of the others is a row of its places. Also says how many there are in
    /// a row, and how many rows.
    pub fn rows(&self) -> ([usize; 2], Vec<[f32; 4]>) {
        let [nx, ny] = self.counts;
        let mut rows = vec![[0.0; 4]; nx];
        rows[0] = [self.low.x, self.low.y, self.side, self.high];
        rows[1] = self.middle.extend(self.slope).into();
        rows[2] = self.along[0].extend(0.0).into();
        rows[3] = self.along[1].extend(0.0).into();
        rows[4] = self.up.extend(0.0).into();
        rows.extend_from_slice(&self.places);
        ([nx, ny + 1], rows)
    }

    /// The furthest that any flesh is pushed.
    pub fn most(&self) -> f32 {
        self.most
    }
}

/// How high above the floor something begins, on the way up from below. `None` if that is not
/// between the two heights.
fn climb(what: &Field, foot: Vec3, up: Vec3, [from, to]: [f32; 2]) -> Option<f32> {
    let look = |at: f32| what.distance(foot + up * at).value;
    let (mut below, mut at) = (from, from);
    for _ in 0..48 {
        let away = look(at);
        if away < NEAR {
            // Distances can be steeper than they should be, so the last step can go too far.
            let mut inside = at;
            if away < -NEAR {
                for _ in 0..12 {
                    let middle = 0.5 * (below + inside);
                    let away = look(middle);
                    if away.abs() < NEAR {
                        return Some(middle);
                    }
                    if away < 0.0 {
                        inside = middle;
                    } else {
                        below = middle;
                    }
                }
            }
            return Some(inside);
        }
        if at >= to {
            return None;
        }
        below = at;
        at = (at + away).min(to);
    }
    Some(at)
}
