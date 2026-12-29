use std::{collections::HashMap, sync::Arc};

use glam::{Quat, Vec3};

use crate::{Armature, Field, JointId, Pose, Shift};

/// Plates and limbs that are less loose than this are fixed.
const STIFF: f32 = 0.01;
/// How fast the stiffest and the loosest plate swing, in radians per second.
const PACE: [f32; 2] = [42.0, 6.0];
/// How much of the swinging dies out per swing for those. 1 does not swing at all.
const DAMPING: [f32; 2] = [1.0, 0.2];
/// How far a plate can swing along the skin, relative to its size.
const FARTHEST: f32 = 0.8;
/// How far one can swing out of the skin or into it, in thicknesses. Under the skin it
/// stays there.
const OUTWARD: f32 = 2.0;
const OUTWARD_BURIED: f32 = 0.3;
/// How far it turns as it swings sideways by its own size, in radians.
const TURN: f32 = 0.5;
/// The same for a limb. One that swings longer looks like a spring, not like flesh.
const LIMB_PACE: [f32; 2] = [42.0, 7.0];
const LIMB_DAMPING: [f32; 2] = [1.0, 0.45];
/// A limb with more joints than this swings faster in each, so that its end does not lag
/// behind any longer. Each also swings out sooner, or every joint would add to the last
/// and the end would go wild.
const JOINTS: f32 = 2.0;
/// How far a joint gives at most, in radians. Where there are many, they share it.
const GIVE: f32 = 1.2;
/// What has less than this left to go, in meters and meters per second, is still.
const STILL: [f32; 2] = [2e-4, 2e-3];

/// How loose limbs and plates swing after the rest of the body, from frame to frame.
#[derive(Clone, Debug, Default)]
pub struct Sway {
    limbs: HashMap<Arc<str>, Trail>,
    plates: HashMap<Arc<str>, Loose>,
}

/// What is beyond a loose joint.
#[derive(Clone, Copy, Debug)]
struct Trail {
    /// The end of the bone.
    end: Spring,
    /// How far the joint has given, in the frame of the bone before it.
    turn: Quat,
}

#[derive(Clone, Copy, Debug)]
struct Spring {
    /// Where the plate belongs.
    home: Vec3,
    /// How far it is from there, and how fast it goes.
    away: Vec3,
    speed: Vec3,
}

/// A plate in the middle of a swing.
#[derive(Clone, Copy, Debug)]
struct Loose {
    spring: Spring,
    /// How much of that shows in the flesh, which only gives in so far.
    shift: Shift,
}

impl Sway {
    /// Lets what is loose swing for so many seconds. `flesh` is the body as it is now,
    /// with this sway in it. Returns whether anything is still moving.
    ///
    /// Joints between the body and the one that is `held` stay as posed, so that it does
    /// not get away from the hand.
    pub fn advance(
        &mut self,
        armature: &Armature,
        pose: &Pose,
        flesh: &Field,
        held: Option<JointId>,
        seconds: f32,
    ) -> bool {
        let limbs = self.swing_limbs(armature, pose, held, seconds);
        let plates = self.swing_plates(armature, flesh, seconds);
        limbs || plates
    }

    /// The same for limbs alone, with none of them held.
    pub(crate) fn advance_limbs(&mut self, armature: &Armature, pose: &Pose, seconds: f32) -> bool {
        self.swing_limbs(armature, pose, None, seconds)
    }

    /// The same for plates alone.
    pub(crate) fn advance_plates(
        &mut self,
        armature: &Armature,
        flesh: &Field,
        seconds: f32,
    ) -> bool {
        self.swing_plates(armature, flesh, seconds)
    }

    /// Whether any limb or plate is loose enough to swing.
    pub fn has_any(armature: &Armature) -> bool {
        Self::has_loose_plates(armature) || !loose_joints(armature, None).is_empty()
    }

    pub(crate) fn has_loose_plates(armature: &Armature) -> bool {
        armature.plates().iter().any(|plate| plate.loose > STIFF)
    }

    /// Somewhere on the way to how everything swings a little later, from 0 to 1.
    pub(crate) fn toward(&self, other: &Self, part: f32) -> Self {
        let mut all = self.clone();
        if part <= 0.0 {
            return all;
        }
        for (name, trail) in &mut all.limbs {
            if let Some(next) = other.limbs.get(name) {
                trail.turn = trail.turn.slerp(next.turn, part);
            }
        }
        for (name, loose) in &mut all.plates {
            if let Some(next) = other.plates.get(name) {
                let [a, b] = [loose.shift, next.shift];
                loose.shift = Shift {
                    slide: a.slide.lerp(b.slide, part),
                    turn: a.turn.lerp(b.turn, part),
                    rise: a.rise + (b.rise - a.rise) * part,
                    swell: a.swell + (b.swell - a.swell) * part,
                };
            }
        }
        all
    }

    fn swing_limbs(
        &mut self,
        armature: &Armature,
        pose: &Pose,
        held: Option<JointId>,
        seconds: f32,
    ) -> bool {
        let old = std::mem::take(&mut self.limbs);
        let mut is_moving = false;
        let mut pose = pose.clone();
        for (joint, joints) in loose_joints(armature, held) {
            if joint == Armature::ROOT {
                continue;
            }
            // As far as it has come: the joints before this one have given already.
            let frames = armature.frames(&pose);
            let ends = armature.ends_beyond(joint.0);
            let (sum, count) = ends.fold((Vec3::ZERO, 0.0), |(sum, count), end| {
                (sum + frames[end].0, count + 1.0)
            });
            let home = sum / count;
            let name: Arc<str> = armature.name(joint).into();
            let mut end = Spring::follow(old.get(&name).map(|trail| trail.end), home);
            let loose = armature.joint_at_rest(joint).loose;
            let shares = (joints as f32 / JOINTS).max(1.0);
            end.swing(
                between(LIMB_PACE, loose) * shares,
                1.0 - (1.0 - between(LIMB_DAMPING, loose)) / shares.powf(0.25),
                seconds,
            );
            is_moving |= end.check();

            let bone = home - frames[joint.0].0;
            let given = bone.cross(end.away) / bone.length_squared().max(1e-9);
            let given = given / (1.0 + given.length() * shares / GIVE);
            let before = armature.outer_turn(&pose, &frames, joint.0);
            let turn = Quat::from_scaled_axis(before.inverse() * given);
            pose.bend(joint, (turn * pose.rotation(joint)).normalize());
            self.limbs.insert(name, Trail { end, turn });
        }
        is_moving
    }

    fn swing_plates(&mut self, armature: &Armature, flesh: &Field, seconds: f32) -> bool {
        let old = std::mem::take(&mut self.plates);
        let mut is_moving = false;
        let loose = armature.plates().iter().filter(|plate| plate.loose > STIFF);
        for (plate, posed) in loose.filter_map(|p| Some((p, flesh.plate(&p.name)?))) {
            let last = old.get(&plate.name).map(|loose| loose.spring);
            let mut spring = Spring::follow(last, posed.home.middle);
            spring.swing(
                between(PACE, plate.loose),
                between(DAMPING, plate.loose),
                seconds,
            );
            is_moving |= spring.check();

            let inside = posed.home.frame.inverse() * spring.away;
            let give = |x: f32, most: f32| x / (1.0 + x.abs() / most);
            let size = posed.radius.max(1e-6);
            let flat = inside.with_z(0.0);
            let slide = flat / (1.0 + flat.length() / (FARTHEST * size));
            let most = if inside.z > 0.0 && plate.is_buried() {
                OUTWARD_BURIED
            } else {
                OUTWARD
            };
            let rise = give(inside.z / plate.thickness, most);
            let shift = Shift {
                slide,
                turn: Vec3::Z * (TURN * slide.x / size),
                rise,
                swell: 0.0,
            };
            self.plates
                .insert(plate.name.clone(), Loose { spring, shift });
        }
        is_moving
    }

    /// Puts everything back where it belongs.
    pub fn stop(&mut self) {
        self.limbs.clear();
        self.plates.clear();
    }

    /// The pose with the give of its loose joints in it.
    pub fn pose(&self, armature: &Armature, pose: &Pose) -> Pose {
        let mut pose = pose.clone();
        for (name, trail) in &self.limbs {
            if let Some(joint) = armature.find(name) {
                pose.bend(joint, (trail.turn * pose.rotation(joint)).normalize());
            }
        }
        if self.limbs.is_empty() {
            return pose;
        }
        // Two tied hands swing together.
        armature.closed(&pose, None)
    }

    pub(crate) fn of(&self, plate: &str) -> Shift {
        self.plates
            .get(plate)
            .map_or_else(Shift::default, |loose| loose.shift)
    }
}

/// The joints where a limb can give, each after those before it, with how many there are
/// in its limb.
fn loose_joints(armature: &Armature, held: Option<JointId>) -> Vec<(JointId, usize)> {
    let count = armature.joints(&Pose::default()).len();
    let parent = |joint: JointId| armature.parent_of(joint);
    let mut is_loose: Vec<bool> = (0..count)
        .map(|i| {
            let joint = JointId(i);
            i > 0
                && armature.joint_at_rest(joint).loose > STIFF
                && !armature.is_belly(joint)
                && !armature.is_locked(joint)
                && armature.children(i) > 0
        })
        .collect();
    let mut firm = held.and_then(parent);
    while let Some(joint) = firm {
        is_loose[joint.0] = false;
        firm = parent(joint);
    }
    // From the body to each joint, and then to the farthest end from there.
    let mut joints: Vec<usize> = is_loose.iter().map(|is_loose| (*is_loose).into()).collect();
    let before = |i: usize| {
        let joint = JointId(i);
        parent(joint).filter(|_| !armature.is_sprout(joint))
    };
    for i in 1..count {
        joints[i] += before(i).map_or(0, |before| joints[before.0]);
    }
    for i in (1..count).rev() {
        if let Some(before) = before(i) {
            joints[before.0] = joints[before.0].max(joints[i]);
        }
    }
    let loose = (0..count).filter(|i| is_loose[*i]);
    loose.map(|i| (JointId(i), joints[i])).collect()
}

/// From the value for what is stiff to the one for what is loose.
fn between([stiff, limp]: [f32; 2], loose: f32) -> f32 {
    stiff + (limp - stiff) * loose.clamp(0.0, 1.0).sqrt()
}

impl Spring {
    /// The spring of the last frame, if there is one, once its home has moved. The thing
    /// itself stays behind.
    fn follow(last: Option<Self>, home: Vec3) -> Self {
        match last {
            Some(last) => Self {
                home,
                away: last.away + last.home - home,
                ..last
            },
            None => Self {
                home,
                away: Vec3::ZERO,
                speed: Vec3::ZERO,
            },
        }
    }

    /// Returns whether there is any swing left to see. If not, it stops where it belongs.
    fn check(&mut self) -> bool {
        let [near, slow] = STILL;
        let is_still = self.away.length() < near && self.speed.length() < slow;
        if is_still {
            (self.away, self.speed) = (Vec3::ZERO, Vec3::ZERO);
        }
        !is_still
    }

    /// Follows the exact path of a damped spring, so that long frames do no harm.
    fn swing(&mut self, pace: f32, damping: f32, seconds: f32) {
        let damping = damping.min(0.999);
        let fade = damping * pace;
        let swing = pace * (1.0 - damping * damping).sqrt();
        let (sin, cos) = (swing * seconds).sin_cos();
        let left = (-fade * seconds).exp();
        let push = (self.speed + self.away * fade) / swing;
        let away = (self.away * cos + push * sin) * left;
        self.speed = (push * cos - self.away * sin) * (swing * left) - away * fade;
        self.away = away;
    }
}
