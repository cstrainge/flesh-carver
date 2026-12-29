//! Moves: key poses along a line of time, and the way from each to the next.

use std::sync::Arc;

use glam::{Quat, Vec2, Vec3, Vec4};

use crate::{Armature, Floor, JointId, Pose, tread::settle_in};

/// A pose that knows joints by their names, so that it outlives changes to the body.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stance {
    /// How joints are turned from rest.
    pub turns: Vec<(String, Quat)>,
    /// How far limbs have glided over the body, by their first joint.
    pub glides: Vec<(String, Vec2)>,
    /// How long bones are, relative to rest, by the joint they lead to.
    pub stretches: Vec<(String, f32)>,
    /// Joints that are forced past their limits.
    pub broken: Vec<String>,
    /// Joints that stay where they are while others are pulled.
    pub pins: Vec<String>,
    /// How far the whole body has moved from where it is at rest.
    pub shift: Vec3,
    /// How far jaws and eyes are open that are not at rest.
    pub openings: Vec<(String, f32)>,
    /// How much of each expression there is on the left and on the right.
    pub expressions: Vec<(String, [f32; 2])>,
    /// What it says something about as a key of a [`Move`], if that is not everything.
    pub only: Option<Only>,
}

/// Some parts of a creature. The body is one, and the face has many: each jaw, the lids of
/// each eye, where each eye looks and each expression.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Only {
    pub body: bool,
    /// By [`face_part`], in order.
    pub face: Vec<String>,
}

impl Only {
    fn is_empty(&self) -> bool {
        !self.body && self.face.is_empty()
    }

    pub fn add_face(&mut self, part: &str) {
        if let Err(i) = self.face.binary_search_by(|known| known.as_str().cmp(part)) {
            self.face.insert(i, part.to_owned());
        }
    }

    fn has_face(&self, part: &str) -> bool {
        let known = |known: &String| known.as_str().cmp(part);
        self.face.binary_search_by(known).is_ok()
    }
}

/// The part of the face that something that opens belongs to. The lids of an eye go
/// together, and so do both ways in which it looks.
pub fn face_part(name: &str) -> &str {
    match name.split_once('.') {
        Some((eye, way)) if way.starts_with("look_") => &name[..eye.len() + ".look".len()],
        Some((eye, _)) => eye,
        None => name,
    }
}

impl Stance {
    pub fn of(armature: &Armature, pose: &Pose) -> Self {
        let joints: Vec<JointId> = armature.joints(pose).into_iter().map(|(j, _)| j).collect();
        let name = |joint: JointId| armature.name(joint).to_owned();
        let marked = |is_marked: &dyn Fn(JointId) -> bool| {
            let joints = joints.iter().filter(|joint| is_marked(**joint));
            joints.map(|joint| name(*joint)).collect()
        };
        let turns = joints.iter().map(|j| (name(*j), pose.rotation(*j)));
        let glides = joints.iter().map(|j| (name(*j), pose.glided(*j)));
        let stretches = joints.iter().map(|j| (name(*j), pose.stretched(*j)));
        let openings = pose.openings().iter();
        let expressions = pose.expressions().iter();
        Self {
            turns: turns.filter(|(_, turn)| *turn != Quat::IDENTITY).collect(),
            glides: glides.filter(|(_, by)| *by != Vec2::ZERO).collect(),
            stretches: stretches.filter(|(_, long)| *long != 1.0).collect(),
            broken: marked(&|joint| pose.is_broken(joint)),
            pins: marked(&|joint| pose.is_pinned(joint)),
            shift: pose.shifted(),
            openings: openings.map(|(n, to)| (n.to_string(), *to)).collect(),
            expressions: expressions.map(|(n, s)| (n.to_string(), *s)).collect(),
            only: None,
        }
    }

    fn holds_body(&self) -> bool {
        self.only.as_ref().is_none_or(|only| only.body)
    }

    fn holds_face(&self, part: &str) -> bool {
        self.only.as_ref().is_none_or(|only| only.has_face(part))
    }

    /// What is not the same here as in another one.
    pub fn changes(&self, other: &Self) -> Only {
        let mut only = Only {
            body: self.turns != other.turns
                || self.glides != other.glides
                || self.stretches != other.stretches
                || self.broken != other.broken
                || self.pins != other.pins
                || self.shift != other.shift,
            face: Vec::new(),
        };
        fn differ<'a, T: PartialEq>(
            a: &'a [(String, T)],
            b: &'a [(String, T)],
        ) -> impl Iterator<Item = &'a str> {
            let lacks = |list: &'a [(String, T)]| move |one: &&(String, T)| !list.contains(one);
            let all = a.iter().filter(lacks(b)).chain(b.iter().filter(lacks(a)));
            all.map(|(name, _)| name.as_str())
        }
        for name in differ(&self.openings, &other.openings) {
            only.add_face(face_part(name));
        }
        for name in differ(&self.expressions, &other.expressions) {
            only.add_face(name);
        }
        only
    }

    /// Forgets all but some parts.
    fn keep(&mut self, only: Only) {
        if !only.body {
            *self = Self {
                openings: std::mem::take(&mut self.openings),
                expressions: std::mem::take(&mut self.expressions),
                ..Self::default()
            };
        }
        self.openings
            .retain(|(name, _)| only.has_face(face_part(name)));
        self.expressions.retain(|(name, _)| only.has_face(name));
        self.only = Some(only);
    }

    /// The pose of this body. What the body does not have is left out.
    pub fn pose(&self, armature: &Armature) -> Pose {
        let mut pose = Pose::default();
        for (name, turn) in &self.turns {
            armature.find(name).map(|joint| pose.bend(joint, *turn));
        }
        for (name, by) in &self.glides {
            armature.find(name).map(|joint| pose.glide(joint, *by));
        }
        for (name, long) in &self.stretches {
            armature.find(name).map(|joint| pose.stretch(joint, *long));
        }
        for name in &self.broken {
            armature
                .find(name)
                .map(|joint| pose.set_broken(joint, true));
        }
        for name in &self.pins {
            armature.find(name).map(|joint| pose.set_pin(joint, true));
        }
        pose.shift(self.shift);
        for (name, to) in &self.openings {
            if armature.opens(name) {
                pose.open(name, Some(*to));
            }
        }
        for (name, sides) in &self.expressions {
            if armature.expression(name).is_some() {
                pose.express_sides(name, *sides);
            }
        }
        pose
    }

    /// Gives joints new names. `None` is for one that is gone.
    pub fn rename(&mut self, rename: impl Fn(&str) -> Option<String>) {
        fn all<T>(list: &mut Vec<(String, T)>, rename: &impl Fn(&str) -> Option<String>) {
            list.retain_mut(|(name, _)| rename(name).map(|new| *name = new).is_some());
        }
        all(&mut self.turns, &rename);
        all(&mut self.glides, &rename);
        all(&mut self.stretches, &rename);
        for list in [&mut self.broken, &mut self.pins] {
            list.retain_mut(|name| rename(name).map(|new| *name = new).is_some());
        }
    }

    /// Every joint that it says something about, as often as it does.
    pub fn joints(&self) -> impl Iterator<Item = &str> {
        let turns = self.turns.iter().map(|(name, _)| name);
        let glides = self.glides.iter().map(|(name, _)| name);
        let stretches = self.stretches.iter().map(|(name, _)| name);
        let marked = self.broken.iter().chain(&self.pins);
        let all = turns.chain(glides).chain(stretches).chain(marked);
        all.map(String::as_str)
    }
}

/// A pose at one moment of a [`Move`].
#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    pub frame: u32,
    pub stance: Stance,
}

/// Something that the creature does, from key pose to key pose.
#[derive(Clone, Debug, PartialEq)]
pub struct Move {
    pub name: Arc<str>,
    /// How long it is, in frames. There are [`Move::RATE`] of them in a second.
    pub frames: u32,
    /// Whether it goes on from its start when it is over.
    pub loops: bool,
    /// In order, and never two at the same frame.
    keys: Vec<Key>,
}

/// How many frames a blink takes to shut the eyes, and to open them again.
const CLOSING: u32 = 3;
const OPENING: u32 = 5;

/// How far a joint that stands still may be apart in two keys and still count as standing in one
/// place, relative to the size of the body.
const PLANTED: f32 = 0.02;
/// How far something may be above the floor and still stand on it, relative to that too.
pub(crate) const TOUCHES: f32 = 0.02;

impl Move {
    /// Frames in a second.
    pub const RATE: f32 = 30.0;
    /// The longest that one can be, in frames.
    pub const LONGEST: u32 = 3000;

    pub fn new(name: &str, frames: u32, loops: bool) -> Self {
        Self {
            name: name.into(),
            frames: frames.clamp(1, Self::LONGEST),
            loops,
            keys: Vec::new(),
        }
    }

    pub fn keys(&self) -> &[Key] {
        &self.keys
    }

    pub fn key(&self, frame: u32) -> Option<&Stance> {
        let at = self.keys.binary_search_by_key(&frame, |key| key.frame);
        at.ok().map(|i| &self.keys[i].stance)
    }

    /// Puts a key there, in place of the one that is there already.
    pub fn set_key(&mut self, frame: u32, stance: Stance) {
        match self.keys.binary_search_by_key(&frame, |key| key.frame) {
            Ok(i) => self.keys[i].stance = stance,
            Err(i) => self.keys.insert(i, Key { frame, stance }),
        }
    }

    /// Makes a key that holds only some parts of how the creature stands, so that the others
    /// go on their way through it. A key that is there keeps what it held. The first key of a
    /// move holds everything.
    pub fn hold(&mut self, frame: u32, mut stance: Stance, mut only: Only) {
        let old = self.key(frame).map(|key| &key.only);
        let is_whole = self.keys.is_empty() || only.is_empty() || old == Some(&None);
        if !is_whole {
            if let Some(Some(old)) = old {
                only.body |= old.body;
                for part in &old.face {
                    only.add_face(part);
                }
            }
            stance.keep(only);
        }
        self.set_key(frame, stance);
    }

    /// Puts a key that was somewhere else at a frame. If it only holds some parts, a key that
    /// is there already keeps the others.
    pub fn lay_key(&mut self, frame: u32, stance: Stance) {
        let mut stance = stance;
        if let (Some(only), Some(under)) = (stance.only.clone(), self.key(frame)) {
            let mut all = under.clone();
            if only.body {
                all = Stance {
                    openings: all.openings,
                    expressions: all.expressions,
                    only: all.only,
                    ..stance.clone()
                };
            }
            all.openings
                .retain(|(name, _)| !only.has_face(face_part(name)));
            all.openings.append(&mut stance.openings);
            all.expressions.retain(|(name, _)| !only.has_face(name));
            all.expressions.append(&mut stance.expressions);
            if let Some(held) = &mut all.only {
                held.body |= only.body;
                for part in &only.face {
                    held.add_face(part);
                }
            }
            stance = all;
        }
        self.set_key(frame, stance);
    }

    /// Shuts all eyes at a frame, and has them open again soon after. They close faster than
    /// they open. Returns false if the creature has no lids, or no key says how it stands.
    pub fn blink(&mut self, armature: &Armature, floor: Option<&Floor>, frame: u32) -> bool {
        let mut eyes = Only::default();
        for eye in armature.eyes().iter().filter(|eye| eye.lids > 0) {
            eyes.add_face(&eye.name);
        }
        let last = self.frames - u32::from(self.loops);
        let around = [
            frame.saturating_sub(CLOSING),
            frame,
            (frame + OPENING).min(last),
        ];
        let poses = around.map(|at| self.at(armature, floor, at as f32));
        let [Some(before), Some(mut shut), Some(after)] = poses else {
            return false;
        };
        if eyes.is_empty() {
            return false;
        }
        for eye in armature.eyes().iter().filter(|eye| eye.lids > 0) {
            shut.open(&eye.name, Some(0.0));
            for i in 1..=eye.lids {
                shut.open(&format!("{}.lid{i}", eye.name), None);
            }
        }
        // At the very start or end, being shut counts.
        for (at, pose) in [(around[0], &before), (around[2], &after), (frame, &shut)] {
            self.hold(at, Stance::of(armature, pose), eyes.clone());
        }
        true
    }

    pub fn take_key(&mut self, frame: u32) -> Option<Stance> {
        let at = self.keys.binary_search_by_key(&frame, |key| key.frame);
        at.ok().map(|i| self.keys.remove(i).stance)
    }

    /// Every pose in it, to change them all.
    pub fn stances(&mut self) -> impl Iterator<Item = &mut Stance> {
        self.keys.iter_mut().map(|key| &mut key.stance)
    }

    /// The frame that it shows so many frames after its start.
    pub fn wrap(&self, frame: f32) -> f32 {
        let long = self.frames as f32;
        match self.loops {
            true => frame.rem_euclid(long),
            false => frame.clamp(0.0, long),
        }
    }

    /// The pose at a frame, or somewhere between two. Without any key, that is `None`.
    ///
    /// Each part swings through a key without stopping if it goes on the same way, and never
    /// goes further than the keys say. What is pinned in two keys in a row, and in the same
    /// place, stays there on the way.
    ///
    /// On a floor, what touches it in both keys and in the same place stays there too, and
    /// nothing goes through it on the way. Soft feet settle into it a little, by how much weight
    /// they carry.
    pub fn at(&self, armature: &Armature, floor: Option<&Floor>, frame: f32) -> Option<Pose> {
        if self.keys.is_empty() {
            return None;
        }
        let frame = self.wrap(frame);
        let mut pose = match self.around(frame, Stance::holds_body) {
            Some((keys, span)) => {
                let poses = keys.map(|key| key.pose(armature));
                let between = between(armature, &poses, &span);
                let pose = planted(armature, &between, &poses, &span, floor);
                match floor {
                    Some(floor) => settle_in(armature, pose, floor),
                    None => pose,
                }
            }
            None => Pose::default(),
        };
        self.pose_face(armature, &mut pose, frame);
        Some(armature.closed(&pose, None))
    }

    /// Each part of the face goes from one key that holds it to the next.
    fn pose_face(&self, armature: &Armature, pose: &mut Pose, frame: f32) {
        let mut names: Vec<&str> = Vec::new();
        let openings = self.keys.iter().flat_map(|key| &key.stance.openings);
        for (name, _) in openings.filter(|(name, _)| armature.opens(name)) {
            if !names.contains(&name.as_str()) {
                names.push(name);
            }
        }
        for name in names {
            let part = face_part(name);
            if let Some((keys, span)) = self.around(frame, |key| key.holds_face(part)) {
                let [to] = span.mix(keys.map(|key| [opening(armature, key, name)]));
                pose.open(name, Some(to));
            }
        }
        // They add up in this order, so it is the same all through the move.
        let mut names: Vec<&str> = Vec::new();
        for (name, _) in self.keys.iter().flat_map(|key| &key.stance.expressions) {
            if !names.contains(&name.as_str()) && armature.expression(name).is_some() {
                names.push(name);
            }
        }
        for name in names {
            let sides = |key: &Stance| {
                let mut all = key.expressions.iter();
                let own = all.find(|(known, _)| known == name);
                own.map_or([0.0; 2], |(_, sides)| *sides)
            };
            if let Some((keys, span)) = self.around(frame, |key| key.holds_face(name)) {
                pose.express_sides(name, span.mix(keys.map(sides)));
            }
        }
    }

    /// The two keys before a frame and the two after it, of those that hold something. At the
    /// ends some of them are the same.
    fn around(&self, frame: f32, holds: impl Fn(&Stance) -> bool) -> Option<([&Stance; 4], Span)> {
        let all = || self.keys.iter().filter(|key| holds(&key.stance));
        // The end of a loop is its start.
        let is_within =
            |key: &&Key| key.frame < self.frames || !self.loops && key.frame == self.frames;
        let keys: Vec<(f32, &Stance)> = all()
            .filter(is_within)
            .map(|key| (key.frame as f32, &key.stance))
            .collect();
        if keys.is_empty() {
            // Those beyond the end still count if there is nothing else.
            let only = &all().next()?.stance;
            let times = [None, Some(0.0), Some(0.0), None];
            return Some(([only; 4], Span { times, at: 0.0 }));
        }
        let count = keys.len() as isize;
        let long = self.frames as f32;
        let next = keys.partition_point(|(at, _)| *at <= frame) as isize;
        let key = |i: isize| {
            if self.loops {
                // They can be before the start or after the end.
                let (at, key) = keys[i.rem_euclid(count) as usize];
                Some((at + i.div_euclid(count) as f32 * long, key))
            } else {
                usize::try_from(i).ok().and_then(|i| keys.get(i).copied())
            }
        };
        let (from, to) = match (key(next - 1), key(next)) {
            (Some(from), to) => (from, to.unwrap_or(from)),
            (None, Some(to)) => (to, to),
            (None, None) => return None,
        };
        let [before, after] = [key(next - 2), key(next + 1)];
        let span = Span {
            times: [
                before.map(|k| k.0),
                Some(from.0),
                Some(to.0),
                after.map(|k| k.0),
            ],
            at: frame,
        };
        let stances = [before.unwrap_or(from), from, to, after.unwrap_or(to)];
        Some((stances.map(|(_, stance)| stance), span))
    }
}

/// The body on its way from the second of four poses to the third.
fn between(armature: &Armature, poses: &[Pose; 4], span: &Span) -> Pose {
    let mut pose = Pose::default();
    for (joint, _) in armature.joints(&poses[1]) {
        let mut turns = poses.each_ref().map(|pose| pose.rotation(joint));
        // Both signs are the same rotation. The short way is between those that are close.
        for (i, near) in [(0, 1), (2, 1), (3, 2)] {
            if turns[i].dot(turns[near]) < 0.0 {
                turns[i] = -turns[i];
            }
        }
        let turn = span.mix(turns.map(|turn| Vec4::from(turn).to_array()));
        let turn = Quat::from_array(turn);
        if turn.length_squared() > 1e-6 {
            pose.bend(joint, turn.normalize());
        }
        let [long] = span.mix(poses.each_ref().map(|pose| [pose.stretched(joint)]));
        pose.stretch(joint, long);
        let by = span.mix(poses.each_ref().map(|pose| pose.glided(joint).to_array()));
        pose.glide(joint, by.into());
    }
    let shift = span.mix(poses.each_ref().map(|pose| pose.shifted().to_array()));
    pose.shift(shift.into());
    for i in [1, 2] {
        for (joint, _) in armature.joints(&poses[i]) {
            if poses[i].is_broken(joint) {
                pose.set_broken(joint, true);
            }
        }
    }
    for pin in poses[1].pins() {
        pose.set_pin(*pin, true);
    }
    pose
}

/// How far a jaw or an eyelid is open, or an eye turned, also if it is at rest.
fn opening(armature: &Armature, key: &Stance, name: &str) -> f32 {
    let posed = |name: &str| {
        let mut all = key.openings.iter();
        all.find(|(known, _)| known == name).map(|(_, to)| *to)
    };
    if let Some(to) = posed(name) {
        return to;
    }
    if let Some(head) = armature.heads().iter().find(|head| *head.name == *name) {
        return head.mouth.map_or(0.0, |mouth| mouth.open);
    }
    let mut eyes = armature.eyes().iter();
    let part = eyes.find_map(|eye| Some((eye, name.strip_prefix(&*eye.name)?)));
    match part {
        Some((eye, ".look_front")) => eye.look.x,
        Some((eye, ".look_up")) => eye.look.y,
        // One lid goes with all of them, unless it has its own.
        Some((eye, _)) => posed(&eye.name).unwrap_or(eye.open),
        None => 0.0,
    }
}

/// Whether the creature can put a joint on the floor. Bellies of muscles only follow.
pub(crate) fn can_stand(armature: &Armature, joint: JointId) -> bool {
    joint != Armature::ROOT && !armature.is_belly(joint) && !armature.is_secondary(joint)
}

/// What touches the floor in a pose, and where.
pub(crate) fn stands_on(armature: &Armature, pose: &Pose, floor: &Floor) -> Vec<(JointId, Vec3)> {
    let mut joints = armature.joints(pose);
    let start = joints[0].1;
    let reach = joints.iter().map(|(_, at)| at.distance(start));
    let size = reach.fold(0.0, f32::max);
    joints.retain(|(joint, at)| {
        let above = floor.above(*at) - armature.joint_at_rest(*joint).radius;
        can_stand(armature, *joint) && above < TOUCHES * size
    });
    joints
}

/// Keeps what stands still on its place while the body moves, and everything out of the floor.
///
/// What is pinned in both keys around this moment stands still, and so does what is on the
/// floor there, if that is one place. Something on the floor in both that goes a little way
/// glides along it. Anything else only comes as deep into the floor as the keys have it.
fn planted(
    armature: &Armature,
    pose: &Pose,
    keys: &[Pose; 4],
    span: &Span,
    floor: Option<&Floor>,
) -> Pose {
    let [_, from, to, _] = keys;
    let pinned = |joint: JointId| from.is_pinned(joint) && to.is_pinned(joint);
    if floor.is_none() && !from.pins().iter().any(|pin| pinned(*pin)) {
        return pose.clone();
    }
    let places = keys.each_ref().map(|pose| armature.joints(pose));
    let now = armature.joints(pose);
    let start = now.first().map_or(Vec3::ZERO, |(_, at)| *at);
    let reach = now.iter().map(|(_, at)| at.distance(start));
    let size = reach.fold(0.0, f32::max);
    let goals = now.iter().enumerate().filter_map(|(i, (joint, at))| {
        let of = |key: usize| places[key][i].1;
        let step = of(1).distance(of(2));
        let along = || Vec3::from(span.mix([0, 1, 2, 3].map(|key| of(key).to_array())));
        if pinned(*joint) && step < PLANTED * size {
            return Some((*joint, along()));
        }
        let floor = floor?;
        if !can_stand(armature, *joint) {
            return None;
        }
        // How far its flesh is above the floor, or below.
        let radius = armature.joint_at_rest(*joint).radius;
        let above = |at: Vec3| floor.above(at) - radius;
        let [before, after] = [above(of(1)), above(of(2))];
        let is_on = before.max(after) < TOUCHES * size;
        if is_on && step < PLANTED * size {
            return Some((*joint, along()));
        }
        let [lowest] = span.mix([0, 1, 2, 3].map(|key| [above(of(key)).min(0.0)]));
        let sunk = lowest - above(*at);
        (sunk > 0.0).then(|| (*joint, *at + floor.up() * sunk))
    });
    // What cannot move by itself, such as the trunk, goes with the body.
    let goals: Vec<_> = goals
        .filter(|(joint, _)| !armature.pivots(pose, *joint).is_empty())
        .collect();
    let is_there = |(joint, to): &(JointId, Vec3)| {
        let mut all = now.iter();
        all.any(|(own, at)| own == joint && at.distance(*to) < 1e-5 * size)
    };
    match goals.iter().all(is_there) {
        true => pose.clone(),
        false => armature.plant(pose, &goals, Vec3::Z),
    }
}

/// The way from the second of four keys to the third.
struct Span {
    /// When they are. The first and the last may be missing.
    times: [Option<f32>; 4],
    at: f32,
}

impl Span {
    fn mix<const N: usize>(&self, values: [[f32; N]; 4]) -> [f32; N] {
        std::array::from_fn(|i| self.value(values.map(|value| value[i])))
    }

    /// Goes through both values the way the keys around them say (Fritsch and Butland's
    /// monotone curve), and starts and ends softly where there are none.
    fn value(&self, [before, from, to, after]: [f32; 4]) -> f32 {
        let [_, Some(start), Some(end), _] = self.times else {
            return from;
        };
        let long = end - start;
        if long <= 0.0 {
            return from;
        }
        let slope = (to - from) / long;
        let [leave, arrive] = [
            self.times[0].map(|at| (start - at, before, from)),
            self.times[3].map(|at| (at - end, to, after)),
        ]
        .map(|side| match side {
            Some((step, a, b)) if step > 0.0 => swing([(b - a) / step, slope], [step, long]),
            _ => 0.0,
        });
        let t = ((self.at - start) / long).clamp(0.0, 1.0);
        let (t2, t3) = (t * t, t * t * t);
        from * (2.0 * t3 - 3.0 * t2 + 1.0)
            + to * (3.0 * t2 - 2.0 * t3)
            + leave * long * (t3 - 2.0 * t2 + t)
            + arrive * long * (t3 - t2)
    }
}

/// How fast to go through a key, with these slopes on its two sides and that long until the
/// next one there. It stands still where it turns back.
fn swing([a, b]: [f32; 2], [long_a, long_b]: [f32; 2]) -> f32 {
    if a * b <= 0.0 {
        return 0.0;
    }
    // The nearer key counts for more.
    let (weigh_a, weigh_b) = (2.0 * long_b + long_a, long_b + 2.0 * long_a);
    (weigh_a + weigh_b) / (weigh_a / a + weigh_b / b)
}
