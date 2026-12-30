use std::sync::{Arc, Mutex};

use glam::{Quat, Vec2, Vec3};

use crate::{
    Distance, Mouth, TaperedCapsule, Tooth, Tug,
    capsule::square_front,
    memo::{Digest, Memo},
    mouth::{PARTED, SWELL},
};

/// Headroom on the slope, which is measured on the surface and not proven.
/// How dark it is far down a gullet.
const GLOOM: f32 = 0.94;
/// How deep what goes along with stretched skin is, and over how much more that fades.
const SINKS: [f32; 2] = [0.045, 0.03];
/// How deep behind the skin of a shut head the inside of the mouth starts for strokes from
/// outside, and over how much more they fade out, and the same for the distance from the mouth.
const BEHIND_LIPS: [f32; 2] = [0.004, 0.018];
const AROUND_MOUTH: [f32; 2] = [0.03, 0.03];
/// Headroom on the slope, which is measured on the surface and not proven.
const SLOPE_MARGIN: f32 = 1.05;
/// How blunt the ends of a head are. 2 is an ellipse, and more is boxier.
const BLUNT: f32 = 2.4;
/// How far out from the line, relative to the skin, distances are smooth on the line itself. A
/// mouth that goes through there would get a crease otherwise.
const MIDST: f32 = 0.5;

/// How finely a head is looked over to measure it.
const ALONG: usize = 128;
const AROUND: usize = 64;

/// The nearest and furthest that a pull puts the skin, relative to the length.
const RADII: [f32; 2] = [0.004, 2.0];
/// The least that a pull reaches, in cells of the grid. Less than this it cannot hold.
const LEAST_CELLS: f32 = 1.1;
/// The steepest that pulls make a skin. See [`HeadMap::slope`].
const STEEPEST: f32 = 6.0;
/// Skin can't be pushed any closer to the bone than this, relative to the length.
const THINNEST: f32 = 0.04;
/// The most of its length that a head loses at once.
const MOST_SHORTER: f32 = 0.3;
/// A limb that starts this near the skin of a head sits on it, relative to the length.
const NEAR_SKIN: f32 = 0.12;
/// How much steeper than that, or than it was, a pull makes a skin that has a nose or lips on it
/// already, and the steepest that it gets that way.
const STEEPER: f32 = 1.25;
const TOO_STEEP: f32 = 14.0;
/// How many shapes are kept, so that nothing is worked out twice during a drag.
const KEPT: usize = 8;

/// One smooth skin around a line, without seams, in any shape.
///
/// A line runs through it from the back to the front, which for a head is the nose. The map
/// holds how far the skin is from that line, in every direction and all the way along, and
/// is smooth both ways. Everything is relative to its length. Both sides are the same.
#[derive(Clone, Debug, PartialEq)]
pub struct HeadMap {
    /// Row by row from the back to the front. Each goes from the top to the bottom.
    radii: Vec<f32>,
    /// How many numbers there are in a row.
    spokes: usize,
    /// How much of the length rounds off at the back and at the nose.
    ends: [f32; 2],
    slope: f32,
    /// The furthest that the skin is from the [`CORE`].
    reach: f32,
}

/// The piece of the line that a simple shape around the whole head is built on.
pub(crate) const CORE: [f32; 2] = [0.2, 0.8];

/// How the skin of a head slides along with a pull. All skin near the place goes the same way
/// as the hand, whichever way it faces, so a snout comes forward and its sides do not swell.
#[derive(Clone, Debug, PartialEq)]
pub struct Flow {
    /// The head before the pull.
    before: HeadMap,
    /// Where the skin that was taken hold of was, along the head and around it.
    place: [f32; 2],
    /// Where the hand took it, in the head's frame, on the half with positive x.
    push: Vec3,
    /// How many times as far from the line skin goes that is pushed in.
    squeeze: f32,
    /// How far away from the place skin still comes along.
    wide: [f32; 2],
    /// The same around the head for skin that slides to the side or along the head.
    side: f32,
    /// From how far beside the middle skin goes to the side as far as the place does.
    beside: f32,
    /// Whether the middle is too far off to come along, from 0 to 1.
    is_aside: f32,
    /// How much of the pull there was room for.
    share: f32,
}

/// How much of the way from the neck to the skin in hand the neck holds on to.
const HELD_BY_NECK: f32 = 0.6;

impl Flow {
    /// How much the skin that was at a place comes along, 1 where the hand is: when it slides
    /// over the head, and when it comes out or goes in.
    fn bump(&self, along: f32, around: f32) -> [f32; 2] {
        let own = self.place[1];
        // Skin at the top and the bottom goes on on the other side.
        let turns = |at: f32| [at - own, at + own, 2.0 - at - own].map(f32::abs);
        let bell = |turn: f32| (-0.5 * turn * turn).exp();
        // Both halves pull at the middle, or a groove stays between them.
        let both = |at: f32| -> f32 {
            let turns = turns(at).into_iter();
            turns.map(|turn| bell(turn / self.wide[1])).sum()
        };
        let nearest = turns(around).into_iter().fold(f32::INFINITY, f32::min);
        // Skin between the place and the middle slides along if the reach covers that.
        let end = if own < 0.5 { 0.0 } else { 1.0 };
        let from_middle = (own - end).abs();
        let nearest = if (around - end).abs() < from_middle {
            nearest * (2.0 * from_middle / self.side - 1.0).clamp(0.0, 1.0)
        } else {
            nearest
        };
        // The back end is in the neck and stays there, or it comes out under the chin.
        let from_neck = along / (HELD_BY_NECK * self.place[0]).max(1e-3);
        let from_neck = from_neck.clamp(0.0, 1.0);
        let loose = from_neck * from_neck * (3.0 - 2.0 * from_neck);
        let level = loose * bell((along - self.place[0]) / self.wide[0]);
        [bell(nearest / self.side), both(around) / both(own)].map(|bump| bump * level)
    }

    /// Whether it slides at all, and does not only go in or out.
    pub(crate) fn slides(&self) -> bool {
        self.push != Vec3::ZERO && self.share > 0.0
    }

    /// Where the skin went that was at a place, and how far from the line it is there.
    fn went(&self, [along, around]: [f32; 2]) -> ([f32; 2], f32) {
        let radius = self.before.radius(along, around);
        let [aside, bump] = self.bump(along, around).map(|bump| self.share * bump);
        let (sin, cos) = (around * std::f32::consts::PI).sin_cos();
        // The other half goes the other way, so the middle stays, and what is on it, such as
        // a nose, is not drawn apart.
        let x = radius * sin;
        let beside = (x / self.beside).clamp(0.0, 1.0);
        let beside = beside * beside * (3.0 - 2.0 * beside);
        // The ends of a head stay where they are.
        let own = self.place[0];
        let room = if self.push.z > 0.0 {
            (1.0 - along) / (1.0 - own).max(1e-3)
        } else {
            along / own.max(1e-3)
        };
        // A push that keeps to its own side moves both halves alike. If the middle stayed behind
        // then, it would stand out as a keel.
        let sideways = self.push.x.abs() / self.push.length().max(1e-6);
        let apart = ((sideways - 0.2) / 0.4).clamp(self.is_aside, 1.0);
        let ahead = bump.min(self.share) + (aside - bump.min(self.share)) * apart;
        let to = Vec3::new(
            (x + aside * beside * self.push.x).max(0.0),
            radius * cos + bump * self.push.y,
            along + ahead * room.min(1.0) * self.push.z,
        );
        let away = to.x.hypot(to.y);
        let around = to.x.atan2(to.y) / std::f32::consts::PI;
        ([to.z.clamp(0.0, 1.0), around], away)
    }

    /// Where the skin came from that is at a place now.
    fn source(&self, at: [f32; 2]) -> [f32; 2] {
        const CLOSE: f32 = 1e-4;
        let off = |from: [f32; 2]| {
            let (to, _) = self.went(from);
            [at[0] - to[0], at[1] - to[1]]
        };
        let size = |[a, b]: [f32; 2]| a.hypot(b);
        let mut from = at;
        let mut left = off(from);
        let mut step = 1.0;
        for _ in 0..24 {
            if size(left) < CLOSE || step < 0.02 {
                break;
            }
            let next = [0, 1].map(|k| (from[k] + step * left[k]).clamp(0.0, 1.0));
            let then = off(next);
            if size(then) < size(left) {
                (from, left) = (next, then);
                step = (1.5 * step).min(1.0);
            } else {
                step *= 0.5;
            }
        }
        from
    }

    /// Where the skin is now that was at a place.
    pub fn to(&self, from: [f32; 2]) -> [f32; 2] {
        if self.slides() {
            self.went(from).0
        } else {
            from
        }
    }
}

impl HeadMap {
    /// Puts all that it is into a digest.
    fn digest(&self, digest: &mut Digest) {
        let Self {
            radii,
            spokes,
            ends,
            slope,
            reach,
        } = self;
        digest.put((radii.len(), spokes));
        for radii in radii.chunks(16) {
            digest.put(radii.iter().map(|n| n.to_bits()).collect::<Vec<_>>());
        }
        digest.numbers(*ends).numbers([*slope, *reach]);
    }

    /// The rows and spokes of a new one. That is enough for lids, lips and ridges.
    pub const GRID: [usize; 2] = [33, 21];
    /// The most of each.
    pub const MOST: [usize; 2] = [96, 65];
    /// How many rows and spokes the pulls in old files have.
    pub const OLD_PULLS: [usize; 2] = [10, 6];

    /// A skin with rows of `spokes` numbers, from the back to the front. Each says how far
    /// the skin is from the line, from the top around one side to the bottom. `ends` is how
    /// much of the length rounds off at the back and at the front.
    ///
    /// `None` if the rows are not all full, if there are fewer than four rows or spokes or
    /// more than [`MOST`](Self::MOST), or if a number is not above zero.
    pub fn new(radii: Vec<f32>, spokes: usize, ends: [f32; 2]) -> Option<Arc<Self>> {
        static LAST: Mutex<Vec<Arc<HeadMap>>> = Mutex::new(Vec::new());
        let rows = radii.len().checked_div(spokes)?;
        let [most_rows, most_spokes] = Self::MOST;
        let fits = (4..=most_rows).contains(&rows) && (4..=most_spokes).contains(&spokes);
        let is_fine = |r: &f32| r.is_finite() && *r > 0.0;
        let is_fine = radii.iter().chain(&ends).all(is_fine) && ends.iter().all(|end| *end <= 0.5);
        if !fits || rows * spokes != radii.len() || !is_fine {
            return None;
        }
        let is_same =
            |map: &&Arc<Self>| map.radii == radii && map.spokes == spokes && map.ends == ends;
        let kept = || LAST.lock().unwrap_or_else(|broken| broken.into_inner());
        if let Some(map) = kept().iter().find(is_same) {
            return Some(map.clone());
        }
        let map = Arc::new(Self::measured(radii, spokes, ends));
        let mut last = kept();
        if last.len() == KEPT {
            last.remove(0);
        }
        last.push(map.clone());
        Some(map)
    }

    fn measured(radii: Vec<f32>, spokes: usize, ends: [f32; 2]) -> Self {
        let mut map = Self {
            radii,
            spokes,
            ends,
            slope: 1.0,
            reach: 0.0,
        };
        let skin = (0..=ALONG).flat_map(|i| (0..=AROUND).map(move |j| (i, j)));
        let away = skin.map(|(i, j)| {
            let p = map.point(i as f32 / ALONG as f32, j as f32 / AROUND as f32);
            p.distance(Vec3::Z * p.z.clamp(CORE[0], CORE[1]))
        });
        map.reach = away.fold(0.0, f32::max) * 1.01;
        map.slope = map.sample_slope() * SLOPE_MARGIN;
        map
    }

    /// The skin that is as far from the line everywhere as `radius` says for a place. See
    /// [`radius`](Self::radius).
    pub fn around(radius: impl Fn(f32, f32) -> f32, ends: [f32; 2]) -> Option<Arc<Self>> {
        let [rows, spokes] = Self::GRID;
        let part = |i: usize, count: usize| i as f32 / (count - 1) as f32;
        let places = (0..rows).flat_map(|row| (0..spokes).map(move |spoke| (row, spoke)));
        let radii = places.map(|(row, spoke)| radius(part(row, rows), part(spoke, spokes)));
        Self::new(radii.collect(), spokes, ends)
    }

    /// A plain one, round and slimmer toward the front.
    pub fn plain() -> Arc<Self> {
        let radius = |along: f32, _| 0.25 - 0.13 * along * along;
        Self::around(radius, [0.25, 0.14]).expect("all of it is above zero")
    }

    /// Changes how far the skin is from the line at each number of the grid. `by` gets how
    /// far along and around that is, and gives back a factor.
    fn scaled(&self, by: impl Fn(f32, f32) -> f32) -> Arc<Self> {
        self.reshaped(|radius, along, around| radius * by(along, around))
    }

    fn reshaped(&self, to: impl Fn(f32, f32, f32) -> f32) -> Arc<Self> {
        let rows = self.radii.len() / self.spokes;
        let radii = self.radii.iter().enumerate().map(|(i, radius)| {
            let along = (i / self.spokes) as f32 / (rows - 1) as f32;
            let around = (i % self.spokes) as f32 / (self.spokes - 1) as f32;
            to(*radius, along, around).clamp(RADII[0], RADII[1])
        });
        let map = Self::new(radii.collect(), self.spokes, self.ends);
        map.expect("the grid is as it was")
    }

    /// This after the `pulls` of an old file, which are a coarse grid of logarithms. `None`
    /// if there are not as many as [`OLD_PULLS`](Self::OLD_PULLS) says.
    pub fn with_old_pulls(&self, pulls: &[f32]) -> Option<Arc<Self>> {
        let [rows, spokes] = Self::OLD_PULLS;
        let is_fine = pulls.len() == rows * spokes && pulls.iter().all(|pull| pull.is_finite());
        is_fine.then(|| self.scaled(|along, around| sample(pulls, spokes, along, around).exp()))
    }

    /// Pulls the skin at a place until it is `by` times as far from the line. The skin
    /// around comes along, up to about `size` away, relative to the length. See
    /// [`radius`](Self::radius) for the place.
    pub fn pull(&self, along: f32, around: f32, by: f32, size: f32) -> Arc<Self> {
        self.flowed([along, around], by, [0.0; 2], size).0
    }

    /// The same, and the skin at the place also slides along the head and around it, by as
    /// much as `slide` says, straight on and not on a circle. The further it goes in all, the
    /// more skin comes along, so that a big pull makes a big form and not a spike.
    pub fn flowed(&self, from: [f32; 2], by: f32, slide: [f32; 2], size: f32) -> (Arc<Self>, Flow) {
        use std::f32::consts::PI;
        /// How much more skin comes along, relative to how far the pull goes out or in, and
        /// to how far it slides. With less for that, the skin ahead of it would fold.
        const FLOW: [f32; 2] = [0.6, 1.4];
        /// How much of the way to the middle skin can go.
        const TO_MIDDLE: f32 = 0.5;
        const LESS_THAN_MIDDLE: f32 = 0.6;
        let rows = self.radii.len() / self.spokes;
        let place = from.map(|at| at.clamp(0.0, 1.0));
        let by = by.clamp(0.05, 20.0);
        let own = self.radius(place[0], place[1]);
        let girth = PI * own;
        let ahead = (place[0] + slide[0]).clamp(0.0, 1.0) - place[0];
        let turned = girth * slide[1];
        let slid = turned.hypot(ahead);
        let reach = size;
        let size = size.hypot(FLOW[0] * own * (by - 1.0)).hypot(FLOW[1] * slid);
        // As wide across as along, but never all the way around.
        let around = (size / girth).min(0.35);
        // However far it slides, a pull that starts beside the middle leaves that
        // alone, such as the nose beside a cheek. With a reach that covers it, it comes along.
        let from_middle = place[1].min(1.0 - place[1]);
        let apart = (2.0 * from_middle * girth / reach - 1.0).clamp(0.0, 1.0);
        let side = around + (around.min(LESS_THAN_MIDDLE * from_middle) - around) * apart;
        let cells = [rows - 1, self.spokes - 1].map(|count| LEAST_CELLS / count as f32);
        let (sin, cos) = (place[1] * PI).sin_cos();
        let out = own * (by - 1.0).max(0.0);
        let x = own * sin;
        let push = Vec3::new(
            (out * sin + turned * cos).max(-TO_MIDDLE * x),
            out * cos - turned * sin,
            ahead,
        );
        let mut flow = Flow {
            before: self.clone(),
            place,
            push,
            squeeze: by.min(1.0),
            wide: [size.max(cells[0]), around.max(cells[1])],
            side: side.max(cells[1]),
            beside: x.max(0.5 * reach).max(1e-3),
            is_aside: (from_middle * girth / reach - 1.0).clamp(0.0, 1.0),
            share: 1.0,
        };
        // So that the skin at the place itself goes all the way.
        let grid = (0..self.radii.len()).map(|i| {
            let row = (i / self.spokes) as f32 / (rows - 1) as f32;
            let around = (i % self.spokes) as f32 / (self.spokes - 1) as f32;
            flow.bump(row, around)[1]
        });
        let peak = sample(&grid.collect::<Vec<_>>(), self.spokes, place[0], place[1]);
        // A pull goes no further than a skin that can still be drawn.
        let steepest = (STEEPER * self.slope).min(TOO_STEEP);
        let steepest = steepest.max(STEEPEST).max(1.01 * self.slope);
        let slides = flow.slides();
        for _ in 0..8 {
            let over = Flow {
                share: flow.share / peak,
                ..flow.clone()
            };
            let map = self.reshaped(|radius, along, around| {
                let (from, radius) = if slides {
                    let from = over.source([along, around]);
                    (from, over.went(from).1)
                } else {
                    ([along, around], radius)
                };
                // Skin that goes in never gets past the line.
                let bump = over.share * over.bump(from[0], from[1])[1];
                match over.squeeze < 1.0 {
                    true => (radius * (bump * over.squeeze.ln()).exp()).max(radius.min(THINNEST)),
                    false => radius,
                }
            });
            if map.slope <= steepest {
                return (map, flow);
            }
            flow.share *= 0.7;
        }
        flow.share = 0.0;
        (self.scaled(|_, _| 1.0), flow)
    }

    /// Row by row from the back to the front, each from the top to the bottom.
    pub fn radii(&self) -> &[f32] {
        &self.radii
    }

    /// How many numbers there are in a row.
    pub fn spokes(&self) -> usize {
        self.spokes
    }

    pub fn ends(&self) -> [f32; 2] {
        self.ends
    }

    /// The most that the distance to a head of any length changes per unit travelled.
    pub fn slope(&self) -> f32 {
        self.slope
    }

    /// How far the skin gets at most from the piece of the line between a fifth of the way
    /// and four fifths.
    pub fn reach(&self) -> f32 {
        self.reach
    }

    /// How far the skin is from the line, `along` it from 0 to 1 and `around` it from 0
    /// at the top to 1 at the bottom, before the ends round off.
    pub fn radius(&self, along: f32, around: f32) -> f32 {
        sample(&self.radii, self.spokes, along, around)
    }

    /// Distance to the skin of a head of length 1. It runs along z from the origin, with
    /// y up.
    fn height(&self, q: Vec3) -> f32 {
        let mut away = q.x.hypot(q.y);
        let around = q.x.abs().atan2(q.y) / std::f32::consts::PI;
        let mut radius = self.radius(q.z, around);
        if away < MIDST * radius {
            let within = 1.0 - away / (MIDST * radius);
            let round = 0.5 * (self.radius(q.z, 0.25) + self.radius(q.z, 0.75));
            radius += (round - radius) * within * within * (3.0 - 2.0 * within);
            away = 0.5 * (away * away / (MIDST * radius) + MIDST * radius);
        }
        let [back, front] = self.ends;
        let end = if q.z < 0.5 { back } else { front };
        let past = (end - q.z.min(1.0 - q.z)) / end;
        if past <= 0.0 {
            return away - radius;
        }
        let share = away / radius;
        let deep = (share.powf(BLUNT) + past.powf(BLUNT)).powf(1.0 / BLUNT) - 1.0;
        // Straight ahead of the nose, the radius to the side says nothing.
        let [sideways, ahead] = [share * share, past * past];
        deep * (sideways * radius + ahead * end) / (sideways + ahead)
    }

    /// The same as [`radius`](Self::radius), with the ends rounded off.
    pub fn skin(&self, along: f32, around: f32) -> f32 {
        let [back, front] = self.ends;
        let past = ((back - along) / back)
            .max((along - 1.0 + front) / front)
            .clamp(0.0, 1.0);
        self.radius(along, around) * (1.0 - past.powf(BLUNT)).powf(1.0 / BLUNT)
    }

    /// The point of the skin in a direction from the line, `along` it.
    fn point(&self, along: f32, around: f32) -> Vec3 {
        let radius = self.skin(along, around);
        let (sin, cos) = (around * std::f32::consts::PI).sin_cos();
        Vec3::new(radius * sin, radius * cos, along)
    }

    fn sample_slope(&self) -> f32 {
        const H: f32 = 1e-3;
        // On the surface, and then further and further out.
        const OUT: [f32; 5] = [1.0, 1.1, 1.3, 1.8, 3.0];
        let middle = Vec3::Z * 0.5;
        let mut steepest = 1.0f32;
        for i in 0..=ALONG {
            for (j, out) in (0..=AROUND).flat_map(|j| OUT.map(|out| (j, out))) {
                let p = self.point(i as f32 / ALONG as f32, j as f32 / AROUND as f32);
                let p = middle + (p - middle) * out;
                let along = |e: Vec3| self.height(p + e * H) - self.height(p - e * H);
                let slope = Vec3::new(along(Vec3::X), along(Vec3::Y), along(Vec3::Z));
                steepest = steepest.max(slope.length() / (2.0 * H));
            }
        }
        steepest
    }
}

/// The value of a smooth sheet over a grid of numbers. It has `spokes` numbers from the top
/// of the head to the bottom, and rows of those from the back to the front.
fn sample(grid: &[f32], spokes: usize, along: f32, around: f32) -> f32 {
    let rows = grid.len() / spokes;
    let (row, across) = cell(along, rows);
    let (spoke, down) = cell(around, spokes);
    let mut value = 0.0;
    for (i, a) in weights(across).into_iter().enumerate() {
        let row = (row + i).saturating_sub(1).min(rows - 1);
        for (j, b) in weights(down).into_iter().enumerate() {
            // What goes over the top or under the bottom comes back on the other side.
            let last = spokes as isize - 1;
            let spoke = (spoke as isize + j as isize - 1).abs();
            let spoke = last - (last - spoke).abs();
            value += a * b * grid[row * spokes + spoke as usize];
        }
    }
    value
}

/// Which cell of a row of `count` numbers a place from 0 to 1 is in, and where in it.
pub(crate) fn cell(at: f32, count: usize) -> (usize, f32) {
    let at = at.clamp(0.0, 1.0) * (count - 1) as f32;
    let first = (at as usize).min(count - 2);
    (first, at - first as f32)
}

/// How much each of four numbers in a row counts between the middle two, for a curve
/// without kinks.
pub(crate) fn weights(t: f32) -> [f32; 4] {
    let s = 1.0 - t;
    [
        s * s * s,
        3.0 * t * t * t - 6.0 * t * t + 4.0,
        3.0 * s * s * s - 6.0 * s * s + 4.0,
        t * t * t,
    ]
    .map(|w| w / 6.0)
}

/// Skin this close to a head goes with its jaw, and from the second on it does not at all.
/// Relative to its length.
const OWNED: [f32; 2] = [0.08, 0.25];

/// One skin over a whole bone, such as a head with its nose at the end of the bone. It can
/// have a mouth.
#[derive(Clone, Debug, PartialEq)]
pub struct Head {
    /// Unique among everything in a creature that has a name.
    pub name: Arc<str>,
    /// The bone that it covers, by the joint it leads to.
    pub home: Arc<str>,
    pub map: Arc<HeadMap>,
    /// How far it sticks out behind the bone and past its end, relative to its length.
    pub overhang: [f32; 2],
    /// Which way its top faces at rest. Only the part of it square to the bone counts.
    pub up: Vec3,
    /// How broadly the neck melts into it, relative to how long it is.
    pub softness: f32,
    pub mouth: Option<Mouth>,
}

impl Head {
    /// The [`softness`](Self::softness) of a neck that nobody has changed.
    pub const SOFTNESS: f32 = 0.12;

    /// The most that either [`overhang`](Self::overhang) can be.
    pub const MOST_OVERHANG: f32 = 0.45;
    /// The [`overhang`](Self::overhang) of a head that nobody has changed.
    pub const OVERHANG: [f32; 2] = [0.16, 0.0];

    /// A plain skin over a bone, facing up.
    pub fn plain(name: impl Into<Arc<str>>, home: impl Into<Arc<str>>) -> Self {
        Self {
            name: name.into(),
            home: home.into(),
            map: HeadMap::plain(),
            overhang: Self::OVERHANG,
            up: Vec3::Y,
            softness: Self::SOFTNESS,
            mouth: None,
        }
    }

    /// The same head with its back (0) or its nose (1) pulled out until it is `1 + by` times
    /// as long. What is far from that end stays where it is, and all of it as thick as it
    /// was. A pull goes only as far as [`overhang`](Self::overhang) can. `None` if it cannot
    /// go at all.
    pub fn stretched(&self, end: usize, by: f32) -> Option<Self> {
        // A shorter head sticks out more at the other end for its length.
        let fits = self.overhang[1 - end] / Self::MOST_OVERHANG - 1.0;
        // The end of the bone stays under the skin.
        let over = (self.overhang[end] - THINNEST) / (1.0 - THINNEST);
        let least = (-over.clamp(0.0, 0.25)).max(fits.min(0.0));
        let most = (Self::MOST_OVERHANG - self.overhang[end]) / (1.0 - Self::MOST_OVERHANG);
        self.resized(end, by.clamp(least, most.max(least)))
    }

    /// The same head with its nose pushed in by a part of its length, further than its bone
    /// goes. That has to get shorter, to as much of its length as this returns too, while its
    /// start stays where it is. `None` if [`stretched`](Self::stretched) can do that.
    pub fn shortened(&self, by: f32) -> Option<(Self, f32)> {
        let fits = self.overhang[0] / Self::MOST_OVERHANG - 1.0;
        let by = by.min(MOST_SHORTER).max(fits.min(0.0));
        let long = 1.0 - by;
        let cover = self.overhang[1].min(THINNEST);
        if by <= 0.0 || self.overhang[1] - by >= cover * long {
            return None;
        }
        let mut head = self.resized(1, -by)?;
        head.overhang[1] = cover;
        let bare = |head: &Self| 1.0 - head.overhang[0] - head.overhang[1];
        let bone = long * bare(&head) / bare(self);
        Some((head, bone))
    }

    /// See [`stretched`](Self::stretched), without a limit to `by`.
    fn resized(&self, end: usize, by: f32) -> Option<Self> {
        let long = 1.0 + by;
        // Where something is that was a part of the way along.
        let to = |at: f32| went(end, by, at);
        let from = |at: f32| {
            let [mut low, mut high] = [0.0f32, 1.0f32];
            for _ in 0..20 {
                let middle = 0.5 * (low + high);
                if to(middle) < at {
                    low = middle;
                } else {
                    high = middle;
                }
            }
            0.5 * (low + high)
        };
        let (spokes, rows) = (self.map.spokes, self.map.radii.len() / self.map.spokes);
        let places = (0..rows).map(|row| from(row as f32 / (rows - 1) as f32));
        let radii = places.flat_map(|along| {
            let part = |spoke: usize| spoke as f32 / (spokes - 1) as f32;
            (0..spokes).map(move |spoke| self.map.radius(along, part(spoke)) / long)
        });
        let map = HeadMap::new(radii.collect(), spokes, self.map.ends.map(|end| end / long))?;
        let mut overhang = self.overhang.map(|over| over / long);
        // Rounding must not take it past what it can be.
        overhang[end] = (self.overhang[end] + by) / long;
        let overhang = overhang.map(|over| over.clamp(0.0, Self::MOST_OVERHANG));
        let mouth = self.mouth.map(|mouth| {
            let hinge = Vec2::new(to(mouth.hinge.x), mouth.hinge.y / long);
            // The line still gets as low at the nose.
            let nearer = (1.0 - mouth.hinge.x) / ((1.0 - hinge.x) * long);
            Mouth {
                hinge,
                line: (mouth.line.tan() * nearer).atan(),
                corner: to(mouth.corner),
                lips: mouth.lips.map(|up| up / long),
                long: mouth.long / long,
                ..mouth
            }
        });
        Some(Self {
            map,
            overhang,
            softness: self.softness / long,
            mouth,
            ..self.clone()
        })
    }

    /// The same head with its skin pulled as in [`HeadMap::pull`]. The mouth goes along.
    pub fn pulled(&self, along: f32, around: f32, by: f32, size: f32) -> Self {
        self.flowed([along, around], by, [0.0; 2], size).0
    }

    /// The same head with its skin pulled as in [`HeadMap::flowed`]. The mouth goes along.
    pub fn flowed(&self, from: [f32; 2], by: f32, slide: [f32; 2], size: f32) -> (Self, Flow) {
        let (map, flow) = self.map.flowed(from, by, slide, size);
        let to = |q: Vec3| {
            let around = q.x.abs().atan2(q.y) / std::f32::consts::PI;
            let [along, turned] = flow.to([q.z, around]);
            let grown = map.radius(along, turned) / self.map.radius(q.z, around);
            let away = q.truncate().length() * grown;
            let (sin, cos) = (turned * std::f32::consts::PI).sin_cos();
            Vec3::new(away * sin * q.x.signum(), away * cos, along)
        };
        let mouth = self.mouth;
        let mouth = mouth.map(|mouth| mouth.followed(|q| self.map.height(q), to));
        let head = Self {
            map,
            mouth,
            ..self.clone()
        };
        (head, flow)
    }

    /// Takes a place at the skin of this head, at rest and in its frame, along to `to`, as
    /// [`carried`](Self::carried) does. `None` if it is not near the skin.
    pub(crate) fn carried_place(
        &self,
        to: &Self,
        bone: f32,
        flow: Option<&Flow>,
        at: Vec3,
    ) -> Option<Vec3> {
        let around = at.x.abs().atan2(at.y) / std::f32::consts::PI;
        let above = at.truncate().length() - self.map.skin(at.z, around);
        (above.abs() < NEAR_SKIN).then(|| {
            let tug = Tug {
                name: "".into(),
                of: "".into(),
                home: self.home.clone(),
                along: 1.0,
                at,
                reach: 1.0,
                pull: Vec3::ZERO,
            };
            self.carried(to, bone, flow, &tug).at
        })
    }

    /// Takes a pull at the resting skin of this head along to `to`, which is what became of
    /// the head as its skin was pulled and its ends were [`stretched`](Self::stretched). It
    /// holds the same skin, as much of it, and takes it as far.
    ///
    /// `bone` is how much of its length the bone still has, usually 1. `flow` is how the skin
    /// slid, if it did.
    pub fn carried(&self, to: &Self, bone: f32, flow: Option<&Flow>, tug: &Tug) -> Tug {
        // That says how much longer the head is.
        let bare = |head: &Self| 1.0 - head.overhang[0] - head.overhang[1];
        let long = bone * bare(self) / bare(to);
        let grown = [0, 1].map(|end| (to.overhang[end] * long - self.overhang[end]).abs());
        let end = usize::from((bone - 1.0).abs() > 1e-4 || grown[1] > grown[0]);
        let shut = self.mouth.map_or(tug.at, |mouth| mouth.shut(tug.at));
        let around = shut.x.abs().atan2(shut.y) / std::f32::consts::PI;
        let along = went(end, long - 1.0, shut.z);
        let [along, turned] = flow.map_or([along, around], |flow| flow.to([along, around]));
        let side = if tug.at.x < 0.0 { -1.0 } else { 1.0 };
        let turn = -side * (turned - around) * std::f32::consts::PI;
        let flat = Vec2::from_angle(turn).rotate(tug.at.truncate());
        let out = flat.extend(0.0);
        // What lies on the skin stays as thick.
        let more = to.map.skin(along, turned) * long - self.map.skin(shut.z, around);
        let out = (out + out.normalize_or_zero() * more) / long;
        Tug {
            at: out.with_z(along + (tug.at.z - shut.z) / long),
            reach: tug.reach / long,
            pull: tug.pull / long,
            ..tug.clone()
        }
    }

    pub(crate) fn problem(&self) -> Option<&'static str> {
        if !self.up.is_finite() {
            Some("up must be finite")
        } else if !(self.softness.is_finite() && self.softness > 0.0) {
            Some("softness must be positive")
        } else if !(self
            .overhang
            .iter()
            .all(|over| (0.0..=Self::MOST_OVERHANG).contains(over)))
        {
            Some("overhang must be from 0 to 0.45")
        } else if self.mouth.is_some_and(|mouth| !mouth.is_fine()) {
            Some("the numbers of its mouth must be finite")
        } else {
            None
        }
    }

    /// A mouth with what the skin around it leaves room for, and its teeth.
    fn teeth_of(&self, mouth: Mouth) -> (Mouth, Vec<Tooth>) {
        static TEETH: Memo<(Mouth, Vec<Tooth>), 64> = Memo::new();
        let mut digest = Digest::new();
        self.map.digest(&mut digest);
        let key = digest.printed(&mouth).key();
        TEETH.get(key, || {
            let mouth = mouth.arched(|q| self.map.height(q));
            let mouth = mouth.hollowed(|q| self.map.height(q));
            let teeth = mouth.grow_teeth(|q| self.map.height(q));
            (mouth, teeth)
        })
    }

    /// Puts it on its bone, with its jaw as far open as `open`, or else as it is at rest.
    /// `None` if the bone has no length.
    pub(crate) fn placed(
        &self,
        rest: &TaperedCapsule,
        posed: &TaperedCapsule,
        open: Option<f32>,
    ) -> Option<PosedHead> {
        let frame = |bone: &TaperedCapsule| {
            let [side, axis, front] = bone.frame();
            Quat::from_mat3(&glam::Mat3::from_cols(side, axis, front))
        };
        let [_, axis, _] = rest.frame();
        let up = square_front(self.up, axis);
        let turn = Quat::from_mat3(&glam::Mat3::from_cols(up.cross(axis), up, axis));
        let place = |bone: &TaperedCapsule, turn: Quat| {
            let [behind, ahead] = self.overhang;
            let length = bone.length() / (1.0 - behind - ahead);
            HeadPlace {
                origin: bone.end() - turn * Vec3::Z * (length * (1.0 - ahead)),
                turn: turn.normalize(),
                length,
            }
        };
        let mouth = self.mouth.map(Mouth::limited);
        let mouth = mouth.filter(|mouth| mouth.corner < Mouth::NONE);
        let rest_open = mouth.map_or(0.0, |mouth| mouth.open);
        let mouth = mouth.map(|mouth| {
            let open = open.unwrap_or(mouth.open);
            Mouth { open, ..mouth }.limited()
        });
        let (mouth, teeth) = mouth.map(|mouth| self.teeth_of(mouth)).unzip();
        let teeth = teeth.unwrap_or_default();
        (rest.length() > 0.0 && posed.length() > 0.0).then(|| PosedHead {
            name: self.name.clone(),
            home: self.home.clone(),
            map: self.map.clone(),
            rest: place(rest, turn),
            posed: place(posed, frame(posed) * frame(rest).inverse() * turn),
            softness: self.softness,
            mouth,
            rest_open,
            is_filled: false,
            teeth,
        })
    }
}

/// Where on a head something is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeadSpot {
    /// See [`HeadMap::radius`].
    pub along: f32,
    pub around: f32,
    /// Straight out from the line through the head.
    pub out: Vec3,
    /// How far it is from that line.
    pub away: f32,
}

/// Where a head is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeadPlace {
    /// The back of the head.
    pub origin: Vec3,
    /// From the head's frame to the world. There, z points to the nose and y up.
    pub turn: Quat,
    pub length: f32,
}

impl HeadPlace {
    /// Where a point of the world is in the head's frame, relative to its length.
    pub fn inside(&self, p: Vec3) -> Vec3 {
        self.turn.inverse() * (p - self.origin) / self.length
    }

    /// The point of the world that is there in the head's frame.
    pub fn outside(&self, q: Vec3) -> Vec3 {
        self.origin + self.turn * q * self.length
    }
}

/// Where something is that was at `at` along a head, once its `end` went out by `by`.
fn went(end: usize, by: f32, at: f32) -> f32 {
    /// How much of the length comes along, more and more toward the end.
    const COMES: f32 = 0.65;
    let long = 1.0 + by;
    let near = match end {
        0 => 1.0 - at / COMES,
        _ => 1.0 - (1.0 - at) / COMES,
    };
    let went = by * near.max(0.0).powi(2);
    match end {
        0 => (at - went + by) / long,
        _ => (at + went) / long,
    }
}

/// How far from a head skin still goes along with its jaw, relative to its length.
const NEAR_JAW: f32 = 0.08;

/// A head in a pose.
#[derive(Clone, Debug)]
pub struct PosedHead {
    pub name: Arc<str>,
    /// The bone that it covers.
    pub home: Arc<str>,
    pub map: Arc<HeadMap>,
    pub rest: HeadPlace,
    pub posed: HeadPlace,
    /// See [`Head::softness`].
    pub softness: f32,
    pub mouth: Option<Mouth>,
    /// How far the jaw is open at rest.
    pub rest_open: f32,
    /// Whether flesh fills the mouth, for a look at the skin without it.
    pub(crate) is_filled: bool,
    /// Those on the left. The right has the same.
    pub teeth: Vec<Tooth>,
}

impl PosedHead {
    /// The lower lip as it is now, on the skin from one corner of the mouth around the front to
    /// the other. Empty without a mouth.
    pub fn lower_lip(&self) -> Vec<Vec3> {
        let Some(mouth) = self.mouth else {
            return Vec::new();
        };
        let left = mouth.lips_on(|q| self.map.height(q)).into_iter();
        let left: Vec<_> = left.map(|q| mouth.dropped(q)).collect();
        let right = left.iter().rev().map(|q| q.with_x(-q.x));
        let around = left.iter().copied().chain(right);
        around.map(|q| self.posed.outside(q)).collect()
    }

    /// Where the front of the lower lip goes as the jaw opens, from here to as wide as it gets.
    /// Empty if there is no way left, or no mouth.
    pub fn jaw_way(&self) -> Vec<Vec3> {
        const STEPS: usize = 16;
        let Some(mouth) = self.mouth else {
            return Vec::new();
        };
        let lips = mouth.lips_on(|q| self.map.height(q));
        let Some(front) = lips.last().map(|q| q.with_x(0.0)) else {
            return Vec::new();
        };
        let left = Mouth::WIDEST - mouth.open;
        if left < 0.05 {
            return Vec::new();
        }
        let steps = (0..=STEPS).map(|i| mouth.open + left * i as f32 / STEPS as f32);
        let steps = steps.map(|open| Mouth { open, ..mouth }.dropped(front));
        steps.map(|q| self.posed.outside(q)).collect()
    }

    pub fn distance(&self, p: Vec3) -> Distance {
        self.distance_at(&self.posed, p)
    }

    /// Where a point is in the head's frame, relative to its length. There, the head goes
    /// from 0 to 1 along z, with y up.
    pub fn inside(&self, p: Vec3) -> Vec3 {
        self.posed.inside(p)
    }

    /// The same with the jaw shut.
    pub fn shut_at(&self, p: Vec3) -> Vec3 {
        self.shut(self.posed.inside(p))
    }

    /// How far it is from the corner of its mouth to the front, relative to its length.
    pub fn mouth_length(&self) -> f32 {
        let mouth = self.mouth;
        mouth.map_or(0.0, |mouth| mouth.length(|q| self.map.height(q)))
    }

    /// Where on the head a point is, in this pose.
    pub fn spot(&self, p: Vec3) -> HeadSpot {
        let place = &self.posed;
        let q = self.shut(place.inside(p));
        let flat = Vec3::new(q.x, q.y, 0.0);
        HeadSpot {
            along: q.z.clamp(0.0, 1.0),
            around: q.x.abs().atan2(q.y) / std::f32::consts::PI,
            out: place.turn * flat.normalize_or(Vec3::Y),
            away: flat.length() * place.length,
        }
    }

    fn distance_at(&self, place: &HeadPlace, p: Vec3) -> Distance {
        let q = place.inside(p);
        let skin = self.map.height(self.shut(q));
        let value = match self.mouth {
            Some(mouth) if !self.is_filled => {
                mouth.carve(skin + mouth.sunk([q; 2]), mouth.hollow(q, skin))
            }
            _ => skin,
        };
        Distance {
            value: value * place.length,
            slope: self.slope(),
        }
    }

    /// Where the skin at `q` is with the mouth shut.
    fn shut(&self, q: Vec3) -> Vec3 {
        self.mouth.map_or(q, |mouth| mouth.shut(q))
    }

    /// How much of the way a point of the skin goes along with the jaw, from 0 to 1.
    pub fn jaw_share(&self, p: Vec3) -> f32 {
        let Some(mouth) = self.mouth else {
            return 0.0;
        };
        // Other flesh may lie under the jaw.
        let away = self.distance(p).value / (NEAR_JAW * self.posed.length);
        let q = self.inside(p);
        // The floor of the mouth is on the jaw as a whole, also between the cheeks.
        let [cheek, floor] = [mouth.jaw_share(q), mouth.floor_share(q)];
        let share = (1.0 - away).clamp(0.0, 1.0) * (cheek + self.in_mouth(p) * (floor - cheek));
        mouth.along_with_teeth(q, share, &self.teeth)
    }

    /// Where the edge of a lip behind the corner meets the other one, if the mouth is shut at
    /// rest.
    pub fn joined_lips(&self, p: Vec3) -> Vec3 {
        let mouth = self.mouth.filter(|_| self.rest_open == 0.0);
        mouth.map_or(p, |mouth| {
            self.posed.outside(mouth.on_lips(self.posed.inside(p)))
        })
    }

    /// Whether a point is behind the corners of a mouth that is shut at rest, where the skin
    /// has no opening then. From 0 in front of them to 1. A snout has long folds there instead.
    pub fn behind_corners(&self, p: Vec3) -> f32 {
        let mouth = self.mouth.filter(|_| self.rest_open == 0.0);
        mouth.map_or(0.0, |mouth| {
            self.flat() * mouth.is_behind(self.posed.inside(p))
        })
    }

    /// Whether it has a mouth that is filled with flesh.
    pub fn is_filled(&self) -> bool {
        self.is_filled && self.mouth.is_some()
    }

    /// How much its mouth is that of a flat face with tight corners, and not of a snout,
    /// from 0 to 1.
    pub fn flat(&self) -> f32 {
        self.mouth.map_or(0.0, |mouth| mouth.tightness())
    }

    /// How round the lips are, in meters.
    pub fn lip(&self) -> f32 {
        self.mouth.map_or(0.0, |mouth| mouth.round()) * self.posed.length
    }

    /// How far a point is from the hollow of the mouth, relative to the length of the head.
    pub fn from_mouth(&self, p: Vec3) -> f32 {
        let Some(mouth) = self.mouth else {
            return f32::INFINITY;
        };
        let q = self.inside(p);
        mouth.hollow(q, self.map.height(mouth.shut(q)))
    }

    /// Whether it bends with the flesh of the bones where it is that of one piece. One with
    /// a mouth keeps its own shape.
    pub fn is_one_with_skin(&self) -> bool {
        self.mouth.is_none()
    }

    /// The same head on the resting body.
    pub(crate) fn resting(&self) -> Self {
        Self {
            posed: self.rest,
            ..self.clone()
        }
    }

    /// Whether a point of the surface is inside the mouth, from 0 for no to 1. Lips are not:
    /// that starts under what is skin when the mouth is shut.
    pub fn in_mouth(&self, p: Vec3) -> f32 {
        let Some(mouth) = self.mouth else {
            return 0.0;
        };
        let q = self.inside(p);
        let skin = self.map.height(mouth.shut(q));
        let away = |from: f32, to: f32, x: f32| {
            let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let near = 1.0 - away(0.001, 0.011, mouth.hollow(q, skin));
        near * away(0.004, 0.014, -skin - mouth.sunk([q; 2]))
    }

    /// How far behind the lips a point is, from 0 on the outside to 1, whether in the hollow
    /// or in the flesh around it, as far as clay on either jaw gets.
    pub(crate) fn within_lips(&self, p: Vec3) -> f32 {
        let Some(mouth) = self.mouth else {
            return 0.0;
        };
        let q = self.inside(p);
        let skin = self.map.height(mouth.shut(q));
        let deep = crate::mouth::smooth((-skin - BEHIND_LIPS[0]) / BEHIND_LIPS[1]);
        if deep <= 0.0 {
            return 0.0;
        }
        deep * (1.0
            - crate::mouth::smooth((mouth.hollow(q, skin) - AROUND_MOUTH[0]) / AROUND_MOUTH[1]))
    }

    /// How the skin at a point got to where it is by [sinking in](Mouth::folds), the other way
    /// around.
    pub(crate) fn sunk(&self, p: Vec3) -> Vec3 {
        self.mouth.map_or(Vec3::ZERO, |mouth| {
            let q = self.inside(p);
            let sunk = mouth.sunk([q; 2]) * self.posed.length;
            self.posed.turn * Vec3::X * (q.x.signum() * sunk)
        })
    }

    /// How far a point of the skin sinks in when a jaw opens this far, given as it is at rest,
    /// where it has not [sunk in](Mouth::folds) at all.
    pub fn sinking(&self, p: Vec3, open: f32) -> Vec3 {
        let Some(mouth) = self.mouth.filter(|mouth| mouth.folds > 0.0) else {
            return Vec3::ZERO;
        };
        let q = self.posed.inside(p);
        let rest = self.rest_open;
        let resting = Mouth {
            open: rest,
            ..mouth
        };
        let deep = -self.map.height(resting.shut(q));
        let near = 1.0 - ((deep - SINKS[0]) / SINKS[1]).clamp(0.0, 1.0);
        if near == 0.0 {
            return Vec3::ZERO;
        }
        let there = resting.turned(q, resting.relaxing(q, open) * self.owns(resting.shut(q)));
        let sunk = Mouth { open, ..mouth }.sunk([there; 2]) * near;
        self.posed.turn * Vec3::X * (-q.x.signum() * sunk * self.posed.length)
    }

    /// How a jaw turns to open this far from how it is at rest.
    pub fn jaw_turn(&self, open: f32) -> Quat {
        let turn = Quat::from_rotation_x(open - self.rest_open);
        self.posed.turn * turn * self.posed.turn.inverse()
    }

    /// How much light there is inside of the mouth at a point, from 1 at the lips to less the
    /// further down the throat it is.
    pub fn mouth_light(&self, p: Vec3) -> f32 {
        self.mouth
            .map_or(1.0, |mouth| 1.0 - GLOOM * mouth.gloom(self.inside(p)))
    }

    /// The most that how freely the lips move changes per meter.
    pub(crate) fn lip_fade(&self) -> f32 {
        self.mouth.map_or(0.0, |mouth| {
            1.5 / (PARTED * (1.0 - mouth.corner) * self.posed.length)
        })
    }

    /// See `Mouth::parted`.
    pub(crate) fn parted(&self, p: Vec3) -> f32 {
        let mouth = self.mouth;
        mouth.map_or(0.0, |mouth| mouth.parted(self.inside(p)))
    }

    /// See `Mouth::is_nearer_to_lower`.
    pub(crate) fn is_nearer_to_lower(&self, lips: [Vec3; 2]) -> bool {
        let lips = lips.map(|p| self.inside(p));
        self.mouth
            .is_some_and(|mouth| mouth.is_nearer_to_lower(lips))
    }

    pub(crate) fn is_jaw_at_rest(&self) -> bool {
        self.mouth.is_none_or(|mouth| mouth.open == self.rest_open)
    }

    /// Where a point near the skin would be if only the jaw were as it is at rest.
    pub(crate) fn relaxed(&self, p: Vec3) -> Vec3 {
        let Some(mouth) = self.mouth.filter(|_| !self.is_jaw_at_rest()) else {
            return p;
        };
        let q = self.posed.inside(p);
        let turn = mouth.relaxing(q, self.rest_open) * self.owns(mouth.shut(q));
        let to = mouth.turned(q, turn);
        self.posed.origin + self.posed.turn * to * self.posed.length
    }

    /// Like [`relaxed`](Self::relaxed), for the flesh around the teeth too: that goes along
    /// with its tooth, as [`jaw_share`](Self::jaw_share) says.
    pub(crate) fn relaxed_lips(&self, p: Vec3) -> Vec3 {
        let Some(mouth) = self.mouth.filter(|_| !self.is_jaw_at_rest()) else {
            return p;
        };
        let q = self.posed.inside(p);
        let far = mouth.open - self.rest_open;
        let share = mouth.relaxing(q, self.rest_open) / far * self.owns(mouth.shut(q));
        let turn = mouth.along_with_teeth(q, share, &self.teeth) * far;
        self.posed.outside(mouth.turned(q, turn))
    }

    /// The other way: where a point of the skin goes that is given with the jaw as at rest,
    /// and how it turns.
    pub(crate) fn opened(&self, p: Vec3) -> (Vec3, Quat) {
        let Some(mouth) = self.mouth.filter(|_| !self.is_jaw_at_rest()) else {
            return (p, Quat::IDENTITY);
        };
        let open = self.rest_open;
        let resting = Mouth { open, ..mouth };
        let q = self.posed.inside(p);
        let turn = resting.relaxing(q, mouth.open) * self.owns(resting.shut(q));
        let way = self.posed.turn * Quat::from_rotation_x(-turn) * self.posed.turn.inverse();
        (self.posed.outside(resting.turned(q, turn)), way)
    }

    /// How much of the skin around a place on the shut head goes with the head: not what
    /// the jaw only happens to be near.
    fn owns(&self, q: Vec3) -> f32 {
        let t = ((self.map.height(q).abs() - OWNED[0]) / (OWNED[1] - OWNED[0])).clamp(0.0, 1.0);
        1.0 - t * t * (3.0 - 2.0 * t)
    }

    /// Turns a direction at a place on the resting body, given as it is in this pose, back
    /// with the jaw.
    pub(crate) fn relaxed_way(&self, p: Vec3, way: Vec3) -> Vec3 {
        let Some(mouth) = self.mouth.filter(|_| !self.is_jaw_at_rest()) else {
            return way;
        };
        let open = self.rest_open;
        let q = self.rest.inside(p);
        let resting = Mouth { open, ..mouth };
        // Seen from the resting jaw, the other way around.
        let turn = -resting.relaxing(q, mouth.open) * self.owns(resting.shut(q));
        let turn = self.posed.turn * Quat::from_rotation_x(-turn) * self.posed.turn.inverse();
        turn * way
    }

    /// The furthest that a tooth can stick out of the skin, relative to the length of the
    /// head.
    pub fn overbite(&self) -> f32 {
        let long = self
            .teeth
            .iter()
            .map(|tooth| tooth.root.distance(tooth.tip));
        long.fold(0.0, f32::max)
    }

    /// The tooth that is at a point of the surface.
    pub fn tooth_at(&self, p: Vec3) -> Option<&Tooth> {
        let mouth = self.mouth?;
        let q = self.posed.inside(p);
        let on_jaw = mouth.on_jaw(q);
        let away = |tooth: &&Tooth| tooth.distance(if tooth.is_lower { on_jaw } else { q });
        let nearest = self
            .teeth
            .iter()
            .min_by(|a, b| away(a).total_cmp(&away(b)))?;
        (away(&nearest) < 2e-3).then_some(nearest)
    }

    /// Distance to the nearest tooth.
    pub(crate) fn bite(&self, p: Vec3) -> f32 {
        let Some(mouth) = self.mouth.filter(|_| !self.teeth.is_empty()) else {
            return f32::INFINITY;
        };
        let q = self.posed.inside(p);
        let on_jaw = mouth.on_jaw(q);
        let away = |tooth: &Tooth| tooth.distance(if tooth.is_lower { on_jaw } else { q });
        let nearest = self.teeth.iter().map(away).fold(f32::INFINITY, f32::min);
        nearest * self.posed.length
    }

    /// See [`HeadMap::reach`]. An open jaw goes further.
    pub fn reach(&self) -> f32 {
        self.map.reach + self.mouth.map_or(0.0, |mouth| mouth.swing()) + self.overbite()
    }

    /// Melts what is `flesh` away from `p` into the head.
    pub(crate) fn melt(&self, flesh: f32, p: Vec3, lips: [Vec3; 2]) -> f32 {
        self.melt_at(&self.posed, self.mouth, flesh, p, lips)
    }

    /// The same with both at rest.
    /// Puts all that matters to the resting body into a digest.
    pub(crate) fn digest_at_rest(&self, digest: &mut Digest) {
        let mouth = self.mouth.map(|mouth| Mouth {
            open: self.rest_open,
            ..mouth
        });
        self.map.digest(digest);
        digest.put(self.is_filled).number(self.softness);
        digest.printed(&(&self.name, &self.home, self.rest, mouth));
    }

    pub(crate) fn melt_at_rest(&self, flesh: f32, p: Vec3) -> f32 {
        let open = self.rest_open;
        let mouth = self.mouth.map(|mouth| Mouth { open, ..mouth });
        self.melt_at(&self.rest, mouth, flesh, p, [p; 2])
    }

    fn melt_at(
        &self,
        place: &HeadPlace,
        mouth: Option<Mouth>,
        flesh: f32,
        p: Vec3,
        lips: [Vec3; 2],
    ) -> f32 {
        let softness = self.softness * place.length;
        // Further away than this it does not reach past the flesh.
        let q = place.turn.inverse() * (p - place.origin);
        let core = Vec3::Z * q.z.clamp(CORE[0] * place.length, CORE[1] * place.length);
        if q.distance(core) - self.reach() * place.length >= flesh + softness {
            return flesh;
        }
        let q = q / place.length;
        let skin = self.map.height(mouth.map_or(q, |mouth| mouth.shut(q)));
        let head = skin * place.length;
        let near = (softness - (flesh - head).abs()).max(0.0);
        let melted = flesh.min(head) - near * near / (4.0 * softness);
        // The mouth goes through the bone inside the head too.
        mouth.map_or(melted, |mouth| {
            if self.is_filled {
                // Scales lie on the flesh around the teeth too.
                let flesh = melted / place.length;
                return mouth.socketed(flesh, q, &self.teeth).0 * place.length;
            }
            let lips = lips.map(|p| place.inside(p));
            let hollow = mouth.hollow_between(lips, skin);
            let flesh = melted / place.length + mouth.sunk(lips);
            let (flesh, room) = mouth.socketed(flesh, q, &self.teeth);
            mouth.dented(mouth.carve(flesh, hollow), room) * place.length
        })
    }

    /// The most that its distance changes per unit travelled.
    pub fn slope(&self) -> f32 {
        self.mouth.map_or(self.map.slope, |mouth| {
            // Where the mouth gets higher, that goes by the distance to the skin.
            let slope = self.map.slope * mouth.stretch();
            slope.max(1.0 + 1.1 * SWELL * slope)
        })
    }

    /// Center and radius of a sphere around the whole head.
    pub fn bounding_sphere(&self) -> (Vec3, f32) {
        self.sphere(&self.posed)
    }

    fn sphere(&self, place: &HeadPlace) -> (Vec3, f32) {
        let middle = place.origin + place.turn * Vec3::Z * (0.5 * place.length);
        let half = 0.5 * (CORE[1] - CORE[0]);
        (middle, (half + self.reach()) * place.length)
    }
}
