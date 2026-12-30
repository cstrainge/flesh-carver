//! Skin and the fat under it, which hang, ripple and slide as the body moves.
//!
//! The skin is a net of points laid over the resting body. Each is held by a spring to
//! the place where the bones would have it, firmly straight in and out and loosely along
//! the skin, and by threads to the points around it. So a shove runs through the flesh as
//! a wave, and skin that is pulled tight in one place is drawn in from around it.
//!
//! The shape that was sculpted is how the flesh hangs at rest. It only sags by how much
//! further it is turned from there.
//!
//! The body itself does not change. The skin is measured where it came from, see
//! [`Drift`].

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use glam::{Mat3, Vec3};
use rayon::prelude::*;

use crate::{
    Armature, ArmatureError, Coords, Field, Joint,
    memo::{Digest, Key},
    scar,
};

const GRAVITY: Vec3 = Vec3::new(0.0, -9.81, 0.0);
/// Points in the net at most.
const MOST: usize = 4000;
/// Between two points at least, relative to the size of the body.
const FINEST: f32 = 0.012;
/// How far flesh turned upside down hangs out of its shape, relative to the thickness of
/// the thickest limb, for the firmest flesh that gives at all and for the loosest. How fast it swings
/// follows from that, so big bellies are slow and small ones quick, as they should be.
const SAG: [f32; 2] = [0.01, 0.5];
/// How much of the swinging dies out per swing.
const DAMPING: [f32; 2] = [0.4, 0.09];
/// How much harder it is to press the skin in or pull it off than to slide it.
const FIRM_INWARD: f32 = 2.0;
/// How far a dent reaches, relative to the thickness of the limb.
const REACH: [f32; 2] = [0.35, 0.55];
/// How strongly the skin keeps its own size, relative to the threads.
const TAUT: f32 = 0.5;
/// The furthest the skin gets from where it belongs, relative to the limb.
const FARTHEST: f32 = 0.6;
/// Longest step in seconds, and how often the net is evened out in each.
const STEP: f32 = 1.0 / 120.0;
const ROUNDS: usize = 5;
/// Steps in one go at most. After a longer pause it loses the rest.
const MOST_STEPS: usize = 12;
/// What swings less than this far is still, relative to the thickness of the limb.
const STILL: f32 = 5e-3;
/// How long it has to be that slow, in seconds.
const CALM: f32 = 0.4;
/// How much more a limp joint lets the flesh move than one of ordinary tone, and how much
/// less a firm one. Then the same for plump flesh and for bony flesh.
const LIMP: f32 = 0.5;
const PLUMP: f32 = 0.5;
/// Cells along the longest side of a [`Drift`].
const CELLS: usize = 48;
/// The most that the skin is allowed to bunch up. At 1 it would fold over itself.
const STEEPEST: f32 = 0.7;
/// How often it is evened out at most where it bunches up more.
const EVENED: usize = 8;
/// How deep a slap goes, relative to the thickness of the loosest flesh.
const SLAP: f32 = 0.5;

/// The skin of one creature, from frame to frame.
#[derive(Clone, Debug)]
pub struct Skin {
    points: Vec<Point>,
    /// The points that each is tied to, one after the other. See [`Point::threads`].
    threads: Vec<Thread>,
    gap: f32,
    /// Parts of the body that the points refer to.
    bones: Vec<Arc<str>>,
    /// Stands for the body that it was made for.
    key: Key,
    is_moving: bool,
    /// How long it has hardly moved, in seconds.
    slow_for: f32,
}

#[derive(Clone, Debug)]
struct Point {
    /// The bones that hold it, where on them, and how much.
    held: Vec<(usize, Coords, f32)>,
    normal: Vec3,
    /// Thickness of the limb here.
    radius: f32,
    /// The same relative to the thickest there is. Twice as thick flesh of the same kind
    /// hangs four times as far, so bellies wobble and wrists hardly do.
    bulk: f32,
    /// How much looser than the rest of the creature the flesh is here, and how loose that
    /// makes it, from 0 to 1.
    give: f32,
    loose: f32,
    /// How much of the flesh here is painted fat, and how loose that is.
    fat: [f32; 2],
    threads: std::ops::Range<usize>,
    /// Where the bones have it, and how they turned it. `None` before the first frame.
    home: Option<(Vec3, Mat3)>,
    /// How far it is from there, how fast it goes, and what pulls at it.
    away: Vec3,
    speed: Vec3,
    pull: Vec3,
}

#[derive(Clone, Copy, Debug)]
struct Thread {
    to: usize,
    /// From one to the other at rest.
    rest: Vec3,
    /// How hard it pulls, the same at both ends. Otherwise the skin would shake itself up.
    pull: f32,
}

impl Point {
    fn between(&self, [firm, limp]: [f32; 2]) -> f32 {
        firm + (limp - firm) * self.loose
    }

    /// How hard it is to slide it along the body.
    fn slide(&self) -> f32 {
        GRAVITY.length() / (self.between(SAG) * self.radius * self.bulk)
    }

    /// How hard the threads from here would pull, for a net with this gap.
    fn thread(&self, gap: f32) -> f32 {
        let reach = self.between(REACH) * self.radius / gap;
        // As if each point had six around it, however the net came out.
        self.slide() * reach * reach * 6.0 / self.threads.len().max(1) as f32
    }
}

impl Skin {
    /// Lays the skin over a creature. `jiggle` is how loose all of its flesh is, from 0 for
    /// solid meat to 1 for a waterbed. Fat and soft joints add to that, bony and firm ones
    /// take away.
    pub fn new(armature: &Armature, jiggle: f32) -> Result<Self, ArmatureError> {
        let body = armature.compile()?;
        let size = body.rest_size();
        let mut gap = FINEST * size;
        let mut spots = spread(&body, gap);
        while spots.len() > MOST {
            gap *= (spots.len() as f32 / MOST as f32).sqrt() * 1.05;
            spots = spread(&body, gap);
        }
        let bones: Vec<Arc<str>> = body.parts().iter().map(|part| part.name.clone()).collect();
        let index = |name: &str| bones.iter().position(|bone| **bone == *name);
        let mut points = Vec::with_capacity(spots.len());
        for spot in &spots {
            let anchors = scar::bind(&body, *spot);
            let held = anchors
                .iter()
                .filter_map(|anchor| Some((index(&anchor.bone)?, anchor.coords, anchor.weight)));
            let held: Vec<_> = held.collect();
            let (mut radius, mut give) = (0.0, 0.0);
            for (bone, coords, weight) in &held {
                let part = &body.parts()[*bone];
                let [r0, r1] = part.rest.radii();
                radius += weight * (r0 + (r1 - r0) * coords.t.clamp(0.0, 1.0));
                give += weight
                    * armature.find(&part.name).map_or(1.0, |joint| {
                        let joint = armature.joint_at_rest(joint);
                        let limp = 1.0 - joint.tone / Joint::TONE;
                        1.0 + LIMP * limp + PLUMP * joint.fat
                    });
            }
            let give = (give + PLUMP * armature.fat()).max(0.0);
            let normal = body.normal_at_rest(*spot);
            let mut fat = [0.0; 2];
            let limb = radius.max(1e-4);
            for pad in body.pads().iter() {
                let share = pad.share(*spot, normal);
                let [known, loose] = fat;
                let all = share + known * (1.0 - share);
                if all > 0.0 {
                    let loose = (share * pad.kind.loose + (all - share) * loose) / all;
                    fat = [all, loose];
                }
                // Thicker flesh swings further.
                radius += pad.height(*spot, normal, limb);
            }
            points.push(Point {
                held,
                normal,
                radius: radius.max(1e-4),
                bulk: 1.0,
                give,
                loose: 0.0,
                fat,
                threads: 0..0,
                home: None,
                away: Vec3::ZERO,
                speed: Vec3::ZERO,
                pull: Vec3::ZERO,
            });
        }
        let thickest = points.iter().map(|point| point.radius).fold(0.0, f32::max);
        for point in &mut points {
            point.bulk = point.radius / thickest;
        }
        let mut threads = Vec::new();
        let near = Buckets::new(&spots, 1.8 * gap);
        for i in 0..points.len() {
            let from = threads.len();
            near.around(spots[i], |j| {
                let rest = spots[j] - spots[i];
                // Not across a gap between two fingers.
                let is_one = points[i].normal.dot(points[j].normal) > -0.2
                    && shares_bone(&points[i], &points[j]);
                if j != i && rest.length() < 1.8 * gap && is_one {
                    threads.push(Thread {
                        to: j,
                        rest,
                        pull: 0.0,
                    });
                }
            });
            points[i].threads = from..threads.len();
        }
        let mut skin = Self {
            points,
            threads,
            gap,
            bones,
            key: key(armature, &body),
            is_moving: false,
            slow_for: CALM,
        };
        skin.set_jiggle(jiggle);
        Ok(skin)
    }

    /// Makes all of it looser or firmer.
    pub fn set_jiggle(&mut self, jiggle: f32) {
        for point in &mut self.points {
            let all = (jiggle.clamp(0.0, 1.0) * point.give).min(1.0);
            let [share, loose] = point.fat;
            point.loose = all + (loose - all) * share;
        }
        let pulls: Vec<f32> = self.points.iter().map(|p| p.thread(self.gap)).collect();
        for (i, point) in self.points.iter().enumerate() {
            for thread in &mut self.threads[point.threads.clone()] {
                thread.pull = 0.5 * (pulls[i] + pulls[thread.to]);
            }
        }
    }

    /// Whether it was made for this creature, however that is posed now in `body`.
    pub fn fits(&self, armature: &Armature, body: &Field) -> bool {
        self.key == key(armature, body)
    }

    /// How many points there are in the net.
    pub fn len(&self) -> usize {
        self.points.len()
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// Lets the skin follow the body for so many seconds. `body` is where the bones are
    /// now. Returns whether anything still moves.
    pub fn advance(&mut self, body: &Field, seconds: f32) -> bool {
        let homes = self.homes(body);
        let is_first = self.points.iter().any(|point| point.home.is_none());
        if is_first {
            for (point, home) in self.points.iter_mut().zip(&homes) {
                point.home = Some(*home);
            }
        }
        let before: Vec<Vec3> = self.points.iter().map(|p| p.home.unwrap().0).collect();
        let steps = ((seconds / STEP).ceil() as usize).clamp(1, MOST_STEPS);
        let step = (seconds / steps as f32).min(STEP);
        if step <= 0.0 {
            return self.is_moving;
        }
        // The turn is as it is at the end. It changes little in one frame.
        for (point, home) in self.points.iter_mut().zip(&homes) {
            point.home = Some(*home);
        }
        let forces = self.forces(&homes);
        for i in 0..steps {
            let [from, to] = [i, i + 1].map(|i| i as f32 / steps as f32);
            let moved = |j: usize| (homes[j].0 - before[j]) * (to - from);
            self.step(&forces, moved, step);
        }
        // At the far end of a swing it is slow too, but not for long.
        let is_slow =
            self.points.iter().zip(&forces).all(|(point, force)| {
                point.speed.length() < STILL * point.radius * force.slide.sqrt()
            });
        self.slow_for = if is_slow {
            self.slow_for + seconds
        } else {
            0.0
        };
        self.is_moving = self.slow_for < CALM;
        if !self.is_moving {
            for point in &mut self.points {
                point.speed = Vec3::ZERO;
                if point.away.length() < STILL * point.radius {
                    point.away = Vec3::ZERO;
                }
            }
        }
        self.is_moving
    }

    /// Gives all of it a slap, to see how loose it is.
    pub fn slap(&mut self) {
        for point in &mut self.points {
            let deep = SLAP * point.loose * point.bulk * point.radius;
            point.speed -= Vec3::Y * deep * point.slide().sqrt();
        }
        self.slow_for = 0.0;
        self.is_moving = true;
    }

    /// Forgets where the body was, so that the skin does not notice when it is somewhere else
    /// next time. It hangs as before.
    pub fn pause(&mut self) {
        for point in &mut self.points {
            point.home = None;
            (point.speed, point.pull) = (Vec3::ZERO, Vec3::ZERO);
        }
        self.is_moving = false;
        self.slow_for = CALM;
    }

    /// Puts all of it back where the bones have it.
    pub fn stop(&mut self) {
        for point in &mut self.points {
            point.home = None;
            (point.away, point.speed, point.pull) = (Vec3::ZERO, Vec3::ZERO, Vec3::ZERO);
        }
        self.is_moving = false;
        self.slow_for = CALM;
    }

    fn homes(&self, body: &Field) -> Vec<(Vec3, Mat3)> {
        let parts = body.parts();
        // Usually nothing has been added, and they are where they were.
        let find = self.bones.iter().enumerate().map(|(i, name)| {
            let is_same = parts.get(i).is_some_and(|part| part.name == *name);
            is_same
                .then_some(i)
                .or_else(|| parts.iter().position(|part| part.name == *name))
        });
        let places: Vec<Option<usize>> = find.collect();
        let turns: Vec<Mat3> = parts
            .iter()
            .map(|part| {
                let [rest, posed] = [&part.rest, &part.posed].map(|bone| {
                    let [side, along, front] = bone.frame();
                    Mat3::from_cols(side, along, front)
                });
                posed * rest.transpose()
            })
            .collect();
        let homes = self.points.iter().map(|point| {
            let (mut at, mut turn, mut total) = (Vec3::ZERO, Mat3::ZERO, 0.0);
            for (bone, coords, weight) in &point.held {
                if let Some(part) = places[*bone] {
                    at += parts[part].posed.point(*coords) * *weight;
                    turn += turns[part] * *weight;
                    total += weight;
                }
            }
            (at / total.max(1e-9), turn * (1.0 / total.max(1e-9)))
        });
        homes.collect()
    }

    /// What holds each point, which stays the same for the whole frame.
    fn forces(&self, homes: &[(Vec3, Mat3)]) -> Vec<Forces> {
        let points = self.points.iter().zip(homes);
        let forces = points.map(|(point, (home, turn))| {
            let slide = point.slide();
            let mut threads = 0.0;
            let mut taut = Vec3::ZERO;
            for thread in &self.threads[point.threads.clone()] {
                let (other, other_turn) = homes[thread.to];
                let wanted = (*turn + other_turn) * 0.5 * thread.rest;
                taut += ((other - home) - wanted) * thread.pull;
                threads += thread.pull;
            }
            Forces {
                normal: (*turn * point.normal).normalize_or(Vec3::Y),
                slide,
                inward: slide * FIRM_INWARD,
                threads,
                damping: 2.0 * point.between(DAMPING) * slide.sqrt(),
                constant: GRAVITY - *turn * GRAVITY + taut * TAUT,
                give: point.loose > 1e-3,
            }
        });
        forces.collect()
    }

    /// One step of the trapezoid rule, which neither blows up nor swallows the swing.
    fn step(&mut self, forces: &[Forces], moved: impl Fn(usize) -> Vec3, step: f32) {
        let old: Vec<Vec3> = self.points.iter().map(|point| point.away).collect();
        let known: Vec<(Vec3, Mat3)> = forces
            .iter()
            .enumerate()
            .map(|(i, force)| {
                let point = &self.points[i];
                let left = old[i] - moved(i);
                let speed = moved(i) / step;
                let inertia = 4.0 / (step * step);
                let known = left * inertia
                    + point.speed * (4.0 / step)
                    + point.pull
                    + force.constant
                    + (left * (2.0 / step) + point.speed + speed) * force.damping;
                let all = inertia + 2.0 * force.damping / step + force.slide + force.threads;
                // The same along the skin in every direction, and more across it.
                let across = force.inward - force.slide;
                let normal = force.normal;
                let outer =
                    Mat3::from_cols(normal * normal.x, normal * normal.y, normal * normal.z);
                let share = across / (all + across);
                (known, (Mat3::IDENTITY - outer * share) * (1.0 / all))
            })
            .collect();
        for _ in 0..ROUNDS {
            for i in 0..self.points.len() {
                if !forces[i].give {
                    self.points[i].away = Vec3::ZERO;
                    continue;
                }
                let threads = &self.threads[self.points[i].threads.clone()];
                let around = threads
                    .iter()
                    .map(|thread| self.points[thread.to].away * thread.pull);
                self.points[i].away = known[i].1 * (known[i].0 + around.sum::<Vec3>());
            }
        }
        let aways: Vec<Vec3> = self.points.iter().map(|point| point.away).collect();
        for (i, point) in self.points.iter_mut().enumerate() {
            let force = &forces[i];
            if !force.give {
                (point.speed, point.pull) = (Vec3::ZERO, Vec3::ZERO);
                continue;
            }
            let gone = point.away - old[i] + moved(i);
            point.speed = gone * (2.0 / step) - point.speed;
            let away = point.away;
            let threads = &self.threads[point.threads.clone()];
            let around = threads
                .iter()
                .map(|thread| (aways[thread.to] - away) * thread.pull);
            let across = force.normal * away.dot(force.normal) * (force.inward - force.slide);
            point.pull = force.constant + around.sum::<Vec3>()
                - away * force.slide
                - across
                - (point.speed - moved(i) / step) * force.damping;
        }
    }

    /// How far the skin has come from where the bones have it, for a [`Field`] to wear.
    /// `None` if all of it is in its place.
    pub fn drift(&self) -> Option<Drift> {
        let points = self.points.iter();
        let away = points.filter_map(|point| Some((point, point.home?.0, point.away)));
        self.shown(away)
    }

    /// How far each point is from where the bones have it, to [show](Self::drift_of) that
    /// again later.
    pub fn away(&self) -> Arc<[Vec3]> {
        self.points.iter().map(|point| point.away).collect()
    }

    /// The same as [`drift`](Self::drift) for a body in some pose, whose skin is so far from
    /// where the bones have it.
    pub fn drift_of(&self, body: &Field, away: &[Vec3]) -> Option<Drift> {
        let homes = self.homes(body).into_iter();
        let all = self.points.iter().zip(homes).zip(away);
        self.shown(all.map(|((point, (home, _)), away)| (point, home, *away)))
    }

    /// How far a drift of this skin takes the flesh around the middle of some bones, on the
    /// whole. Each of `lumps` is the bones between two joints, in a row.
    pub(crate) fn lumps_in(&self, body: &Field, drift: &Drift, lumps: &[Vec<&str>]) -> Vec<Vec3> {
        let mut sums = vec![(Vec3::ZERO, 0.0); lumps.len()];
        let homes = self.homes(body);
        for (point, (home, _)) in self.points.iter().zip(homes) {
            for (bone, coords, held) in &point.held {
                let name = &*self.bones[*bone];
                for (parts, sum) in lumps.iter().zip(&mut sums) {
                    let Some(i) = parts.iter().position(|part| *part == name) else {
                        continue;
                    };
                    let along = (i as f32 + coords.t.clamp(0.0, 1.0)) / parts.len() as f32;
                    let weight = held * 4.0 * along * (1.0 - along);
                    // The skin that belongs here is where the drift has taken it.
                    let there = home + drift.at(home);
                    sum.0 += weight * drift.at(there);
                    sum.1 += weight;
                }
            }
        }
        let sums = sums.into_iter();
        sums.map(|(sum, total)| sum / total.max(1e-9)).collect()
    }

    fn shown<'a>(&self, points: impl Iterator<Item = (&'a Point, Vec3, Vec3)>) -> Option<Drift> {
        let shown = points.map(|(point, home, away)| {
            // It gives less and less the further it is stretched.
            let most = FARTHEST * point.radius;
            let away = away / (1.0 + away.length() / most);
            (home + away, away)
        });
        let shown: Vec<(Vec3, Vec3)> = shown.collect();
        let least = 1e-4 * self.gap;
        if !shown.iter().any(|(_, away)| away.length() > least) {
            return None;
        }
        Some(Drift::new(&shown, self.gap))
    }
}

#[derive(Clone, Copy, Debug)]
struct Forces {
    normal: Vec3,
    slide: f32,
    inward: f32,
    /// All threads together.
    threads: f32,
    damping: f32,
    /// What pulls wherever the point is.
    constant: Vec3,
    give: bool,
}

/// Stands for all that the net of a creature goes by.
fn key(armature: &Armature, body: &Field) -> Key {
    let mut digest = Digest::new();
    digest.number(armature.fat());
    for part in body.parts() {
        digest.put(&part.name);
        part.rest.digest(&mut digest);
        if let Some(joint) = armature.find(&part.name) {
            let joint = armature.joint_at_rest(joint);
            digest.numbers([joint.tone, joint.fat]);
        }
    }
    for pad in body.pads().iter() {
        pad.digest(&mut digest);
        digest.number(pad.kind.loose);
    }
    for head in body.heads() {
        head.digest_at_rest(&mut digest);
    }
    digest.key()
}

fn shares_bone(a: &Point, b: &Point) -> bool {
    let bones = |point: &Point| {
        point
            .held
            .iter()
            .map(|(bone, ..)| *bone)
            .collect::<Vec<_>>()
    };
    let others = bones(b);
    bones(a).iter().any(|bone| others.contains(bone))
}

/// Points all over the resting skin, about `gap` from each other.
pub(crate) fn spread(body: &Field, gap: f32) -> Vec<Vec3> {
    let (center, radius) = body.bounding_sphere();
    let side = 0.8 * gap;
    let count = (radius / side).ceil() as i32;
    let near = body.parts().par_iter().map(|part| {
        // Only around the flesh there is. Most of the box is empty.
        let (middle, reach) = part.rest.bounding_sphere();
        let low = ((middle - reach - center) / side).floor();
        let high = ((middle + reach - center) / side).ceil();
        let range = |i: usize| (low[i] as i32).max(-count)..=(high[i] as i32).min(count);
        let mut near = Vec::new();
        for z in range(2) {
            for y in range(1) {
                let mut x = *range(0).start();
                while x <= *range(0).end() {
                    let from = center + Vec3::new(x as f32, y as f32, z as f32) * side;
                    let away = part.rest.distance(from).value.abs() / side;
                    if away <= 1.0 {
                        near.push(([x, y, z], from));
                    }
                    // Nothing is nearer than that, with some to spare.
                    x += (0.7 * (away - 1.0)).max(1.0) as i32;
                }
            }
        }
        near
    });
    let near: Vec<_> = near.collect();
    // Where limbs overlap, once is enough.
    let mut seen = HashSet::new();
    let nodes = near.into_iter().flatten();
    let nodes = nodes.filter_map(|(node, from)| seen.insert(node).then_some(from));
    let nodes: Vec<_> = nodes.collect();
    let settled: Vec<_> = nodes
        .par_iter()
        .map(|from| {
            // Most of those in here are deep inside of another limb.
            if body.body_at_rest(*from).abs() > 3.0 * side {
                return None;
            }
            let p = body.settle_at_rest(*from);
            let is_there =
                p.distance(*from) <= 2.0 * side && body.body_at_rest(p).abs() <= 0.05 * gap;
            is_there.then_some(p)
        })
        .collect();
    let mut spots: Vec<Vec3> = Vec::new();
    let mut taken: HashMap<[i32; 3], Vec<usize>> = HashMap::new();
    let cell = |p: Vec3| (p / gap).floor().to_array().map(|v| v as i32);
    for p in settled.into_iter().flatten() {
        let [i, j, k] = cell(p);
        let near = (-1..=1)
            .flat_map(|a| (-1..=1).flat_map(move |b| (-1..=1).map(move |c| [i + a, j + b, k + c])));
        let mut near = near.filter_map(|at| taken.get(&at)).flatten();
        if near.any(|other| spots[*other].distance(p) < 0.8 * gap) {
            continue;
        }
        taken.entry([i, j, k]).or_default().push(spots.len());
        spots.push(p);
    }
    spots
}

/// Points sorted into cells, to find those around a place.
pub(crate) struct Buckets {
    side: f32,
    cells: HashMap<[i32; 3], Vec<usize>>,
}

impl Buckets {
    pub fn new(spots: &[Vec3], side: f32) -> Self {
        Self::some(spots, side, |_| true)
    }

    /// Only those points that `is_in` says.
    pub fn some(spots: &[Vec3], side: f32, is_in: impl Fn(usize) -> bool) -> Self {
        let mut cells: HashMap<_, Vec<usize>> = HashMap::new();
        for (i, p) in spots.iter().enumerate().filter(|(i, _)| is_in(*i)) {
            cells.entry(Self::cell(*p, side)).or_default().push(i);
        }
        Self { side, cells }
    }

    fn cell(p: Vec3, side: f32) -> [i32; 3] {
        (p / side).floor().to_array().map(|v| v as i32)
    }

    pub fn around(&self, p: Vec3, mut see: impl FnMut(usize)) {
        let [x, y, z] = Self::cell(p, self.side);
        for a in -1..=1 {
            for b in -1..=1 {
                for c in -1..=1 {
                    let cell = self.cells.get(&[x + a, y + b, z + c]);
                    cell.into_iter().flatten().for_each(|i| see(*i));
                }
            }
        }
    }
}

/// Turns sums into averages, and carries them on to where there is no skin. If they stopped
/// there, the skin would seem to bunch up on its way out.
fn fill(corners: &mut [Vec3], weights: &[f32], counts: [usize; 3]) {
    let [nx, ny, nz] = counts;
    let halves = counts.map(|n| n / 2 + 1);
    let [hx, hy, hz] = halves;
    let share = |weight: f32| weight.min(1.0);
    let is_last = counts.iter().all(|n| *n <= 3);
    let mut coarse = vec![Vec3::ZERO; hx * hy * hz];
    let mut coarse_weights = vec![0.0f32; coarse.len()];
    for z in 0..nz {
        for y in 0..ny {
            for x in 0..nx {
                let i = x + nx * (y + ny * z);
                if weights[i] > 0.0 {
                    let to = x.div_ceil(2) + hx * (y.div_ceil(2) + hy * z.div_ceil(2));
                    coarse[to] += corners[i] * (share(weights[i]) / weights[i]);
                    coarse_weights[to] += share(weights[i]);
                }
            }
        }
    }
    if is_last {
        let sum: Vec3 = coarse.iter().sum();
        coarse.fill(sum / coarse_weights.iter().sum::<f32>().max(1e-9));
    } else {
        fill(&mut coarse, &coarse_weights, halves);
    }
    // A corner of the coarse grid stands for two of the fine one, the first of them odd.
    let place = |x: usize, most: usize| {
        let at = (0.5 * x as f32 + 0.25).min(most as f32 - 1.0);
        let from = (at as usize).min(most.saturating_sub(2));
        (from, at - from as f32)
    };
    for z in 0..nz {
        let (k, w) = place(z, hz);
        for y in 0..ny {
            let (j, v) = place(y, hy);
            for x in 0..nx {
                let i = x + nx * (y + ny * z);
                let own = share(weights[i]);
                let average = corners[i] / weights[i].max(1e-9);
                corners[i] = if own < 1.0 {
                    let (from, u) = place(x, hx);
                    let at = from + hx * (j + hy * k);
                    let row = |i: usize| coarse[i].lerp(coarse[i + 1], u);
                    let sheet = |i: usize| row(i).lerp(row(i + hx), v);
                    sheet(at).lerp(sheet(at + hx * hy), w).lerp(average, own)
                } else {
                    average
                };
            }
        }
    }
}

/// How far the skin has moved, on a grid around the creature as it is posed.
///
/// The skin at a point is the skin that came from `p - at(p)`.
#[derive(Clone, Debug)]
pub struct Drift {
    low: Vec3,
    side: f32,
    counts: [usize; 3],
    /// One for each corner of the grid, x first.
    corners: Vec<Vec3>,
    slope: f32,
    most: f32,
}

impl Drift {
    fn new(shown: &[(Vec3, Vec3)], gap: f32) -> Self {
        let low = shown.iter().fold(Vec3::INFINITY, |low, (p, _)| low.min(*p));
        let high = shown
            .iter()
            .fold(Vec3::NEG_INFINITY, |high, (p, _)| high.max(*p));
        let longest = (high - low).max_element();
        // At least as coarse as the net, or it would have holes.
        let side = (longest / (CELLS - 5) as f32).max(gap);
        let reach = 2.0 * side;
        let low = low - reach;
        let counts = ((high - low + reach) / side).ceil().to_array();
        let counts = counts.map(|n| n as usize + 1);
        let [nx, ny, nz] = counts;
        let mut corners = vec![Vec3::ZERO; nx * ny * nz];
        let mut weights = vec![0.0f32; corners.len()];
        for (p, away) in shown {
            let at = (*p - low) / side;
            let from = (at - reach / side).ceil().max(Vec3::ZERO);
            let to = (at + reach / side).floor();
            for z in from.z as usize..=(to.z as usize).min(nz - 1) {
                for y in from.y as usize..=(to.y as usize).min(ny - 1) {
                    for x in from.x as usize..=(to.x as usize).min(nx - 1) {
                        let off = Vec3::new(x as f32, y as f32, z as f32) - at;
                        let near = 1.0 - off.length_squared() * (side / reach).powi(2);
                        if near > 0.0 {
                            let weight = near * near;
                            let i = x + nx * (y + ny * z);
                            corners[i] += *away * weight;
                            weights[i] += weight;
                        }
                    }
                }
            }
        }
        fill(&mut corners, &weights, counts);
        let mut drift = Self {
            low,
            side,
            counts,
            corners,
            slope: 0.0,
            most: 0.0,
        };
        drift.measure();
        if drift.slope > STEEPEST {
            let mut rounds = 0;
            while drift.even_out() && rounds < EVENED {
                rounds += 1;
            }
            drift.measure();
        }
        if drift.slope > STEEPEST {
            let less = STEEPEST / drift.slope;
            drift.corners.iter_mut().for_each(|corner| *corner *= less);
            drift.measure();
        }
        drift
    }

    /// Draws neighbors that are too far apart together, and leaves the rest alone. Returns
    /// whether there were any.
    fn even_out(&mut self) -> bool {
        let [nx, ny, nz] = self.counts;
        let most = 0.9 * STEEPEST * self.side / 3.0f32.sqrt();
        let mut is_uneven = false;
        for (axis, next) in [1, nx, nx * ny].into_iter().enumerate() {
            for i in 0..self.corners.len() - next {
                let at = [i % nx, i / nx % ny, i / (nx * ny)][axis];
                if at + 1 == [nx, ny, nz][axis] {
                    continue;
                }
                let apart = self.corners[i + next] - self.corners[i];
                // Most of the grid is empty.
                if apart.length_squared() > most * most {
                    is_uneven = true;
                    let length = apart.length();
                    let more = apart * (0.5 * (1.0 - most / length));
                    self.corners[i] += more;
                    self.corners[i + next] -= more;
                }
            }
        }
        is_uneven
    }

    fn measure(&mut self) {
        // Between corners each way changes at most like the steepest edge that goes that way.
        let [nx, ny, _] = self.counts;
        let ways = [1, nx, nx * ny].map(|next| {
            let edges = self.corners.windows(next + 1);
            let edges = edges.map(|edge| (edge[next] - edge[0]).length_squared());
            edges.fold(0.0, f32::max)
        });
        self.slope = ways.iter().sum::<f32>().sqrt() / self.side;
        let away = self.corners.iter().map(|corner| corner.length());
        self.most = away.fold(0.0, f32::max);
    }

    /// How far the skin near `p` has moved. This goes smoothly by the three corners nearest
    /// each way. Straight lines between corners would show as facets.
    pub fn at(&self, p: Vec3) -> Vec3 {
        let [nx, ny, nz] = self.counts;
        let last = Vec3::new(nx as f32, ny as f32, nz as f32) - 1.5;
        // Beyond the grid it goes on as at the rim.
        let at = ((p - self.low) / self.side).clamp(Vec3::splat(0.5), last - 1e-3);
        let middle = (at + 0.5).floor();
        let t = at - middle;
        let weights = [
            0.5 * (0.5 - t) * (0.5 - t),
            0.75 - t * t,
            0.5 * (0.5 + t) * (0.5 + t),
        ];
        let first = middle - 1.0;
        let first = first.x as usize + nx * (first.y as usize + ny * first.z as usize);
        let mut sum = Vec3::ZERO;
        for (z, back) in weights.iter().enumerate() {
            for (y, up) in weights.iter().enumerate() {
                let row = first + nx * (y + ny * z);
                let across = weights.iter().zip(&self.corners[row..]);
                let across: Vec3 = across.map(|(side, corner)| side.x * corner).sum();
                sum += across * (up.y * back.z);
            }
        }
        sum
    }

    /// Where skin has gone that the bones have at `p`.
    pub fn carried(&self, p: Vec3) -> Vec3 {
        // The way back is known, and it is never steep enough to fold.
        (0..12).fold(p, |there, _| p + self.at(there))
    }

    /// The most that it changes per unit travelled.
    pub fn slope(&self) -> f32 {
        self.slope
    }

    /// The furthest that any skin has moved.
    pub fn most(&self) -> f32 {
        self.most
    }

    /// The first corner of the grid, its cells' side, and how many corners there are.
    pub fn grid(&self) -> (Vec3, f32, [usize; 3]) {
        (self.low, self.side, self.counts)
    }

    pub fn corners(&self) -> &[Vec3] {
        &self.corners
    }
}
