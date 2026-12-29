//! Moves: key poses along a line of time, and the way from each to the next.

use std::sync::Arc;

use glam::{Quat, Vec2, Vec3, Vec4};

use crate::{Armature, JointId, Pose};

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
        }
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

/// How far a pinned joint may be apart in two keys and still count as standing in one
/// place, relative to the size of the body.
const PLANTED: f32 = 0.02;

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
    pub fn at(&self, armature: &Armature, frame: f32) -> Option<Pose> {
        let frame = self.wrap(frame);
        let around = self.around(frame)?;
        let [before, from, to, after] = around.map(|key| key.map(|(at, i)| (at, i)));
        let ((start, from), (end, to)) = (from?, to?);
        let pose = |i: usize| self.keys[i].stance.pose(armature);
        if from == to || end <= start {
            return Some(armature.closed(&pose(from), None));
        }
        let span = Span {
            times: [
                before.map(|k| k.0),
                Some(start),
                Some(end),
                after.map(|k| k.0),
            ],
            at: frame,
        };
        let from_pose = pose(from);
        let to_pose = pose(to);
        let poses = [
            before.map_or_else(|| from_pose.clone(), |(_, i)| pose(i)),
            from_pose,
            to_pose.clone(),
            after.map_or(to_pose, |(_, i)| pose(i)),
        ];
        let between = self.between(armature, &poses, &span);
        let planted = planted(armature, &between, [&poses[1], &poses[2]]);
        Some(armature.closed(&planted, None))
    }

    /// The two keys before a frame and the two after it, with the frame that each is at. That
    /// can be before the start or after the end of a move that loops.
    fn around(&self, frame: f32) -> Option<[Option<(f32, usize)>; 4]> {
        let mut keys: Vec<(f32, usize)> = Vec::new();
        for (i, key) in self.keys.iter().enumerate() {
            // The end of a loop is its start.
            if key.frame < self.frames || !self.loops && key.frame == self.frames {
                keys.push((key.frame as f32, i));
            }
        }
        if keys.is_empty() {
            // Those beyond the end still count if there is nothing else.
            return (!self.keys.is_empty()).then_some([None, Some((0.0, 0)), Some((0.0, 0)), None]);
        }
        let count = keys.len() as isize;
        let long = self.frames as f32;
        let next = keys.partition_point(|(at, _)| *at <= frame) as isize;
        let key = |i: isize| {
            if self.loops {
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
        Some([key(next - 2), Some(from), Some(to), key(next + 1)])
    }

    fn between(&self, armature: &Armature, poses: &[Pose; 4], span: &Span) -> Pose {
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
        let mut names: Vec<&Arc<str>> = Vec::new();
        for (name, _) in poses.iter().flat_map(|pose| pose.openings()) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        for name in names {
            let open = |pose: &Pose| [opening(armature, pose, name)];
            let [to] = span.mix(poses.each_ref().map(open));
            pose.open(name, Some(to));
        }
        // They add up in this order, so it is the same all through the move.
        for key in &self.keys {
            for (name, _) in &key.stance.expressions {
                let sides = span.mix(poses.each_ref().map(|pose| pose.expressed(name)));
                if armature.expression(name).is_some() {
                    pose.express_sides(name, sides);
                }
            }
        }
        pose
    }
}

/// How far a jaw or an eyelid is open, or an eye turned, also if it is at rest.
fn opening(armature: &Armature, pose: &Pose, name: &str) -> f32 {
    if let Some(to) = pose.opening(name) {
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
        Some((eye, _)) => pose.opening(&eye.name).unwrap_or(eye.open),
        None => 0.0,
    }
}

/// Keeps what is pinned in both keys where it is.
fn planted(armature: &Armature, pose: &Pose, keys: [&Pose; 2]) -> Pose {
    let [from, to] = keys;
    let pins = from.pins().iter().filter(|pin| to.is_pinned(**pin));
    let pins: Vec<JointId> = pins.copied().collect();
    if pins.is_empty() {
        return pose.clone();
    }
    let places = keys.map(|pose| armature.joints(pose));
    let start = places[0].first().map_or(Vec3::ZERO, |(_, at)| *at);
    let reach = places[0].iter().map(|(_, at)| at.distance(start));
    let size = reach.fold(0.0, f32::max);
    let place = |i: usize, pin: JointId| {
        let mut joints = places[i].iter();
        joints.find(|(joint, _)| *joint == pin).map(|(_, at)| *at)
    };
    let stays = pins.into_iter().filter_map(|pin| {
        let (from, to) = (place(0, pin)?, place(1, pin)?);
        (from.distance(to) < PLANTED * size).then_some((pin, from.midpoint(to)))
    });
    let stays: Vec<_> = stays.collect();
    match stays.is_empty() {
        true => pose.clone(),
        false => armature.plant(pose, &stays, Vec3::Z),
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
