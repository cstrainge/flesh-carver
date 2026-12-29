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

use glam::Vec3;
use rayon::prelude::*;

use crate::{
    Clay, Field, PosedPlate, Scar, TaperedCapsule,
    clay::do_same,
    memo::{Digest, Key},
    skin::{Buckets, spread},
};

/// Points in the net at most, and the least between two of them, relative to the body.
const MOST: usize = 12_000;
const FINEST: f32 = 0.006;
/// How far the tightest skin spans, relative to how thick the limb is.
const SPAN: f32 = 1.0;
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
/// It is done when nothing goes further than this in a round, relative to the gaps.
const DONE: f32 = 2e-3;
/// How deep a bone is, relative to the limb, where half of what was sculpted on it still shows
/// in the flesh on top.
const FELT: f32 = 0.5;
/// How broadly skin goes over into what pushes it out, relative to the limb.
const BLEND: f32 = 0.25;
/// How far a bone has to stand out more than usual to count in full, relative to the limb.
const SHAPED: f32 = 0.03;
/// How far out bones can push the skin, relative to the limb.
const FURTHEST: f32 = 1.0;

/// How tight the skin of a creature is, and over what.
#[derive(Clone, Debug)]
pub(crate) struct Tight {
    /// From 0 for skin that stays as it was shaped, to 1.
    amount: f32,
    key: Key,
    /// What was sculpted on the bones.
    strokes: Vec<Vec<Scar>>,
}

/// Those of the strokes that change the shape of the bones now.
fn on_bones(strokes: &[Vec<Scar>]) -> Vec<Vec<Scar>> {
    let is_on = |scar: &Scar| scar.is_in_bone() && scar.dose() != 0.0;
    let strokes = strokes.iter().filter(|stroke| stroke.iter().any(is_on));
    strokes.cloned().collect()
}

impl Tight {
    /// `None` if the skin stays as it is. Of the strokes only those on bones count.
    pub fn new(amount: f32, body: &Field, strokes: &[Vec<Scar>]) -> Option<Self> {
        let skeleton = body.skeleton()?;
        let strokes = on_bones(strokes);
        if amount <= 0.0 && strokes.is_empty() && !skeleton.is_thick {
            return None;
        }
        let mut digest = Digest::new();
        digest.number(amount);
        for key in body.rest_keys() {
            digest.put(key);
        }
        for key in skeleton.bones.rest_keys() {
            digest.put(key);
        }
        digest.put(&skeleton.solid);
        for plate in body.plates() {
            digest.put(&plate.name);
            let turn = plate.turn.to_array().into_iter();
            for number in plate.origin.to_array().into_iter().chain(turn) {
                digest.number(number);
            }
            digest.number(plate.radius);
        }
        let key = digest.key();
        Some(Self {
            amount,
            key,
            strokes,
        })
    }

    /// The same over bones that have these strokes. `None` if nothing is left of it.
    pub fn over(&self, strokes: &[Vec<Scar>]) -> Option<Self> {
        let strokes = on_bones(strokes);
        (self.amount > 0.0 || !strokes.is_empty() || self.strokes.is_empty()).then(|| Self {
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

    /// Pulls the skin of this body tight.
    pub fn pull(&self, body: &Field) -> Snug {
        let mut bones = body.skeleton().map(|skeleton| skeleton.bones.clone());
        if let Some(bones) = bones.as_mut().filter(|_| !self.strokes.is_empty()) {
            let mut clay = Clay::new(bones.clone());
            clay.follow(bones, &self.strokes);
            bones.set_clay(Some(Arc::new(clay)));
        }
        let is_shaped = !self.strokes.is_empty() || body.skeleton().is_some_and(|all| all.is_thick);
        let is_tight = self.amount > 0.0;
        let mut net = Net::new(body, bones.as_ref(), is_shaped, is_tight);
        if is_tight {
            net.solve(self.amount);
        }
        Snug {
            bones: bones.filter(|_| is_shaped),
            ..net.finish()
        }
    }
}

/// Where tight skin is.
pub(crate) struct Snug {
    near: Buckets,
    /// The same points where they went.
    gone: Buckets,
    points: Vec<Place>,
    gap: f32,
    /// The bones, if they can push it out.
    bones: Option<Field>,
}

/// One point of it, on the skin as it was.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Place {
    pub at: Vec3,
    pub out: Vec3,
    /// How far out it went, or in below 0.
    pub height: f32,
    /// How far bones push it out, about. The net is too coarse to go by that.
    pub pushed: f32,
    /// How much of the skin it stands for.
    area: f32,
}

impl Snug {
    /// What is inside of the body that it is on, to lay it over the bones. `None` if those do
    /// not push it anywhere.
    pub fn inside<'a>(&'a self, body: &'a Field) -> Option<Inside<'a>> {
        let bones = self.bones.as_ref()?;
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

    /// How far out the skin went at a place on it, where `out` is the way out of it.
    pub fn height(&self, foot: Vec3, out: Vec3) -> f32 {
        let (mut sum, mut total) = (0.0, 0.0);
        self.near.around(foot, |i| {
            let point = &self.points[i];
            let away = point.at.distance_squared(foot) / (self.gap * self.gap);
            // Not from the next finger.
            let faces = point.out.dot(out).max(0.0);
            let share = near(away) * faces * point.area;
            sum += share * point.height;
            total += share;
        });
        if total > 0.0 { sum / total } else { 0.0 }
    }

    /// The same for a place near where the skin went, and how much there is to go by, from 0 to
    /// 1. Looking for the place it came from would make much of every unevenness on the way.
    pub fn height_there(&self, at: Vec3, out: Vec3) -> (f32, f32) {
        let (mut sum, mut total) = (0.0, 0.0);
        self.gone.around(at, |i| {
            let point = &self.points[i];
            let gone = point.at + point.out * point.height;
            let away = gone.distance_squared(at) / (self.gap * self.gap);
            let faces = point.out.dot(out).max(0.0);
            let share = near(away) * faces * point.area;
            sum += share * point.height;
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

/// How far around a place its height comes from, in gaps.
const REACH: f32 = 2.5;

/// How much a point counts that is so many gaps away, squared. It gets to zero where the points
/// around a place end.
fn near(away: f32) -> f32 {
    (1.0 - away / (REACH * REACH)).max(0.0).powi(4)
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
    fn new(body: &Field, bones: Option<&Field>, is_shaped: bool, is_tight: bool) -> Self {
        let mut gap = FINEST * body.rest_size();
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
                    if !is_tight {
                        // It does not go in anywhere, so nobody asks.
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
                    room: match is_tight {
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
            for (_, share) in around {
                *share /= total;
            }
            if total > 0.0 {
                points[i].away = away / total;
            }
        }
        let mut net = Self {
            points,
            around,
            gap,
            spots,
        };
        if !is_tight {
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
        for _ in 0..EVENED {
            let rooms = net.averaged(|point| point.room);
            for (point, room) in net.points.iter_mut().zip(rooms) {
                point.room = room;
            }
        }
        net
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
                // The mean of those around stands for how the skin bends between them.
                let pull = 4.0 * span * span / (point.away * self.gap * self.gap);
                let wanted = (span * span * point.bend + pull * mean) / (1.0 + pull);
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
        let points = net.points.iter().zip(&net.spots);
        let points: Vec<_> = points
            .map(|(point, at)| Place {
                at: *at,
                out: point.out,
                // Skin that got down to the bone goes by its shape already.
                height: point.lift * (1.0 - (point.depth / point.room.max(1e-6)).clamp(0.0, 1.0))
                    - point.depth,
                pushed: point.pushed,
                area: point.area,
            })
            .collect();
        let gone: Vec<Vec3> = points
            .iter()
            .map(|place| place.at + place.out * place.height)
            .collect();
        Snug {
            points,
            gone: Buckets::new(&gone, REACH * net.gap),
            near: Buckets::new(&net.spots, REACH * net.gap),
            gap: net.gap,
            bones: None,
        }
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

    /// How much the bone near a place was made to stand out, from 0 for not at all to 1.
    /// One that nobody touched stays inside, even where the flesh is flat and it is round.
    fn shaped(&self, bare: f32, bone: f32, radius: f32) -> f32 {
        if self.is_thick {
            return 1.0;
        }
        ((bare - bone) / (SHAPED * radius)).clamp(0.0, 1.0)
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
            if deep < 1e-3 * radius || self.shaped(bones.body_at_rest(p), bone, radius) == 0.0 {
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
        let share = self.shaped(bare, bone, radius);
        let blend = BLEND * radius;
        let skin = base - height;
        let bone = bone - SKIN * radius;
        let near = (blend - (skin - bone).abs()).max(0.0) / blend;
        // Rounded where one goes over into the other.
        let both = skin.min(bone) - 0.25 * near * near * blend;
        height + share * (skin - both).min(FURTHEST * radius)
    }

    /// How far in from a place on the skin there is something hard.
    fn room(&self, at: Vec3, out: Vec3, radius: f32) -> f32 {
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
            let all = all.chain(bones).chain(plates);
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
fn sculpted(bones: &Field, p: Vec3, bare: f32) -> f32 {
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
