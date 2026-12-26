use std::sync::{Arc, LazyLock, Mutex};

use glam::{Quat, Vec3};

use crate::{
    Distance, Mouth, TaperedCapsule, Tooth,
    capsule::square_front,
    mouth::{LIP, RISE},
};

/// Headroom on the slope, which is measured on the surface and not proven.
const SLOPE_MARGIN: f32 = 1.05;
/// How blunt the ends of a head are. 2 is an ellipse, and more is boxier.
const BLUNT: f32 = 2.4;

/// How finely a head is looked over to measure it.
const ALONG: usize = 128;
const AROUND: usize = 64;

/// How far a pull reaches, along the head and around it. It is broad, so that what it
/// moves still flows into the rest.
const PULL_WIDTH: [f32; 2] = [0.13, 0.2];
/// The most that a pull changes how far the skin is from the line, as a logarithm.
const FURTHEST: f32 = 0.9;
/// How many pulled heads are kept, so that nothing is worked out twice during a drag.
const KEPT: usize = 8;

/// The shape of a head as one skin, without seams between brow, cheek and jaw.
///
/// A line runs through the head from the back to the nose. The map holds how far the
/// skin is from that line, in every direction and all the way along, and is smooth both
/// ways. Everything is relative to the length of the head. Both sides are the same.
#[derive(Clone, Debug, PartialEq)]
pub struct HeadMap {
    /// Row by row from the back to the front. Each goes from the top to the bottom.
    radii: Vec<f32>,
    /// How much of the length rounds off at the back and at the nose.
    ends: [f32; 2],
    slope: f32,
    /// The furthest that the skin is from the [`CORE`].
    reach: f32,
    pulled: Option<Pulled>,
}

/// What a head was before it was pulled into another shape, and the pulls.
#[derive(Clone, Debug, PartialEq)]
struct Pulled {
    start: Arc<HeadMap>,
    pulls: Vec<f32>,
}

/// The piece of the line that a simple shape around the whole head is built on.
pub(crate) const CORE: [f32; 2] = [0.2, 0.8];

impl HeadMap {
    pub const ROWS: usize = 64;
    pub const SPOKES: usize = 33;
    /// The same for the pulls, which are much coarser.
    pub const PULL_ROWS: usize = 10;
    pub const PULL_SPOKES: usize = 6;

    /// The head of a deer, measured on a real skull.
    pub fn deer() -> Arc<Self> {
        static DEER: LazyLock<Arc<HeadMap>> = LazyLock::new(|| {
            let bytes = include_bytes!("heads/deer.bin");
            let whole = bytes.as_chunks().0.iter().map(|b| u16::from_le_bytes(*b));
            let radii = whole.map(|whole| f32::from(whole) / f32::from(u16::MAX));
            Arc::new(HeadMap::new(radii.collect(), [0.164, 0.116]))
        });
        DEER.clone()
    }

    /// # Panics
    ///
    /// If there are not [`ROWS`](Self::ROWS) times [`SPOKES`](Self::SPOKES) radii, or
    /// not all of them and of the ends are above zero.
    pub fn new(radii: Vec<f32>, ends: [f32; 2]) -> Self {
        assert_eq!(radii.len(), Self::ROWS * Self::SPOKES);
        assert!(radii.iter().chain(&ends).all(|r| *r > 0.0));
        let mut map = Self {
            radii,
            ends,
            slope: 1.0,
            reach: 0.0,
            pulled: None,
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

    /// This head before any pulls.
    fn start(self: &Arc<Self>) -> &Arc<Self> {
        self.pulled.as_ref().map_or(self, |pulled| &pulled.start)
    }

    /// How far each part of the skin has been pulled, row by row from the back to the front
    /// and each from the top to the bottom. They are logarithms: 0 is as it was. Empty if
    /// nothing has been pulled.
    pub fn pulls(&self) -> &[f32] {
        self.pulled.as_ref().map_or(&[], |pulled| &pulled.pulls)
    }

    /// The same head with these [`pulls`](Self::pulls) and no others.
    ///
    /// # Panics
    ///
    /// If there are not [`PULL_ROWS`](Self::PULL_ROWS) times
    /// [`PULL_SPOKES`](Self::PULL_SPOKES) of them, and not none either.
    pub fn with_pulls(self: &Arc<Self>, pulls: &[f32]) -> Arc<Self> {
        static LAST: Mutex<Vec<Arc<HeadMap>>> = Mutex::new(Vec::new());
        let start = self.start();
        if pulls.is_empty() {
            return start.clone();
        }
        assert_eq!(pulls.len(), Self::PULL_ROWS * Self::PULL_SPOKES);
        let limited = |pull: &f32| if pull.is_finite() { *pull } else { 0.0 };
        let limited = |pull| limited(pull).clamp(-FURTHEST, FURTHEST);
        let pulls: Vec<f32> = pulls.iter().map(limited).collect();
        let is_same = |map: &&Arc<HeadMap>| {
            let pulled = map.pulled.as_ref();
            pulled.is_some_and(|old| old.pulls == pulls && old.start == *start)
        };
        let mut last = LAST.lock().unwrap_or_else(|broken| broken.into_inner());
        if let Some(map) = last.iter().find(is_same) {
            return map.clone();
        }
        let mut radii = start.radii.clone();
        for (i, radius) in radii.iter_mut().enumerate() {
            let along = (i / Self::SPOKES) as f32 / (Self::ROWS - 1) as f32;
            let around = (i % Self::SPOKES) as f32 / (Self::SPOKES - 1) as f32;
            *radius *= sample(&pulls, Self::PULL_SPOKES, along, around).exp();
        }
        let mut map = Self::new(radii, start.ends);
        map.pulled = Some(Pulled {
            start: start.clone(),
            pulls,
        });
        let map = Arc::new(map);
        if last.len() == KEPT {
            last.remove(0);
        }
        last.push(map.clone());
        map
    }

    /// The [`pulls`](Self::pulls) after one more, that makes the skin at a place `by` times
    /// as far from the line. See [`radius`](Self::radius) for the place.
    pub fn pull(&self, along: f32, around: f32, by: f32) -> Vec<f32> {
        let count = Self::PULL_ROWS * Self::PULL_SPOKES;
        let place = [along.clamp(0.0, 1.0), around.clamp(0.0, 1.0)];
        let bump = |i: usize| {
            let row = (i / Self::PULL_SPOKES) as f32 / (Self::PULL_ROWS - 1) as f32;
            let spoke = (i % Self::PULL_SPOKES) as f32 / (Self::PULL_SPOKES - 1) as f32;
            let away = [row - place[0], spoke - place[1]];
            let [a, b] = [0, 1].map(|k| away[k] / PULL_WIDTH[k]);
            (-0.5 * (a * a + b * b)).exp()
        };
        let bumps: Vec<f32> = (0..count).map(bump).collect();
        // So that the skin at the place itself goes all the way.
        let peak = sample(&bumps, Self::PULL_SPOKES, place[0], place[1]);
        let by = by.max(1e-3).ln() / peak;
        let old = self.pulls().iter().copied().chain(std::iter::repeat(0.0));
        let pulls = bumps.iter().zip(old).map(|(bump, old)| old + by * bump);
        pulls.map(|pull| pull.clamp(-FURTHEST, FURTHEST)).collect()
    }

    pub fn radii(&self) -> &[f32] {
        &self.radii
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
        sample(&self.radii, Self::SPOKES, along, around)
    }

    /// Distance to the skin of a head of length 1. It runs along z from the origin, with
    /// y up.
    fn height(&self, q: Vec3) -> f32 {
        let away = q.x.hypot(q.y);
        let around = q.x.abs().atan2(q.y) / std::f32::consts::PI;
        let radius = self.radius(q.z, around);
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

    /// The point of the skin in a direction from the line, `along` it.
    fn point(&self, along: f32, around: f32) -> Vec3 {
        let [back, front] = self.ends;
        let past = ((back - along) / back)
            .max((along - 1.0 + front) / front)
            .clamp(0.0, 1.0);
        let radius = self.radius(along, around) * (1.0 - past.powf(BLUNT)).powf(1.0 / BLUNT);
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
fn cell(at: f32, count: usize) -> (usize, f32) {
    let at = at.clamp(0.0, 1.0) * (count - 1) as f32;
    let first = (at as usize).min(count - 2);
    (first, at - first as f32)
}

/// How much each of four numbers in a row counts between the middle two, for a curve
/// without kinks.
fn weights(t: f32) -> [f32; 4] {
    let s = 1.0 - t;
    [
        s * s * s,
        3.0 * t * t * t - 6.0 * t * t + 4.0,
        3.0 * s * s * s - 6.0 * s * s + 4.0,
        t * t * t,
    ]
    .map(|w| w / 6.0)
}

/// How far into a head the joint is that it hangs on, relative to its length.
const JOINT: f32 = 0.16;

/// Skin this close to a head goes with its jaw, and from the second on it does not at all.
/// Relative to its length.
const OWNED: [f32; 2] = [0.08, 0.25];

/// A head that covers a bone, with its nose at the end of the bone.
#[derive(Clone, Debug, PartialEq)]
pub struct Head {
    /// Unique among everything in a creature that has a name.
    pub name: Arc<str>,
    /// The bone that it covers, by the joint it leads to.
    pub home: Arc<str>,
    pub map: Arc<HeadMap>,
    /// Which way its top faces at rest. Only the part of it square to the bone counts.
    pub up: Vec3,
    /// How broadly the neck melts into it, relative to how long it is.
    pub softness: f32,
    pub mouth: Option<Mouth>,
}

impl Head {
    /// The [`softness`](Self::softness) of a neck that nobody has changed.
    pub const SOFTNESS: f32 = 0.12;

    pub(crate) fn problem(&self) -> Option<&'static str> {
        if !self.up.is_finite() {
            Some("up must be finite")
        } else if !(self.softness.is_finite() && self.softness > 0.0) {
            Some("softness must be positive")
        } else if self.mouth.is_some_and(|mouth| !mouth.is_fine()) {
            Some("the numbers of its mouth must be finite")
        } else {
            None
        }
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
            let length = bone.length() / (1.0 - JOINT);
            HeadPlace {
                origin: bone.end() - turn * Vec3::Z * length,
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
            teeth: mouth.map_or(Vec::new(), |mouth| mouth.grow_teeth(|q| self.map.height(q))),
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
    fn inside(&self, p: Vec3) -> Vec3 {
        self.turn.inverse() * (p - self.origin) / self.length
    }

    /// The point of the world that is there in the head's frame.
    pub fn outside(&self, q: Vec3) -> Vec3 {
        self.origin + self.turn * q * self.length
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
    pub fn distance(&self, p: Vec3) -> Distance {
        self.distance_at(&self.posed, p)
    }

    /// Where a point is in the head's frame, relative to its length. There, the head goes
    /// from 0 to 1 along z, with y up.
    pub fn inside(&self, p: Vec3) -> Vec3 {
        self.posed.inside(p)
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
            Some(mouth) if !self.is_filled => mouth.carve(skin, mouth.hollow(q, skin)),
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
        (1.0 - away).clamp(0.0, 1.0) * mouth.jaw_share(self.inside(p))
    }

    /// Whether it has a mouth that is filled with flesh.
    pub fn is_filled(&self) -> bool {
        self.is_filled && self.mouth.is_some()
    }

    /// How round the lips are, in meters.
    pub fn lip(&self) -> f32 {
        LIP * self.posed.length
    }

    /// How far a point is from the hollow of the mouth, relative to the length of the head.
    pub fn from_mouth(&self, p: Vec3) -> f32 {
        let Some(mouth) = self.mouth else {
            return f32::INFINITY;
        };
        let q = self.inside(p);
        mouth.hollow(q, self.map.height(mouth.shut(q)))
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
        let to = Mouth::turned(q, turn);
        self.posed.origin + self.posed.turn * to * self.posed.length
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
    pub(crate) fn melt(&self, flesh: f32, p: Vec3) -> f32 {
        self.melt_at(&self.posed, self.mouth, flesh, p)
    }

    /// The same with both at rest.
    pub(crate) fn melt_at_rest(&self, flesh: f32, p: Vec3) -> f32 {
        let open = self.rest_open;
        let mouth = self.mouth.map(|mouth| Mouth { open, ..mouth });
        self.melt_at(&self.rest, mouth, flesh, p)
    }

    fn melt_at(&self, place: &HeadPlace, mouth: Option<Mouth>, flesh: f32, p: Vec3) -> f32 {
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
        let mouth = mouth.filter(|_| !self.is_filled);
        mouth.map_or(melted, |mouth| {
            mouth.carve(melted / place.length, mouth.hollow(q, skin)) * place.length
        })
    }

    /// The most that its distance changes per unit travelled.
    pub fn slope(&self) -> f32 {
        self.mouth.map_or(self.map.slope, |mouth| {
            // Where the mouth gets higher, that goes by the distance to the skin.
            let slope = self.map.slope * mouth.stretch();
            slope.max(1.0 + 1.1 * RISE * slope)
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
