//! How heavy each part of a creature is, and what that does to its moves.
//!
//! The flesh is weighed as it is: bone, muscle and fat, and whatever was sculpted onto it. From
//! that follows where the weight sits in any pose. In a move, weight that nothing carries has
//! to fall, and what stands has to have its feet under its weight or it tips over. [`Lean`]
//! says how far the body would have to be somewhere else for that. It never changes a move by
//! itself.

use glam::{Quat, Vec2, Vec3};
use rayon::prelude::*;

use crate::{Armature, Distance, Field, Floor, JointId, Move, Pose, Stance, moves::stands_on};

/// How heavy bone with its marrow, muscle and fat are, in kilograms per cubic meter.
const BONE: f32 = 1350.0;
const MUSCLE: f32 = 1060.0;
const FAT: f32 = 920.0;
/// How deep fat goes under the skin as a share of how thick the flesh is there, for the
/// boniest creature, one as it was shaped, and the plumpest.
const PADDING: [f32; 3] = [0.03, 0.12, 0.35];
/// How many of the smallest cells fit along the creature, as a power of two.
const DEPTH: u32 = 6;
/// Things fall this much faster every second, in meters per second.
const GRAVITY: f32 = 9.81;
/// How far around a loop, or past the ends of a move, balance still matters, in frames.
const AROUND: usize = 90;
/// How often to look again where the weight is while the body leans.
const STEPS: usize = 3;
/// How far the body has to be off to be worth a word, relative to its size.
const OFF: f32 = 0.02;

/// What hangs on the bone that leads to a joint.
#[derive(Clone, Copy, Debug, Default)]
struct Lump {
    mass: f32,
    /// How far along the bone its middle is, from 0 to 1.
    along: f32,
    /// How far from there, as the bone lies at rest.
    aside: Vec3,
}

/// The weight of a creature, bone by bone.
#[derive(Clone, Debug, Default)]
pub struct Heft {
    /// For each joint, the bone that leads there. The first is for the root itself.
    lumps: Vec<Lump>,
}

impl Heft {
    /// Weighs a creature that has this flesh at rest.
    pub fn new(armature: &Armature, flesh: &Field) -> Self {
        let rest = Pose::default();
        let bones = armature.compile_bones(&rest, flesh);
        let places: Vec<Vec3> = armature
            .joints(&rest)
            .into_iter()
            .map(|(_, at)| at)
            .collect();
        let limbs: Vec<Limb> = (0..places.len())
            .map(|index| {
                let joint = JointId(index);
                let parent = armature.parent_of(joint).map_or(index, |parent| parent.0);
                let radius = |i: usize| armature.joint_at_rest(JointId(i)).radius;
                Limb {
                    ends: [places[parent], places[index]],
                    radii: [radius(parent), radius(index)],
                }
            })
            .collect();
        let fat = armature.fat();
        let more = if fat < 0.0 { PADDING[0] } else { PADDING[2] };
        let scale = Scale {
            flesh,
            bones: &bones,
            padding: PADDING[1] + (more - PADDING[1]) * fat.abs(),
            limbs: &limbs,
        };
        let (low, high) = flesh.bounding_box();
        let half = 0.5 * (high - low).max_element();
        let middle = 0.5 * (low + high);
        let none = || vec![(0.0, Vec3::ZERO); limbs.len()];
        let add = |mut a: Vec<(f32, Vec3)>, b: Vec<(f32, Vec3)>| {
            for (a, b) in a.iter_mut().zip(b) {
                *a = (a.0 + b.0, a.1 + b.1);
            }
            a
        };
        let quarter = 0.25 * half;
        let sums = (0..64)
            .into_par_iter()
            .map(|i| {
                let step = [i % 4, i / 4 % 4, i / 16].map(|n| (2 * n) as f32 - 3.0);
                let mut sums = none();
                scale.weigh(
                    middle + Vec3::from(step) * quarter,
                    quarter,
                    DEPTH - 2,
                    &mut sums,
                );
                sums
            })
            .reduce(none, add);
        let lumps = sums.into_iter().zip(&limbs).map(|((mass, moment), limb)| {
            if mass <= 0.0 {
                return Lump::default();
            }
            let middle = moment / mass;
            let along = limb.along(middle);
            let aside = middle - limb.ends[0].lerp(limb.ends[1], along);
            Lump { mass, along, aside }
        });
        Self {
            lumps: lumps.collect(),
        }
    }

    /// How heavy the whole creature is, in kilograms.
    pub fn mass(&self) -> f32 {
        self.lumps.iter().map(|lump| lump.mass).sum()
    }

    /// How heavy the bone that leads to a joint is, with everything on it, in kilograms.
    pub fn mass_of(&self, joint: JointId) -> f32 {
        self.lumps.get(joint.0).map_or(0.0, |lump| lump.mass)
    }

    /// Where the weight of all of it sits in a pose.
    pub fn center(&self, armature: &Armature, pose: &Pose) -> Vec3 {
        let frames = armature.frames(pose);
        let (mut mass, mut moment) = (0.0, Vec3::ZERO);
        for (index, lump) in self.lumps.iter().enumerate().take(frames.len()) {
            let parent = armature.parent_of(JointId(index)).map_or(index, |p| p.0);
            let (from, turn): (Vec3, Quat) = frames[parent];
            let at = from.lerp(frames[index].0, lump.along) + turn * lump.aside;
            mass += lump.mass;
            moment += lump.mass * at;
        }
        match mass > 0.0 {
            true => moment / mass,
            false => frames[0].0,
        }
    }
}

struct Limb {
    ends: [Vec3; 2],
    radii: [f32; 2],
}

impl Limb {
    fn along(&self, p: Vec3) -> f32 {
        let way = self.ends[1] - self.ends[0];
        ((p - self.ends[0]).dot(way) / way.length_squared().max(1e-12)).clamp(0.0, 1.0)
    }

    /// How far `p` is out of it, and how thick it is there.
    fn away(&self, p: Vec3) -> (f32, f32) {
        let along = self.along(p);
        let radius = self.radii[0] + (self.radii[1] - self.radii[0]) * along;
        let away = p.distance(self.ends[0].lerp(self.ends[1], along));
        (away - radius, radius)
    }
}

struct Scale<'a> {
    flesh: &'a Field,
    bones: &'a Field,
    padding: f32,
    limbs: &'a [Limb],
}

impl Scale<'_> {
    /// Adds what is in a cube to the sums of the limbs that it belongs to.
    fn weigh(&self, at: Vec3, half: f32, depth: u32, sums: &mut [(f32, Vec3)]) {
        let Distance { value, slope } = self.flesh.distance(at);
        // Nothing of the skin comes near it.
        if value > 1.8 * half * slope.max(1.0) {
            return;
        }
        if depth > 0 {
            for i in 0..8 {
                let step = [i & 1, i >> 1 & 1, i >> 2].map(|n| n as f32 - 0.5);
                self.weigh(at + Vec3::from(step) * half, 0.5 * half, depth - 1, sums);
            }
            return;
        }
        // The skin goes right through the smallest ones.
        let full = (0.5 - value / (2.0 * half)).clamp(0.0, 1.0);
        let all = self.limbs.iter().map(|limb| limb.away(at)).enumerate();
        let nearest = all.min_by(|(_, a), (_, b)| a.0.total_cmp(&b.0));
        let Some((limb, (_, radius))) = nearest.filter(|_| full > 0.0) else {
            return;
        };
        let dense = if self.bones.distance(at).value < 0.0 {
            BONE
        } else if -value < self.padding * radius {
            FAT
        } else {
            MUSCLE
        };
        let mass = dense * full * (2.0 * half).powi(3);
        sums[limb].0 += mass;
        sums[limb].1 += mass * at;
    }
}

/// Where the weight is at each frame of a move, and how far the body would have to be
/// somewhere else for that weight to be carried, or to fall as things do.
#[derive(Clone, Debug, Default)]
pub struct Lean {
    of: Option<(Move, Floor)>,
    heft: Heft,
    /// For each frame, and one for the end.
    moments: Vec<Moment>,
    /// How big the body is.
    size: f32,
}

/// One frame of a [`Lean`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Moment {
    /// Where the weight is.
    pub center: Vec3,
    /// How far the whole body wants to be from where the move has it.
    pub off: Vec3,
    /// What stands on the floor, and where.
    pub stands: Vec<(JointId, Vec3)>,
}

impl Lean {
    /// Works it out. That takes a while for long moves, but less than an image.
    pub fn new(armature: &Armature, heft: &Heft, of: &Move, floor: &Floor) -> Self {
        let last = of.frames as usize;
        let mut size = 0.0_f32;
        let moments = (0..=last).into_par_iter().map(|frame| {
            let pose = of.at(armature, Some(floor), frame as f32)?;
            let moment = Moment {
                center: heft.center(armature, &pose),
                off: Vec3::ZERO,
                stands: stands_on(armature, &pose, floor),
            };
            Some(moment)
        });
        let Some(mut moments) = moments.collect::<Option<Vec<Moment>>>() else {
            return Self::default();
        };
        if let Some(pose) = of.at(armature, Some(floor), 0.0) {
            let joints = armature.joints(&pose);
            let away = joints.iter().map(|(_, at)| at.distance(joints[0].1));
            size = away.fold(0.0, f32::max);
        }
        let offs = offs(armature, &moments, of.loops, floor);
        for (moment, off) in moments.iter_mut().zip(offs) {
            moment.off = off;
        }
        Self {
            of: Some((of.clone(), *floor)),
            heft: heft.clone(),
            moments,
            size,
        }
    }

    /// Whether it is still right for this move on this floor.
    pub fn is_of(&self, of: &Move, floor: &Floor) -> bool {
        let own = self.of.as_ref();
        own.is_some_and(|(own, on)| own == of && on == floor)
    }

    pub fn moments(&self) -> &[Moment] {
        &self.moments
    }

    /// The moment at a frame, or the one closest to it.
    pub fn at(&self, frame: f32) -> Option<&Moment> {
        let last = self.moments.len().checked_sub(1)?;
        self.moments
            .get((frame.round().max(0.0) as usize).min(last))
    }

    /// Whether the body wants to be somewhere else at a frame, by enough to see it.
    pub fn is_off(&self, moment: &Moment) -> bool {
        moment.off.length() > OFF * self.size
    }

    /// Whether it does at any frame.
    pub fn is_any_off(&self) -> bool {
        self.moments.iter().any(|moment| self.is_off(moment))
    }

    /// Where the body wants to be at a frame. What stands on the floor stays there.
    pub fn pose(&self, armature: &Armature, frame: f32) -> Option<Pose> {
        let (of, floor) = self.of.as_ref()?;
        let pose = of.at(armature, Some(floor), frame)?;
        let moment = self.at(frame)?;
        let mut by = moment.off;
        let mut leaning = pose.clone();
        leaning.shift(pose.shifted() + by);
        if moment.stands.is_empty() {
            return Some(leaning);
        }
        // The feet stay behind, and so does some of the weight. The rest goes further for it.
        for _ in 0..STEPS {
            leaning = pose.clone();
            leaning.shift(pose.shifted() + by);
            leaning = armature.plant(&leaning, &moment.stands, Vec3::Z);
            by += moment.center + moment.off - self.heft.center(armature, &leaning);
        }
        Some(leaning)
    }

    /// The move with its keys where the weight wants them. A jump gets keys where it starts,
    /// at its highest and where it lands, so that it goes up and down like one.
    pub fn taken(&self, armature: &Armature) -> Option<Move> {
        let (of, _) = self.of.as_ref()?;
        let last = of.frames - u32::from(of.loops);
        let holds_body = |stance: &Stance| stance.only.as_ref().is_none_or(|only| only.body);
        let keys = of.keys().iter().filter(|key| holds_body(&key.stance));
        let mut frames: Vec<u32> = keys.map(|key| key.frame).filter(|at| *at <= last).collect();
        let long = (self.moments.len() - 1).max(1);
        for [from, to] in jumps(&self.moments, of.loops) {
            let moment = |at: usize| &self.moments[if at > long { at % long } else { at }];
            let is_seen = (from..=to).any(|at| self.is_off(moment(at)));
            if is_seen {
                let all = [from, (from + to) / 2, to].map(|at| match of.loops {
                    true => (at % long) as u32,
                    false => at as u32,
                });
                frames.extend(all.into_iter().filter(|at| *at <= last));
            }
        }
        frames.sort_unstable();
        frames.dedup();
        let mut taken = of.clone();
        for frame in frames {
            let mut stance = Stance::of(armature, &self.pose(armature, frame as f32)?);
            match of.key(frame).and_then(|key| key.only.clone()) {
                Some(mut only) => {
                    only.body = true;
                    taken.hold(frame, stance, only);
                }
                None if of.key(frame).is_some() => taken.set_key(frame, stance),
                None => {
                    // Only the body, so that the face goes on as it did.
                    stance.openings.clear();
                    stance.expressions.clear();
                    let only = crate::Only {
                        body: true,
                        ..crate::Only::default()
                    };
                    taken.hold(frame, stance, only);
                }
            }
        }
        Some(taken)
    }
}

/// From the last moment on the floor to the first one back there, for each time in the air.
/// One that goes past the end of a loop has its end after that. What never was on the floor
/// or never comes back flies, and is left alone.
fn jumps(moments: &[Moment], loops: bool) -> Vec<[usize; 2]> {
    let long = moments.len().saturating_sub(1);
    let end = if loops { 2 * long } else { long };
    let stands = |at: usize| {
        let at = if loops { at % long.max(1) } else { at };
        !moments[at].stands.is_empty()
    };
    let mut jumps = Vec::new();
    let mut last = None;
    for at in 0..=end {
        if stands(at) {
            if let Some(from) = last.filter(|from| at - from > 1 && *from < long) {
                jumps.push([from, at]);
            }
            last = Some(at);
        }
    }
    jumps
}

/// How far off the body is at each moment.
fn offs(armature: &Armature, moments: &[Moment], loops: bool, floor: &Floor) -> Vec<Vec3> {
    let long = moments.len() - 1;
    if long == 0 {
        return vec![Vec3::ZERO; moments.len()];
    }
    // A loop is laid out with enough of itself before and after.
    let (before, count) = match loops {
        true => {
            let before = AROUND.div_ceil(long) * long;
            (before, 2 * before + long + 1)
        }
        false => (0, long + 1),
    };
    let row: Vec<&Moment> = (0..count)
        .map(|i| {
            if loops {
                &moments[i % long]
            } else {
                &moments[i]
            }
        })
        .collect();
    let [x, z] = floor.along();
    let flat = |p: Vec3| Vec2::new(p.dot(x), p.dot(z));
    let mut off = vec![Vec3::ZERO; count];

    // Where it stands, it has to push on the floor under its feet and nowhere else.
    let mut start = 0;
    while start < count {
        let stands = |at: &usize| !row[*at].stands.is_empty();
        if !stands(&start) {
            start += 1;
            continue;
        }
        let end = (start..count).take_while(stands).count() + start;
        let run = &row[start..end];
        let speeds = sped_up(&run.iter().map(|it| flat(it.center)).collect::<Vec<_>>());
        let sway: Vec<f32> = run
            .iter()
            .map(|it| floor.above(it.center).max(0.0) / GRAVITY * Move::RATE * Move::RATE)
            .collect();
        let missing: Vec<Vec2> = (0..run.len())
            .map(|i| {
                let push = flat(run[i].center) - sway[i] * speeds[i];
                let feet: Vec<(Vec2, f32)> = run[i]
                    .stands
                    .iter()
                    .map(|(joint, at)| (flat(*at), armature.joint_at_rest(*joint).radius))
                    .collect();
                onto(push, &feet) - push
            })
            .collect();
        for (off, by) in off[start..end].iter_mut().zip(settle(&sway, &missing)) {
            *off = x * by.x + z * by.y;
        }
        start = end;
    }

    // In the air nothing holds it up, whatever it does with its limbs.
    let mut last: Option<usize> = None;
    for at in 0..count {
        if row[at].stands.is_empty() {
            continue;
        }
        if let Some(from) = last.filter(|from| at - from > 1) {
            let [leaves, lands] = [from, at].map(|i| row[i].center + off[i]);
            let long = (at - from) as f32 / Move::RATE;
            for i in from + 1..at {
                let time = (i - from) as f32 / Move::RATE;
                let rise = 0.5 * GRAVITY * time * (long - time);
                off[i] = leaves.lerp(lands, time / long) + Vec3::Y * rise - row[i].center;
            }
        }
        last = Some(at);
    }
    (0..=long).map(|i| off[before + i]).collect()
}

/// How much faster something gets from frame to frame, evened out a little because the way
/// through a key has a sudden change there.
fn sped_up(places: &[Vec2]) -> Vec<Vec2> {
    let count = places.len();
    let raw: Vec<Vec2> = (0..count)
        .map(|i| match i {
            0 => Vec2::ZERO,
            i if i + 1 == count => Vec2::ZERO,
            i => places[i - 1] - 2.0 * places[i] + places[i + 1],
        })
        .collect();
    let at = |i: isize| raw[i.clamp(0, count as isize - 1) as usize];
    (0..count as isize)
        .map(|i| {
            let near = 2.0 * (at(i - 1) + at(i + 1)) + at(i - 2) + at(i + 2);
            (3.0 * at(i) + near) / 9.0
        })
        .collect()
}

/// The way that the body has to go so that its push on the floor changes by `missing`. Moving
/// it also speeds it up, which pushes too: `off - sway * off'' = missing`. That is one row of
/// numbers with two beside it, which goes in one sweep down and one back.
fn settle(sway: &[f32], missing: &[Vec2]) -> Vec<Vec2> {
    let count = missing.len();
    let mut above = vec![0.0; count];
    let mut off = vec![Vec2::ZERO; count];
    for i in 0..count {
        // Nothing pulls at the ends.
        let before = if i > 0 { sway[i] } else { 0.0 };
        let after = if i + 1 < count { sway[i] } else { 0.0 };
        let (last, passed) = match i {
            0 => (0.0, Vec2::ZERO),
            i => (above[i - 1], off[i - 1]),
        };
        let own = 1.0 + before + after - before * last;
        above[i] = after / own;
        off[i] = (missing[i] + before * passed) / own;
    }
    for i in (0..count.saturating_sub(1)).rev() {
        let next = off[i + 1];
        off[i] += above[i] * next;
    }
    off
}

/// The closest place to `p` that is on one of the feet or between them.
fn onto(p: Vec2, feet: &[(Vec2, f32)]) -> Vec2 {
    // The outline of all the feet, with corners enough to be round.
    let round = |(at, radius): &(Vec2, f32)| {
        let (at, radius) = (*at, *radius);
        (0..12).map(move |i| at + radius * Vec2::from_angle(i as f32 * std::f32::consts::PI / 6.0))
    };
    let mut points: Vec<Vec2> = feet.iter().flat_map(round).collect();
    points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let half = |points: &mut dyn Iterator<Item = Vec2>| {
        let mut edge: Vec<Vec2> = Vec::new();
        for p in points {
            while let [.., a, b] = edge[..]
                && (b - a).perp_dot(p - b) <= 0.0
            {
                edge.pop();
            }
            edge.push(p);
        }
        edge.pop();
        edge
    };
    let mut edge = half(&mut points.iter().copied());
    edge.extend(half(&mut points.iter().rev().copied()));
    let sides = || (0..edge.len()).map(|i| (edge[i], edge[(i + 1) % edge.len()]));
    if sides().all(|(a, b)| (b - a).perp_dot(p - a) >= 0.0) {
        return p;
    }
    let near = sides().map(|(a, b)| {
        let way = b - a;
        let t = (p - a).dot(way) / way.length_squared().max(1e-12);
        a + way * t.clamp(0.0, 1.0)
    });
    near.min_by(|a, b| a.distance_squared(p).total_cmp(&b.distance_squared(p)))
        .unwrap_or(p)
}
