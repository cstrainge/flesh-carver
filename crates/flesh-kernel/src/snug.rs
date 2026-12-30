//! Skin that wants to be as small as it can, and insides that push back.
//!
//! A net of points lies on the resting skin, and each can only go in or out. Tension pulls
//! every point to where its neighbors are, so that round places shrink and grooves are
//! spanned. The fat under it pushes back like a spring. Bones and muscles do not give at
//! all: skin that gets down to them stays there. Bones that were made to stand out further than
//! the flesh over them push the skin out, however loose it is.
//!
//! What comes out is a height for every place on the skin, which goes in the [`Clay`] below
//! all sculpting.
//!
//! [`Clay`]: crate::Clay

use std::sync::Arc;

use glam::{Vec2, Vec3};
use rayon::prelude::*;

use crate::{
    Clay, Field, Pad, PosedPlate, PosedSac, Scar, TaperedCapsule,
    clay::do_same,
    memo::{Digest, Key},
    pad::stamp,
    skin::{Buckets, spread},
};

/// Points in the net at most, and the least between two of them, relative to the body.
const MOST: usize = 24_000;
const FINEST: f32 = 0.0043;
/// How much further apart they are for a first guess.
const ROUGH: f32 = 3.0;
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
const RAGGED: usize = 24;
/// How often the skin is evened out at the end.
const EVENED: usize = 3;
/// How often painted fat is evened out before.
const BRUSHED: usize = 28;
/// How often how broad the shoulders of fat are is handed on to those around.
const SPREAD: usize = 32;
/// How often the ways that it faces are evened out.
const FACED: usize = 3;
/// How steeply fat rises at most.
const UPHILL: f32 = 1.0;
/// It is done when nothing goes further than this in a round, relative to the gaps.
const DONE: f32 = 2e-3;
/// How deep a bone is, relative to the limb, where half of what was sculpted on it still shows
/// in the flesh on top.
const FELT: f32 = 0.5;
/// How broadly skin goes over into what pushes it out, relative to the limb.
const BLEND: f32 = 0.25;
/// How far out bones can push the skin, relative to the limb.
const FURTHEST: f32 = 1.0;

/// How tight the skin of a creature is, and over what.
#[derive(Clone, Debug)]
pub(crate) struct Tight {
    /// From 0 for skin that stays as it was shaped, to 1.
    amount: f32,
    key: Key,
    /// What it goes over. The body in the clay can be an older one, with other things in it.
    lumps: Vec<PosedSac>,
    pads: Arc<[Pad]>,
    plates: Vec<PosedPlate>,
    skeleton: Option<Arc<Skeleton>>,
    /// What was sculpted on the bones.
    strokes: Vec<Vec<Scar>>,
}

/// Those of the strokes that change the shape of the bones now.
pub(crate) fn on_bones(strokes: &[Vec<Scar>]) -> Vec<Vec<Scar>> {
    let is_on = |scar: &Scar| scar.is_in_bone() && scar.dose() != 0.0;
    let strokes = strokes.iter().filter(|stroke| stroke.iter().any(is_on));
    strokes.cloned().collect()
}

impl Tight {
    /// `None` if the skin stays as it is. Of the strokes only those on bones count.
    pub fn new(amount: f32, body: &Field, strokes: &[Vec<Scar>]) -> Option<Self> {
        let strokes = on_bones(strokes);
        let skeleton = body.skeleton();
        let is_pushed = !strokes.is_empty() || skeleton.is_some_and(|skeleton| skeleton.is_thick);
        let is_padded = body.pads().iter().any(|pad| pad.kind.thick > 0.0);
        if amount <= 0.0 && !is_pushed && !is_padded && body.lumps().is_empty() {
            return None;
        }
        let mut digest = Digest::new();
        digest.number(amount);
        digest.put(stamp(body));
        if let Some(skeleton) = skeleton {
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
            strokes,
        })
    }

    /// The same over bones that have these strokes. `None` if nothing is left of it.
    pub fn over(&self, strokes: &[Vec<Scar>]) -> Option<Self> {
        let strokes = on_bones(strokes);
        let has_more = self.amount > 0.0 || self.is_held() || self.strokes.is_empty();
        (has_more || !strokes.is_empty()).then(|| Self {
            strokes,
            ..self.clone()
        })
    }

    pub fn is_like(&self, other: &Self) -> bool {
        let both = self.strokes.iter().zip(&other.strokes);
        self.key == other.key
            && self.strokes.len() == other.strokes.len()
            && both.into_iter().all(|(a, b)| do_same(a, b))
    }

    /// Whether something soft inside pushes the skin out, however loose that is.
    fn is_held(&self) -> bool {
        !self.lumps.is_empty() || self.pads.iter().any(|pad| pad.kind.thick > 0.0)
    }

    /// Pulls the skin of this body tight.
    pub fn pull(&self, body: &Field) -> Snug {
        let mut body = body.clone();
        body.set_lumps(self.lumps.clone());
        body.set_pads(self.pads.clone());
        body.set_plates(self.plates.clone());
        body.set_skeleton(self.skeleton.clone());
        let mut bones = body.skeleton().map(|skeleton| skeleton.bones.clone());
        if let Some(bones) = bones.as_mut().filter(|_| !self.strokes.is_empty()) {
            let mut clay = Clay::new(bones.clone());
            clay.follow(bones, &self.strokes);
            bones.set_clay(Some(Arc::new(clay)));
        }
        let is_shaped = !self.strokes.is_empty() || body.skeleton().is_some_and(|all| all.is_thick);
        let gives = self.amount > 0.0 || self.is_held();
        let mut net = Net::new(&body, bones.as_ref(), is_shaped, gives);
        if gives {
            net.solve(self.amount);
        }
        Snug {
            bones: bones.filter(|_| is_shaped).map(|bones| (body, bones)),
            ..net.finish()
        }
    }
}

/// Where tight skin is.
pub(crate) struct Snug {
    near: Buckets,
    /// The same points where they went: those about as far apart as before, and the others. Few
    /// get far apart, and with all in large cells, too many would be asked at every place.
    gone: [Buckets; 2],
    points: Vec<Place>,
    gap: f32,
    /// The body as it is now and its bones, if they can push it out.
    bones: Option<(Field, Field)>,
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
    /// How far bones push it out, about. The net is too coarse to go by that.
    pub pushed: f32,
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
    /// What is inside of the body, to lay it over the bones. `None` if those do
    /// not push it anywhere.
    pub fn inside(&self) -> Option<Inside<'_>> {
        let (body, bones) = self.bones.as_ref()?;
        let is_pushed = self.points.iter().any(|place| place.pushed > 0.0);
        is_pushed.then(|| Inside::new(body, Some(bones)))
    }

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
            // It can be off already before it goes anywhere: in the crease next to a limb the
            // point lies on flesh that melts a little less.
            point.level = match point.height == 0.0 {
                true => 0.0,
                false => away(point.gone()) - away(point.at),
            };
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

    /// How far out the skin went near a place that is `away` from where it was, and how much
    /// there is to go by, from 0 to 1. Looking for the place it came from would make much of
    /// every unevenness on the way.
    pub fn height_there(&self, at: Vec3, away: f32, out: Vec3) -> (f32, f32) {
        let (mut left, mut height, mut moved) = (0.0, 0.0, 0.0);
        let mut total = 0.0;
        let mut see = |i: usize| {
            let point = &self.points[i];
            let off = at - point.gone();
            let reach = self.gap * point.apart;
            let faces = point.out.dot(out).max(0.0);
            let share = near(off.length_squared() / (reach * reach)) * faces * point.area;
            left += share * off.dot(point.way);
            height += share * point.level;
            moved += share * point.level.abs();
            total += share;
        };
        self.gone.iter().for_each(|gone| gone.around(at, &mut see));
        if total <= 0.0 {
            return (0.0, 0.0);
        }
        // The planes are off by how much the skin curves between the points, also where it did
        // not move at all. Where it moved far, only they tell where it is.
        let far = (moved / total / (FAR * self.gap)).min(1.0);
        let far = far * far * (3.0 - 2.0 * far);
        let height = height / total;
        let height = height + (away - left / total - height) * far;
        let known = (total / KNOWN).min(1.0);
        (height, known * known * (3.0 - 2.0 * known))
    }
}

/// How much has to be around a place where the skin went to go by nothing else.
const KNOWN: f32 = 0.3;

/// How far skin has to move to go by where it went alone, in gaps.
const FAR: f32 = 0.5;

/// The furthest apart that points can get, relative to before, and still count as far.
const APART: f32 = 3.0;
/// Points that are no further apart than this count as close, relative to before.
const CLOSE: f32 = 1.25;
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
    // None may push the point away from itself.
    let weight = |j: u32| (1.0 - tilt.dot(to(j))).max(0.0);
    let total: f32 = around.iter().map(|(j, share)| share * weight(*j)).sum();
    // Between only two of them, or a row, there is no way to have the point in the middle.
    if total <= 1e-3 {
        return None;
    }
    for (j, share) in around.iter_mut() {
        *share *= weight(*j);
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
    /// How far bones push it out, and how far the flesh on them is lifted.
    pushed: f32,
    lift: f32,
    around: std::ops::Range<usize>,
    /// How much of the skin it stands for. Where there are more points, each has less.
    area: f32,
    /// How many gaps squared the ones around it are away, on average.
    away: f32,
    /// How far in it went.
    depth: f32,
}

impl Net {
    fn new(body: &Field, bones: Option<&Field>, is_shaped: bool, gives: bool) -> Self {
        let mut gap = FINEST * body.rest_size();
        // A rough count first, because one that is too fine takes long.
        let count = ROUGH * ROUGH * spread(body, ROUGH * gap).len() as f32;
        if count > MOST as f32 {
            gap *= (count / MOST as f32).sqrt();
        }
        let mut spots = spread(body, gap);
        while spots.len() > MOST {
            gap *= (spots.len() as f32 / MOST as f32).sqrt() * 1.05;
            spots = spread(body, gap);
        }
        let inside = Inside::new(body, bones);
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
                    if !gives {
                        // It does not go anywhere, so nobody asks.
                        return 0.0;
                    }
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
                    room: match gives {
                        true => inside.room(*at, out, radius),
                        false => 0.0,
                    },
                    lift: match is_shaped {
                        true => inside.lift(*at, radius),
                        false => 0.0,
                    },
                    pushed: match is_shaped {
                        true => inside.push(*at, out, radius),
                        false => 0.0,
                    },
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
        if !gives {
            return net;
        }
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
                // Skin that got down to the bone goes by its shape already.
                height: point.lift * (1.0 - (point.depth / point.room.max(1e-6)).clamp(0.0, 1.0))
                    - point.depth,
                pushed: point.pushed,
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
        let is_close: Vec<bool> = points.iter().map(|place| place.apart <= CLOSE).collect();
        Snug {
            points,
            gone: [
                Buckets::some(&gone, REACH * CLOSE * net.gap, |i| is_close[i]),
                Buckets::some(&gone, REACH * APART * net.gap, |i| !is_close[i]),
            ],
            near: Buckets::new(&net.spots, REACH * net.gap),
            gap: net.gap,
            bones: None,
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
    /// Whether a bone is about as thick as the flesh around it, or thicker.
    pub is_thick: bool,
}

/// What does not give when skin is pulled tight over it.
pub(crate) struct Inside<'a> {
    flesh: Vec<TaperedCapsule>,
    /// Muscles, and limbs that are solid.
    hard: Vec<Hard>,
    bones: Option<&'a Field>,
    is_thick: bool,
    /// The thickest that a limb is anywhere.
    thickest: f32,
    plates: &'a [PosedPlate],
    lumps: &'a [PosedSac],
}

impl<'a> Inside<'a> {
    fn new(body: &'a Field, bones: Option<&'a Field>) -> Self {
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
        let radii = flesh.iter().flat_map(|bone| bone.radii());
        Self {
            thickest: radii.fold(1e-4, f32::max),
            flesh,
            hard,
            bones,
            is_thick: skeleton.is_some_and(|skeleton| skeleton.is_thick),
            plates: body.plates(),
            lumps: body.lumps(),
        }
    }

    /// How thick the limb is that has its skin here. Where limbs meet it goes from one to the
    /// other bit by bit, or the skin would get a step there.
    pub fn thickness(&self, at: Vec3) -> f32 {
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

    /// How far the bones are away at rest, with what was sculpted on them.
    fn to_bones(&self, p: Vec3) -> f32 {
        self.bones.map_or(f32::INFINITY, |bones| {
            sculpted(bones, p, bones.body_at_rest(p))
        })
    }

    /// How far the bone near a place can push the skin: no further than it was made to stand out. One that nobody touched stays inside,
    /// even where the flesh is flat and it is round. What was sculpted on it comes out bit by
    /// bit from where it starts, or there would be a step.
    fn most(&self, bare: f32, bone: f32, radius: f32) -> f32 {
        let most = FURTHEST * radius;
        if self.is_thick {
            return most;
        }
        (bare - bone).clamp(0.0, most)
    }

    /// How far bones push the skin out here. Nothing else can, because muscles, plates and
    /// solid limbs have their own say in what the skin is like.
    fn push(&self, at: Vec3, out: Vec3, radius: f32) -> f32 {
        let Some(bones) = self.bones else {
            return 0.0;
        };
        let mut pushed = 0.0;
        for _ in 0..24 {
            let p = at + out * pushed;
            let bone = self.to_bones(p);
            let deep = (SKIN + BLEND) * radius - bone;
            if deep < 1e-3 * radius || self.most(bones.body_at_rest(p), bone, radius) == 0.0 {
                break;
            }
            pushed += deep;
            if pushed >= FURTHEST * radius {
                return FURTHEST * radius;
            }
        }
        pushed
    }

    /// How far the flesh is lifted by what was sculpted on the bone under it, or sinks where
    /// that was dug out. Thin flesh goes along, and a bone deep down is hardly seen.
    fn lift(&self, at: Vec3, radius: f32) -> f32 {
        let Some((bones, coat)) = self.bones.and_then(|bones| Some((bones, bones.coat()?))) else {
            return 0.0;
        };
        let foot = bones.settle_at_rest(at);
        let raised = coat.height(foot, 0.0);
        let deep = (at.distance(foot) - raised.max(0.0)).max(0.0) / (FELT * radius);
        raised / (1.0 + deep * deep)
    }

    /// How far the skin stands out at a point that is `base` away from the resting body, when
    /// it lies over the bones as well. Without them it stands out by `height`.
    /// `thick` is what [`thickness`](Self::thickness) says there.
    pub fn over_bones(&self, at: Vec3, base: f32, height: f32, thick: impl Fn() -> f32) -> f32 {
        let Some(bones) = self.bones else {
            return height;
        };
        let bare = bones.body_at_rest(at);
        let high = bones.coat().map_or(0.0, |coat| coat.clay().high());
        // No bone gets that far, whatever was sculpted on it.
        if bare - high > base - height + (SKIN + BLEND) * self.thickest {
            return height;
        }
        let radius = thick();
        if bare - high > base - height + (SKIN + BLEND) * radius {
            return height;
        }
        let bone = sculpted(bones, at, bare);
        let most = self.most(bare, bone, radius);
        let blend = BLEND * radius;
        let skin = base - height;
        let bone = bone - SKIN * radius;
        let near = (blend - (skin - bone).abs()).max(0.0) / blend;
        // Rounded where one goes over into the other.
        let both = skin.min(bone) - 0.25 * near * near * blend;
        height + (skin - both).min(most)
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
            let bones = std::iter::once(self.to_bones(p));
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

/// How far bones are away with what was sculpted on them, where they are `bare` away without.
///
/// Clay is only known up to some way off, and ending there would be a step that tears the
/// skin. Further out, that on the way to the bone counts.
pub(crate) fn sculpted(bones: &Field, p: Vec3, bare: f32) -> f32 {
    let Some(coat) = bones.coat() else {
        return bare;
    };
    let reach = 0.999 * coat.reach();
    if bare <= reach {
        return bones.coated(p, bare);
    }
    let foot = bones.settle_at_rest(p);
    bare - coat.height(foot + (p - foot) * (reach / bare), reach)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Armature, Bone, Joint, Sac};

    #[test]
    fn points_with_only_two_beside_them_keep_both() {
        let spots = [
            Vec3::ZERO,
            Vec3::new(1.0, 0.2, 0.0),
            Vec3::new(0.3, 1.0, 0.0),
        ];
        let mut around = [(1, 0.6), (2, 0.4)];
        assert!(balance(&mut around, &spots, spots[0], Vec3::Z).is_none());
        assert_eq!(around, [(1, 0.6), (2, 0.4)]);
    }

    /// Numbers that are none would fill the air around it.
    #[test]
    fn limbs_thinner_than_the_net_keep_their_skin() {
        let mut body = Armature::new("body", Joint::new(Vec3::ZERO, 0.5, 0.1));
        for i in 0..24 {
            let turn = i as f32 * 0.7;
            let way = Vec3::new(turn.cos(), 0.1 * (i % 5) as f32 - 0.2, turn.sin());
            let thick = 0.004 + 0.0007 * i as f32;
            let joint = Joint::new(way.normalize() * 4.0, thick, 0.002);
            body.grow(Armature::ROOT, format!("feeler{i}"), joint, Bone::default());
        }
        body.set_tight(0.5);
        let rest = body.compile().unwrap();
        let snug = Tight::new(0.5, &rest, &[]).unwrap().pull(&rest);
        assert!(snug.places().iter().all(|place| place.height.is_finite()));
    }

    #[test]
    fn skin_that_stays_is_level_beside_a_rib_too() {
        let joint = |y: f32| Joint::new(Vec3::Y * y, 0.125, 0.02);
        let mut body = Armature::new("pelvis", joint(0.0));
        let root = body.find("pelvis").unwrap();
        let belly = body.grow(root, "belly", joint(0.22), Bone::default());
        body.grow(belly, "chest", joint(0.5), Bone::default());
        let mut from = belly;
        for i in 0..6 {
            // Around the back, half sunk into it.
            let turn = 3.6 + 0.35 * i as f32;
            let at = Vec3::new(
                0.145 * turn.cos(),
                0.36 - 0.02 * i as f32,
                0.145 * turn.sin(),
            );
            let joint = Joint::new(at, 0.02, 0.01);
            from = body.grow(from, format!("rib.{i}"), joint, Bone::default());
        }
        // Something has to hold the skin out, or it is not looked at.
        body.add_sac(Sac {
            name: "guts".into(),
            home: "belly".into(),
            along: 0.2,
            at: Vec3::Z * 0.5,
            size: Vec3::splat(0.6),
            full: 1.0,
        });
        let body = body.compile().unwrap();
        let mut snug = Tight::new(0.0, &body, &[]).unwrap().pull(&body);
        let off = |place: &Place| body.bare_skin(place.at).abs();
        let most = snug.places().iter().map(off).fold(0.0, f32::max);
        assert!(most > 0.002, "{most}");
        snug.level(|p| body.bare_skin(p));
        for place in snug.places() {
            let less = place.level.abs() - 2.0 * place.height.abs();
            assert!(
                less < 1e-4,
                "{} for {} at {}",
                place.level,
                place.height,
                place.at
            );
        }
    }

    #[test]
    fn a_bone_comes_out_without_a_step() {
        let joint = |y: f32| Joint::new(Vec3::Y * y, 0.12, 0.02);
        let mut body = Armature::new("pelvis", joint(0.0));
        let root = body.find("pelvis").unwrap();
        body.grow(root, "chest", joint(0.5), Bone::default());
        // A rib right under the skin.
        let ends = [-0.08, 0.08].map(|x| Vec3::new(x, 0.25, 0.098));
        let from = body.grow(
            root,
            "rib.0",
            Joint::new(ends[0], 0.02, 0.01),
            Bone::default(),
        );
        let to = body.grow(
            from,
            "rib.1",
            Joint::new(ends[1], 0.02, 0.01),
            Bone::default(),
        );
        for joint in [from, to] {
            body.set_core(joint, Some(0.7));
        }
        let rest = body.compile().unwrap();
        let bones = body.compile_bones(&Default::default(), &rest);
        let mut scar = Scar::sculpting(crate::Brush::Clay, 0.02, 1.0);
        let at = bones.raycast(Vec3::new(0.0, 0.25, 1.0), -Vec3::Z).unwrap();
        for _ in 0..6 {
            scar.extend(Clay::new(bones.clone()).bind(at));
        }
        let strokes = [vec![scar.put_in_bone(true)]];
        let snug = Tight::new(0.0, &rest, &strokes).unwrap().pull(&rest);
        let inside = snug.inside().unwrap();
        let step = 2.5e-4;
        let heights = (0..400).map(|i| {
            let at = rest.settle_at_rest(Vec3::new((i - 200) as f32 * step, 0.25, 0.12));
            inside.over_bones(at, 0.0, 0.0, || inside.thickness(at))
        });
        let heights: Vec<f32> = heights.collect();
        let most = heights.iter().copied().fold(0.0, f32::max);
        assert!(most > 0.003, "it shows: {most}");
        let steep = heights.windows(2).map(|two| (two[1] - two[0]).abs() / step);
        let steep = steep.fold(0.0, f32::max);
        assert!(steep < 1.3, "{steep}");
    }
}
