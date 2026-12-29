//! Skin that wants to be as small as it can, and insides that push back.
//!
//! A net of points lies on the resting skin, and each can only go in or out. Tension pulls
//! every point to where its neighbors are, so that round places shrink and grooves are
//! spanned. The fat under it pushes back like a spring. Bones and muscles do not give at
//! all: skin that gets down to them stays there.
//!
//! What comes out is a height for every place on the skin, which goes in the [`Clay`] below
//! all sculpting.
//!
//! [`Clay`]: crate::Clay

use std::sync::Arc;

use glam::{Vec2, Vec3};
use rayon::prelude::*;

use crate::{
    Field, Lump, Pad, PosedPlate, TaperedCapsule,
    memo::{Digest, Key},
    pad::stamp,
    skin::{Buckets, spread},
};

/// Points in the net at most, and the least between two of them, relative to the body.
const MOST: usize = 12_000;
const FINEST: f32 = 0.006;
/// How far the tightest skin spans, relative to how thick the limb is.
const SPAN: f32 = 1.0;
/// How far skin spans around something that holds it out, even if it is not tight.
const DRAPE: f32 = 0.3;
/// How broadly painted fat goes over into the skin around it, relative to how thick it is.
const SHOULDER: f32 = 0.6;
/// How thick a bone is in the flesh around it if nobody knows, and how much of a muscle does
/// not give.
const CORE: f32 = 0.4;
const LEAN: f32 = 0.92;
/// How thick the skin itself is, relative to the limb.
const SKIN: f32 = 0.05;
/// How broadly hard things melt together under it, relative to the limb.
const MELT: f32 = 0.2;
/// The deepest that it sinks where there is nothing below, relative to the limb.
const DEEPEST: f32 = 0.85;
/// How far it can go in where it bends, relative to how round it is there. Beyond the middle of
/// the bend it would come out on the other side.
const ROUND: f32 = 0.45;
/// The sharpest bend that counts, one over so many times the thickness of the limb.
const SHARPEST: f32 = 0.35;
/// How far too far each round goes, which gets there sooner.
const EAGER: f32 = 1.7;
const ROUNDS: usize = 400;
/// How often what the skin goes by is evened out before.
const RAGGED: usize = 12;
/// How often the skin is evened out at the end.
const EVENED: usize = 3;
/// How often painted fat is evened out before.
const BRUSHED: usize = 14;
/// How often how broad the shoulders of fat are is handed on to those around.
const SPREAD: usize = 16;
/// How often the ways that it faces are evened out.
const FACED: usize = 3;
/// How steeply fat rises at most.
const UPHILL: f32 = 1.0;
/// It is done when nothing goes further than this in a round, relative to the gaps.
const DONE: f32 = 2e-3;

/// How tight the skin of a creature is, and over what.
#[derive(Clone, Debug)]
pub(crate) struct Tight {
    /// From 0 for skin that stays as it was shaped, to 1.
    amount: f32,
    key: Key,
    /// What it goes over. The body in the clay can be an older one, with other things in it.
    lumps: Vec<Lump>,
    pads: Arc<[Pad]>,
    plates: Vec<PosedPlate>,
    skeleton: Option<Arc<Skeleton>>,
}

impl Tight {
    /// `None` if the skin stays as it is.
    pub fn new(amount: f32, body: &Field) -> Option<Self> {
        let is_padded = body.pads().iter().any(|pad| pad.kind.thick > 0.0);
        if amount <= 0.0 && body.lumps().is_empty() && !is_padded {
            return None;
        }
        let mut digest = Digest::new();
        digest.number(amount);
        digest.put(stamp(body));
        if let Some(skeleton) = body.skeleton() {
            for key in skeleton.bones.rest_keys() {
                digest.put(key);
            }
            digest.put(&skeleton.solid);
        }
        for plate in body.plates() {
            digest.put(&plate.name);
            let turn = plate.turn.to_array().into_iter();
            for number in plate.origin.to_array().into_iter().chain(turn) {
                digest.number(number);
            }
            digest.number(plate.radius);
        }
        for lump in body.lumps() {
            digest.numbers(lump.center.to_array());
            digest.numbers(lump.turn.to_array());
            digest.numbers(lump.size.to_array());
        }
        for pad in body.pads().iter() {
            pad.digest(&mut digest);
        }
        let key = digest.key();
        Some(Self {
            amount,
            key,
            lumps: body.lumps().to_vec(),
            pads: body.pads().clone(),
            plates: body.plates().to_vec(),
            skeleton: body.skeleton().cloned(),
        })
    }

    pub fn is_like(&self, other: &Self) -> bool {
        self.key == other.key
    }

    /// Pulls the skin of this body tight.
    pub fn pull(&self, body: &Field) -> Snug {
        let mut body = body.clone();
        body.set_lumps(self.lumps.clone());
        body.set_pads(self.pads.clone());
        body.set_plates(self.plates.clone());
        body.set_skeleton(self.skeleton.clone());
        let mut net = Net::new(&body);
        net.solve(self.amount);
        net.finish()
    }
}

/// Where tight skin is.
pub(crate) struct Snug {
    near: Buckets,
    /// The same points where they went.
    gone: Buckets,
    points: Vec<Place>,
    gap: f32,
}

/// One point of it, on the skin as it was.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Place {
    pub at: Vec3,
    pub out: Vec3,
    /// How far out it went, or in below 0.
    pub height: f32,
    /// How far the body says that place is from it. On a flat limb that is not the same.
    level: f32,
    /// How much of the skin it stands for.
    area: f32,
    /// The way out of the skin where it went, and how much further apart it got there.
    way: Vec3,
    apart: f32,
}

impl Place {
    /// Where it went.
    pub fn gone(&self) -> Vec3 {
        self.at + self.out * self.height
    }

    /// How far around it its skin reaches, in gaps.
    pub fn apart(&self) -> f32 {
        self.apart
    }
}

impl Snug {
    pub fn places(&self) -> &[Place] {
        &self.points
    }

    /// How far apart the points are.
    pub fn gap(&self) -> f32 {
        self.gap
    }

    /// Goes by how far a body says that places are from it.
    pub fn level(&mut self, away: impl Fn(Vec3) -> f32 + Sync) {
        self.points.par_iter_mut().for_each(|point| {
            point.level = away(point.at + point.out * point.height);
        });
    }

    /// How far out the skin went at a place on it, where `out` is the way out of it.
    pub fn height(&self, foot: Vec3, out: Vec3) -> f32 {
        let (mut sum, mut total) = (0.0, 0.0);
        self.near.around(foot, |i| {
            let point = &self.points[i];
            let away = point.at.distance_squared(foot) / (self.gap * self.gap);
            // Not from the next finger.
            let faces = point.out.dot(out).max(0.0);
            let share = near(away) * faces * point.area;
            sum += share * point.level;
            total += share;
        });
        if total > 0.0 { sum / total } else { 0.0 }
    }

    /// How far a place is from where the skin went, and how much there is to go by, from 0 to 1.
    /// Looking for the place it came from would make much of every unevenness on the way.
    pub fn away_from(&self, at: Vec3, out: Vec3) -> (f32, f32) {
        let (mut sum, mut total) = (0.0, 0.0);
        self.gone.around(at, |i| {
            let point = &self.points[i];
            let off = at - point.gone();
            let reach = self.gap * point.apart;
            let faces = point.out.dot(out).max(0.0);
            let share = near(off.length_squared() / (reach * reach)) * faces * point.area;
            sum += share * off.dot(point.way);
            total += share;
        });
        if total <= 0.0 {
            return (0.0, 0.0);
        }
        let known = (total / KNOWN).min(1.0);
        (sum / total, known * known * (3.0 - 2.0 * known))
    }
}

/// How much has to be around a place where the skin went to go by nothing else.
const KNOWN: f32 = 0.3;

/// The furthest apart that points can get, relative to before, and still count as far.
const APART: f32 = 3.0;
/// How far around a place its height comes from, in gaps.
const REACH: f32 = 2.5;

/// How much a point counts that is so many gaps away, squared. It gets to zero where the points
/// around a place end.
fn near(away: f32) -> f32 {
    (1.0 - away / (REACH * REACH)).max(0.0).powi(4)
}

/// Makes the points around one count so that their middle is where it is. If there are more on
/// one side, or closer ones, an even slope would otherwise turn into steps. Returns how far they
/// are away then on average, squared, or `None` if they are all on one side.
fn balance(around: &mut [(u32, f32)], spots: &[Vec3], at: Vec3, out: Vec3) -> Option<f32> {
    let (side, ahead) = out.any_orthonormal_pair();
    let to = |j: u32| {
        let to = spots[j as usize] - at;
        Vec2::new(to.dot(side), to.dot(ahead))
    };
    let (mut middle, mut spread) = (Vec2::ZERO, [0.0; 3]);
    for (j, share) in around.iter() {
        let to = to(*j);
        middle += *share * to;
        spread[0] += share * to.x * to.x;
        spread[1] += share * to.x * to.y;
        spread[2] += share * to.y * to.y;
    }
    let [xx, xy, yy] = spread;
    let det = xx * yy - xy * xy;
    if det <= 1e-3 * (xx + yy) * (xx + yy) {
        return None;
    }
    let tilt = Vec2::new(yy * middle.x - xy * middle.y, xx * middle.y - xy * middle.x) / det;
    let mut total = 0.0;
    for (j, share) in around.iter_mut() {
        // None may push the point away from itself.
        *share *= (1.0 - tilt.dot(to(*j))).max(0.0);
        total += *share;
    }
    let mut away = 0.0;
    for (j, share) in around.iter_mut() {
        *share /= total;
        away += *share * spots[*j as usize].distance_squared(at);
    }
    Some(away)
}

struct Net {
    points: Vec<Point>,
    /// Those around each point, one after the other, and how much each counts there. Together
    /// that is 1.
    around: Vec<(u32, f32)>,
    gap: f32,
    spots: Vec<Vec3>,
}

struct Point {
    out: Vec3,
    /// Thickness of the limb.
    radius: f32,
    /// How much the skin bends here, both ways together.
    bend: f32,
    /// How far in it can go before there is something hard, and before it turns inside out.
    room: f32,
    deepest: f32,
    /// How far out painted fat would hold it, and how far that evens out along the skin.
    padded: f32,
    shoulder: f32,
    /// How much of that lumps add or take.
    lumpy: f32,
    around: std::ops::Range<usize>,
    /// How much of the skin it stands for. Where there are more points, each has less.
    area: f32,
    /// How many gaps squared the ones around it are away, on average.
    away: f32,
    /// How far in it went.
    depth: f32,
}

impl Net {
    fn new(body: &Field) -> Self {
        let mut gap = FINEST * body.rest_size();
        let mut spots = spread(body, gap);
        while spots.len() > MOST {
            gap *= (spots.len() as f32 / MOST as f32).sqrt() * 1.05;
            spots = spread(body, gap);
        }
        let inside = Inside::new(body);
        let mut points: Vec<Point> = spots
            .par_iter()
            .map(|at| {
                let out = body.normal_at_rest(*at);
                let radius = inside.thickness(*at);
                let step = 0.7 * gap;
                let (side, ahead) = out.any_orthonormal_pair();
                let middle = 2.0 * body.body_at_rest(*at);
                // How much it bends four ways along the skin.
                let bends = [side, ahead, side + ahead, side - ahead].map(|way| {
                    let way = way.normalize() * step;
                    let ends = body.body_at_rest(*at + way) + body.body_at_rest(*at - way);
                    (ends - middle) / (step * step)
                });
                let bend = bends.iter().sum::<f32>() / 2.0;
                let sharpest = bends.into_iter().fold(0.0, f32::max);
                let most = 1.0 / (SHARPEST * radius);
                let deepest = ROUND / sharpest.max(ROUND / (DEEPEST * radius));
                Point {
                    out,
                    radius,
                    bend: bend.clamp(-most, most),
                    room: inside.room(*at, out, radius),
                    deepest,
                    padded: body
                        .pads()
                        .iter()
                        .map(|pad| pad.height(*at, out, radius))
                        .sum(),
                    shoulder: 0.0,
                    lumpy: body
                        .pads()
                        .iter()
                        .map(|pad| pad.lump(*at, out, radius))
                        .sum(),
                    around: 0..0,
                    area: 1.0,
                    away: 1.0,
                    depth: 0.0,
                }
            })
            .collect();
        let buckets = Buckets::new(&spots, REACH * gap);
        let mut around = Vec::new();
        for (i, at) in spots.iter().enumerate() {
            let from = around.len();
            let mut density = 1.0;
            buckets.around(*at, |j| {
                let share = near(spots[j].distance_squared(*at) / (gap * gap));
                if j != i && share > 0.0 && points[i].out.dot(points[j].out) > 0.0 {
                    density += share;
                    around.push((j as u32, share));
                }
            });
            points[i].around = from..around.len();
            points[i].area = 1.0 / density;
        }
        for (i, at) in spots.iter().enumerate() {
            let around = &mut around[points[i].around.clone()];
            let (mut total, mut away) = (0.0, 0.0);
            for (j, share) in around.iter_mut() {
                *share *= points[*j as usize].area;
                total += *share;
                away += *share * spots[*j as usize].distance_squared(*at) / (gap * gap);
            }
            for (_, share) in around.iter_mut() {
                *share /= total;
            }
            if total > 0.0 {
                points[i].away = away / total;
                if let Some(away) = balance(around, &spots, *at, points[i].out) {
                    points[i].away = away / (gap * gap);
                }
            }
        }
        let mut net = Self {
            points,
            around,
            gap,
            spots,
        };
        // Where limbs melt together, the bend is a little ragged.
        for _ in 0..RAGGED {
            let bends = net.averaged(|point| point.bend);
            let deepest = net.averaged(|point| point.deepest);
            let both = bends.into_iter().zip(deepest);
            for (point, (bend, deepest)) in net.points.iter_mut().zip(both) {
                (point.bend, point.deepest) = (bend, deepest);
            }
        }
        for point in &mut net.points {
            point.room = point.room.min(point.deepest);
        }
        // Fat has no edge, and a small patch of it gets less thick than a big one. Around it the
        // skin rises too.
        if net.points.iter().any(|point| point.padded > 0.0) {
            // Nor does it show where one touch of the brush ended.
            for _ in 0..BRUSHED {
                let padded = net.averaged(|point| point.padded);
                for (point, padded) in net.points.iter_mut().zip(padded) {
                    point.padded = padded;
                }
            }
            net.flatten_pads();
        }
        for point in &mut net.points {
            point.shoulder = SHOULDER * point.padded;
        }
        let thickest = net.points.iter().map(|point| point.shoulder);
        if thickest.fold(0.0, f32::max) > 0.0 {
            for _ in 0..SPREAD {
                let shoulders = net.averaged(|point| point.shoulder);
                for (point, shoulder) in net.points.iter_mut().zip(shoulders) {
                    point.shoulder = point.shoulder.max(shoulder);
                }
            }
        }
        for _ in 0..EVENED {
            let rooms = net.averaged(|point| point.room);
            for (point, room) in net.points.iter_mut().zip(rooms) {
                point.room = room;
            }
        }
        net
    }

    /// Keeps painted fat from rising too steeply, which a net this coarse could not follow. So a
    /// small patch of it stays low.
    fn flatten_pads(&mut self) {
        for _ in 0..ROUNDS {
            let mut has_changed = false;
            for i in 0..self.points.len() {
                let around = &self.around[self.points[i].around.clone()];
                let most = around.iter().map(|(j, _)| {
                    let j = *j as usize;
                    self.points[j].padded + UPHILL * self.spots[i].distance(self.spots[j])
                });
                let most = most.fold(f32::INFINITY, f32::min);
                if self.points[i].padded > most + 1e-3 * self.gap {
                    self.points[i].padded = most;
                    has_changed = true;
                }
            }
            if !has_changed {
                break;
            }
        }
    }

    /// Something about each point together with the same about those around it.
    fn averaged(&self, of: impl Fn(&Point) -> f32) -> Vec<f32> {
        let points = self.points.iter().map(|point| {
            let around = &self.around[point.around.clone()];
            if around.is_empty() {
                return of(point);
            }
            let mean: f32 = around
                .iter()
                .map(|(j, share)| of(&self.points[*j as usize]) * share)
                .sum();
            0.25 * of(point) + 0.75 * mean
        });
        points.collect()
    }

    fn solve(&mut self, amount: f32) {
        let is_held = self.points.iter().any(|point| point.room < 0.0);
        for round in 0..ROUNDS {
            let mut most = 0.0f32;
            for i in 0..self.points.len() {
                let point = &self.points[i];
                let around = &self.around[point.around.clone()];
                let mean: f32 = around
                    .iter()
                    .map(|(j, share)| self.points[*j as usize].depth * share)
                    .sum();
                let span = amount * SPAN * point.radius;
                // Even skin that is not tight lies over an edge in a curve.
                let least = if is_held { DRAPE * point.radius } else { 0.0 };
                let drape = span.max(least).max(point.shoulder);
                // The mean of those around stands for how the skin bends between them.
                let pull = 4.0 * drape * drape / (point.away * self.gap * self.gap);
                let wanted = (span * span * point.bend - point.padded + pull * mean) / (1.0 + pull);
                let depth = (point.depth + EAGER * (wanted - point.depth)).min(point.room);
                most = most.max((depth - point.depth).abs());
                self.points[i].depth = depth;
            }
            if most < DONE * self.gap && round > 0 {
                break;
            }
        }
    }

    fn finish(self) -> Snug {
        // Skin has a thickness, so it does not turn a corner sharply where it comes to lie on
        // something hard.
        let mut net = self;
        for _ in 0..EVENED {
            let depths = net.averaged(|point| point.depth);
            for (point, depth) in net.points.iter_mut().zip(depths) {
                point.depth = depth;
            }
        }
        for point in &mut net.points {
            point.depth -= point.lumpy;
        }
        let points = net.points.iter().zip(&net.spots);
        let points: Vec<_> = points
            .map(|(point, at)| Place {
                at: *at,
                out: point.out,
                height: -point.depth,
                level: -point.depth,
                area: point.area,
                way: point.out,
                apart: 1.0,
            })
            .collect();
        let gone: Vec<Vec3> = points.iter().map(Place::gone).collect();
        let faces: Vec<_> = (0..points.len())
            .into_par_iter()
            .map(|i| net.faces(i, &gone))
            .collect();
        // On a steep slope a few points say little about which way the skin faces.
        let mut ways: Vec<Vec3> = faces.iter().map(|(way, _)| *way).collect();
        for _ in 0..FACED {
            ways = (0..ways.len())
                .map(|i| {
                    let around = &net.around[net.points[i].around.clone()];
                    let mean: Vec3 = around.iter().map(|(j, s)| ways[*j as usize] * *s).sum();
                    (0.25 * ways[i] + 0.75 * mean).normalize_or(ways[i])
                })
                .collect();
        }
        let faces = ways
            .into_iter()
            .zip(faces.into_iter().map(|(_, apart)| apart));
        let mut points = points;
        for (place, (way, apart)) in points.iter_mut().zip(faces) {
            (place.way, place.apart) = (way, apart);
        }
        Snug {
            points,
            gone: Buckets::new(&gone, REACH * APART * net.gap),
            near: Buckets::new(&net.spots, REACH * net.gap),
            gap: net.gap,
        }
    }
}

impl Net {
    /// The way out of the skin at a point after all of them went somewhere, and how much further
    /// from its neighbors it got.
    fn faces(&self, i: usize, gone: &[Vec3]) -> (Vec3, f32) {
        let point = &self.points[i];
        let (side, ahead) = point.out.any_orthonormal_pair();
        // How the skin rises along the two, as the plane that lies best between the neighbors.
        let (mut aa, mut ab, mut bb, mut ac, mut bc) = (0.0, 0.0, 0.0, 0.0, 0.0);
        let mut far = 0.0;
        for (j, share) in &self.around[point.around.clone()] {
            let to = gone[*j as usize] - gone[i];
            let (a, b, c) = (to.dot(side), to.dot(ahead), to.dot(point.out));
            aa += share * a * a;
            ab += share * a * b;
            bb += share * b * b;
            ac += share * a * c;
            bc += share * b * c;
            far += share * to.length_squared();
        }
        let det = aa * bb - ab * ab;
        if det <= 1e-3 * (aa + bb) * (aa + bb) {
            return (point.out, 1.0);
        }
        let up = [(ac * bb - bc * ab) / det, (bc * aa - ac * ab) / det];
        let way = (point.out - side * up[0] - ahead * up[1]).normalize();
        let apart = (far / (point.away * self.gap * self.gap)).sqrt();
        // Where skin is stretched, what is uneven about it is stretched too.
        (way, (1.0 + 1.6 * (apart - 1.0)).clamp(1.0, APART))
    }
}

/// The hard things inside of a creature at rest.
#[derive(Clone, Debug)]
pub(crate) struct Skeleton {
    /// Its [bones](crate::Armature::compile_bones).
    pub bones: Field,
    /// Limbs that are hard all the way through, like a claw.
    pub solid: Vec<Arc<str>>,
}

/// What does not give when skin is pulled tight over it.
struct Inside<'a> {
    flesh: Vec<TaperedCapsule>,
    /// Muscles, and limbs that are solid.
    hard: Vec<Hard>,
    bones: Option<&'a Field>,
    plates: &'a [PosedPlate],
    lumps: &'a [Lump],
}

impl<'a> Inside<'a> {
    fn new(body: &'a Field) -> Self {
        let skeleton = body.skeleton();
        let mut hard = Vec::new();
        let mut flesh = Vec::new();
        for part in body.parts() {
            let is_solid = skeleton.is_some_and(|skeleton| skeleton.solid.contains(&part.name));
            let share = match (part.is_muscle, is_solid, skeleton) {
                (true, ..) => Some(LEAN),
                (false, true, _) => Some(1.0),
                // Poles, where nobody knows better.
                (false, false, None) => Some(CORE),
                (false, false, Some(_)) => None,
            };
            if let Some(share) = share {
                hard.push(Hard {
                    start: part.rest.start(),
                    end: part.rest.end(),
                    radii: part.rest.radii().map(|radius| share * radius),
                });
            }
            if !part.is_muscle {
                flesh.push(part.rest.clone());
            }
        }
        Self {
            flesh,
            hard,
            bones: skeleton.map(|skeleton| &skeleton.bones),
            plates: body.plates(),
            lumps: body.lumps(),
        }
    }

    /// How thick the limb is that has its skin here. Where limbs meet it goes from one to the
    /// other bit by bit, or the skin would get a step there.
    fn thickness(&self, at: Vec3) -> f32 {
        let (mut sum, mut total) = (0.0, 0.0);
        for bone in &self.flesh {
            let along = bone.end() - bone.start();
            let t = (at - bone.start()).dot(along) / along.length_squared().max(1e-12);
            let [from, to] = bone.radii();
            let radius = (from + (to - from) * t.clamp(0.0, 1.0)).max(1e-4);
            let away = bone.distance(at).value.abs() / radius;
            let share = 1.0 / (0.1 + away).powi(4);
            sum += share * radius;
            total += share;
        }
        if total > 0.0 { sum / total } else { 1e-3 }
    }

    /// How far in from a place on the skin there is something that holds it. Below 0 the skin
    /// is held further out than it was.
    fn room(&self, at: Vec3, out: Vec3, radius: f32) -> f32 {
        let lumps = self.lumps.iter().map(|lump| lump.way_out(at, out));
        let held = lumps.fold(0.0, f32::max);
        if held > 0.0 {
            return -held;
        }
        let most = DEEPEST * radius;
        let melt = MELT * radius;
        // Nothing else can be reached from here.
        let reach = most + SKIN * radius + 8.0 * melt;
        let hard: Vec<_> = self
            .hard
            .iter()
            .filter(|hard| hard.distance(at) < reach)
            .collect();
        let plates = self.plates.iter();
        let plates: Vec<_> = plates
            .filter(|plate| at.distance(plate.center) < plate.reach() + reach)
            .collect();
        // Skin spans what lies close together, so that it does not show one by one.
        let distance = |p: Vec3| {
            let bones = self.bones.iter().map(|bones| bones.body_at_rest(p));
            let plates = plates.iter().map(|plate| plate.distance(p));
            let all = hard.iter().map(|hard| hard.distance(p));
            let lumps = self.lumps.iter().map(|lump| lump.distance(p));
            let all = all.chain(bones).chain(plates).chain(lumps);
            let nearest = all.clone().fold(f32::INFINITY, f32::min);
            let sum: f32 = all.map(|away| ((nearest - away) / melt).exp()).sum();
            nearest - melt * sum.max(1.0).ln()
        };
        let mut gone = 0.0;
        for _ in 0..24 {
            let left = distance(at - out * gone) - SKIN * radius;
            if left < 1e-3 * radius {
                break;
            }
            // Thicker at one end than at the other, it can be nearer than it seems.
            gone += 0.9 * left;
            if gone >= most {
                return most;
            }
        }
        gone
    }
}

/// A line with how thick it is at both ends.
struct Hard {
    start: Vec3,
    end: Vec3,
    radii: [f32; 2],
}

impl Hard {
    fn distance(&self, p: Vec3) -> f32 {
        let along = self.end - self.start;
        let t = (p - self.start).dot(along) / along.length_squared().max(1e-12);
        let t = t.clamp(0.0, 1.0);
        let [from, to] = self.radii;
        p.distance(self.start + along * t) - (from + (to - from) * t)
    }
}
