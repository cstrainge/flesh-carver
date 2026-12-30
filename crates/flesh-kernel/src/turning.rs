//! How far joints turn, and which way.

use std::f32::consts::{PI, TAU};

use glam::{Quat, Vec3};

use crate::{Armature, JointId, Pose, capsule::square_front};

/// How a joint turns. Angles are in radians.
///
/// Directions are told from the limb beyond the joint at rest: 0 is its front, and
/// they go around it from there. They keep their meaning when the limb is reshaped.
///
/// Every joint can be as it is at rest, whatever this says.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Turning {
    /// Any way, as far as it likes.
    #[default]
    Free,
    /// Not at all. It stays the way it is in the pose, and what is on both sides of it
    /// is one solid piece.
    Locked,
    /// One way, like an elbow.
    Hinge {
        /// Which way the limb goes when the joint closes.
        way: f32,
        /// How far it opens and closes from rest. The first is never above 0, and the
        /// second never below.
        range: [f32; 2],
        /// How far it gives to the sides, like a knee. The first is never above 0 and the
        /// second never below. A wrist goes further away from the thumb than toward it.
        give: [f32; 2],
        /// How far the limb turns about itself, one way and the other, just like that.
        twist: [f32; 2],
        /// Whether the bend turns along with the twist, like a wrist: a hand that is turned
        /// over still bends toward its palm. Otherwise the limb only turns about itself
        /// and bends the same way as before, like an elbow.
        follows: bool,
    },
    /// Any way within a cone, like a hip.
    Cone {
        /// From the middle of the cone to its edge.
        width: f32,
        /// Which way the middle of the cone leans, and how far from rest. Never so far
        /// that rest is not in it.
        way: f32,
        lean: f32,
        /// How far the limb turns about itself, one way and the other. A forearm is a cone
        /// with hardly any width and a lot of this.
        twist: [f32; 2],
    },
}

/// How far off still counts as within a limit, so that a limb at its stop stays put.
const SLACK: f32 = 1e-5;

impl Turning {
    /// Nothing goes all the way around, or front and back would be the same.
    pub const FARTHEST: f32 = 175.0 / 180.0 * PI;
    /// The most that a hinge gives. Further to the side it would be another way to bend.
    pub const MOST_GIVE: f32 = 80.0 / 180.0 * PI;

    /// As far one way as the other.
    pub const fn even(angle: f32) -> [f32; 2] {
        [-angle, angle]
    }

    /// The same with numbers that make sense.
    pub fn tidy(self) -> Self {
        let sane = |x: f32| if x.is_finite() { x } else { 0.0 };
        let ends = |[least, most]: [f32; 2], far: f32| {
            [sane(least).clamp(-far, 0.0), sane(most).clamp(0.0, far)]
        };
        let around = |way: f32| {
            let way = sane(way);
            // Straight back is the same either way, and would go back and forth.
            if way.abs() <= PI {
                way
            } else {
                (way - TAU * (way / TAU).round()).clamp(-PI, PI)
            }
        };
        match self {
            Self::Free | Self::Locked => self,
            Self::Hinge {
                way,
                range,
                give,
                twist,
                follows,
            } => Self::Hinge {
                follows,
                give: ends(give, Self::MOST_GIVE),
                twist: ends(twist, Self::FARTHEST),
                way: around(way),
                range: ends(range, Self::FARTHEST),
            },
            Self::Cone {
                width,
                way,
                lean,
                twist,
            } => {
                let width = sane(width).clamp(0.0, Self::FARTHEST);
                Self::Cone {
                    width,
                    way: around(way),
                    lean: sane(lean).clamp(0.0, width),
                    twist: ends(twist, Self::FARTHEST),
                }
            }
        }
    }

    /// The same for the joint on the other side of the body.
    pub fn mirrored(mut self) -> Self {
        // What was one side is the other one there.
        let swap = |[least, most]: [f32; 2]| [-most, -least];
        if let Self::Hinge { give, .. } = &mut self {
            *give = swap(*give);
        }
        if let Self::Hinge { way, twist, .. } | Self::Cone { way, twist, .. } = &mut self {
            *way = -*way;
            *twist = swap(*twist);
        }
        self.tidy()
    }
}

/// A joint that bends one way, like an elbow.
#[derive(Clone, Copy, Debug)]
pub struct Hinge {
    pub joint: JointId,
    /// Unit axis at rest. Positive angles close the joint.
    pub axis: Vec3,
    /// How far it opens and closes from rest, in radians.
    pub range: [f32; 2],
}

impl Hinge {
    /// The angle of a rotation about the hinge's axis.
    pub fn angle(&self, rotation: Quat) -> f32 {
        let half = rotation.xyz().dot(self.axis).atan2(rotation.w);
        // The same rotation can be written with either sign.
        let angle = 2.0 * half;
        angle - TAU * (angle / TAU).round()
    }
}

/// Takes what a limb is turned about itself out of a rotation.
fn untwisted(rotation: Quat, along: Vec3, swing: Quat) -> f32 {
    let twist = swing.inverse() * rotation;
    let angle = 2.0 * twist.xyz().dot(along).atan2(twist.w);
    angle - TAU * (angle / TAU).round()
}

/// The nearer of two stops for an angle that is between neither. It may have gone past half
/// a turn.
fn stop([open, closed]: [f32; 2], angle: f32) -> f32 {
    if (open..=closed).contains(&angle) {
        return angle;
    }
    let away = |stop: f32| {
        let away = (angle - stop).abs();
        away.min(TAU - away)
    };
    if away(open) < away(closed) {
        open
    } else {
        closed
    }
}

/// How far a hinge is bent, and how far to the side of it.
fn hinged(now: Vec3, [along, toward]: [Vec3; 2]) -> [f32; 2] {
    let axis = along.cross(toward).normalize();
    let bent = now.dot(toward).atan2(now.dot(along));
    [bent, now.dot(axis).clamp(-1.0, 1.0).asin()]
}

/// The other way around.
fn hinge_swing([bent, aside]: [f32; 2], [along, toward]: [Vec3; 2]) -> Quat {
    let axis = along.cross(toward).normalize();
    Quat::from_axis_angle(axis, bent) * Quat::from_axis_angle(-toward, aside)
}

/// How far a hinge is bent, how far to the side of that, and how far it is twisted.
/// `follows` is as in [`Turning::Hinge`].
fn hinge_parts(rotation: Quat, plane: [Vec3; 2], follows: bool) -> [f32; 3] {
    let [along, toward] = plane;
    if !follows {
        let [bent, aside] = hinged(rotation * along, plane);
        let twist = untwisted(rotation, along, hinge_swing([bent, aside], plane));
        return [bent, aside, twist];
    }
    // It twists first, then it leans aside, and then it bends about its own axis, which
    // the bend leaves where it is.
    let axis = along.cross(toward).normalize();
    let now = rotation * axis;
    let aside = (-now.dot(along)).clamp(-1.0, 1.0).asin();
    let twist = (-now.dot(toward)).atan2(now.dot(axis));
    let before = Quat::from_axis_angle(along, twist) * Quat::from_axis_angle(-toward, aside);
    [untwisted(rotation, axis, before), aside, twist]
}

/// The other way around.
fn hinge_turn([bent, aside, twist]: [f32; 3], plane: [Vec3; 2], follows: bool) -> Quat {
    let [along, toward] = plane;
    let twist = Quat::from_axis_angle(along, twist);
    if !follows {
        return hinge_swing([bent, aside], plane) * twist;
    }
    let axis = along.cross(toward).normalize();
    twist * Quat::from_axis_angle(-toward, aside) * Quat::from_axis_angle(axis, bent)
}

/// The nearest rotation that a hinge can make. `toward` is where the limb goes as it closes.
fn within_hinge(
    rotation: Quat,
    plane: [Vec3; 2],
    range: [f32; 2],
    [give, twist]: [[f32; 2]; 2],
    follows: bool,
) -> Quat {
    let [bent, aside, turned] = hinge_parts(rotation, plane, follows);
    let parts = [
        stop(range, bent),
        aside.clamp(give[0], give[1]),
        stop(twist, turned),
    ];
    let held = hinge_turn(parts, plane, follows);
    if held.angle_between(rotation) < SLACK {
        rotation
    } else {
        held.normalize()
    }
}

/// The nearest rotation that keeps a limb in a cone.
fn within_cone(rotation: Quat, along: Vec3, middle: Vec3, width: f32, twist: [f32; 2]) -> Quat {
    let now = rotation * along;
    let swing = Quat::from_rotation_arc(along, now);
    let turned = untwisted(rotation, along, swing);
    let away = middle.angle_between(now);
    let is_in = away <= width + SLACK;
    let twists = (twist[0] - SLACK..=twist[1] + SLACK).contains(&turned);
    if is_in && twists {
        return rotation;
    }
    let swing = if is_in {
        swing
    } else {
        let axis = middle.cross(now).try_normalize();
        let axis = axis.unwrap_or_else(|| middle.any_orthonormal_vector());
        Quat::from_rotation_arc(along, Quat::from_axis_angle(axis, width) * middle)
    };
    let turned = Quat::from_axis_angle(along, stop(twist, turned));
    (swing * turned).normalize()
}

impl Armature {
    /// How a joint turns.
    ///
    /// # Panics
    ///
    /// If `joint` belongs to another armature and does not exist here.
    pub fn turning(&self, joint: JointId) -> Turning {
        self.joint_at_rest(joint).turning
    }

    pub fn is_locked(&self, joint: JointId) -> bool {
        self.turning(joint) == Turning::Locked
    }

    /// Whether anything is beyond a joint that it could turn.
    pub fn turns(&self, joint: JointId) -> bool {
        !self.is_belly(joint) && self.has_beyond(joint.0)
    }

    /// The joint that has to move for this one to move without breaking a
    /// [locked](Turning::Locked) piece apart: the first one of the piece it is in, or
    /// the joint itself.
    pub fn start_of_piece(&self, joint: JointId) -> JointId {
        let (mut at, mut piece) = (joint, joint);
        while let Some(parent) = self.parent_of(at) {
            if self.is_locked(parent) {
                piece = parent;
            } else if !self.is_belly(parent) {
                break;
            }
            // A belly is part of the bone it lies on, so look past it.
            at = parent;
        }
        piece
    }

    /// Which of these joints have to be [locked](Turning::Locked) to make them one solid
    /// piece. The outermost of them still turn, so that what is beyond can move.
    pub fn joints_between(&self, joints: &[JointId]) -> Vec<JointId> {
        let way_in = |joint: JointId| {
            let mut way: Vec<_> =
                std::iter::successors(Some(joint), |joint| self.parent_of(*joint)).collect();
            way.reverse();
            way
        };
        let ways: Vec<_> = joints.iter().map(|joint| way_in(*joint)).collect();
        let Some(first) = ways.first() else {
            return Vec::new();
        };
        // Up to where they part.
        let shared = (0..first.len())
            .take_while(|i| ways.iter().all(|way| way.get(*i) == first.get(*i)))
            .count();
        let mut between = Vec::new();
        for way in &ways {
            let inner = &way[shared.saturating_sub(1)..way.len() - 1];
            for joint in inner.iter().filter(|joint| !self.is_belly(**joint)) {
                if !between.contains(joint) {
                    between.push(*joint);
                }
            }
        }
        between
    }

    /// The way that the limb beyond a joint goes at rest, and its front.
    pub fn limb_beyond(&self, joint: JointId) -> [Vec3; 2] {
        let at = |i: usize| self.joint_at_rest(JointId(i)).position;
        let from = at(joint.0);
        let ends: Vec<_> = self.ends_beyond(joint.0).collect();
        let ways = ends.iter().map(|end| (at(*end) - from).normalize_or_zero());
        let along = ways.clone().sum::<Vec3>().try_normalize();
        let along = along.or_else(|| ways.into_iter().find(|way| *way != Vec3::ZERO));
        // Only limbs on its side. Go by the bone that leads here.
        let before = || (from - at(self.parent_of(joint)?.0)).try_normalize();
        let along = along.or_else(before).unwrap_or(Vec3::Y);
        let bone = ends.first().map_or(joint, |end| JointId(*end));
        let front = self.bone(bone).map_or(Vec3::Z, |bone| bone.front);
        [along, square_front(front, along)]
    }

    /// The number for a direction at a joint, as [`Turning`] counts them. `toward` is at
    /// rest.
    pub fn way_toward(&self, joint: JointId, toward: Vec3) -> f32 {
        let [along, front] = self.limb_beyond(joint);
        toward.dot(along.cross(front)).atan2(toward.dot(front))
    }

    /// The direction for a number, at rest.
    pub fn toward(&self, joint: JointId, way: f32) -> Vec3 {
        let [along, front] = self.limb_beyond(joint);
        front * way.cos() + along.cross(front) * way.sin()
    }

    /// The hinge at a joint, if it turns like one.
    pub fn hinge(&self, joint: JointId) -> Option<Hinge> {
        let Turning::Hinge { way, range, .. } = self.turning(joint) else {
            return None;
        };
        let [along, _] = self.limb_beyond(joint);
        Some(Hinge {
            joint,
            axis: along.cross(self.toward(joint, way)).normalize(),
            range,
        })
    }

    /// The same, if it has no other way to turn at all.
    pub(crate) fn strict_hinge(&self, joint: JointId) -> Option<Hinge> {
        match self.turning(joint) {
            Turning::Hinge { give, twist, .. } if give != [0.0; 2] || twist != [0.0; 2] => None,
            _ => self.hinge(joint),
        }
    }

    /// How far a turn of a joint twists the limb beyond it about itself.
    pub fn twist(&self, joint: JointId, bend: Quat) -> f32 {
        let [along, _] = self.limb_beyond(joint);
        if let Some((plane, follows)) = self.hinge_plane(joint) {
            let [.., twist] = hinge_parts(bend, plane, follows);
            return twist;
        }
        untwisted(bend, along, Quat::from_rotation_arc(along, bend * along))
    }

    /// The joints that a pose turns further than the body lets them, with how far it asks for and
    /// how far they get.
    pub fn cut_short(&self, pose: &Pose) -> Vec<(JointId, [Quat; 2])> {
        let settled = self.settled(pose);
        let joints = self.joints(pose).into_iter().map(|(joint, _)| joint);
        let turns = joints.map(|joint| (joint, [pose, &settled].map(|pose| pose.rotation(joint))));
        turns
            .filter(|(_, [asked, got])| asked.angle_between(*got) > 0.5_f32.to_radians())
            .collect()
    }

    /// How far a turn of a joint goes in terms of other limits than its own: how far it is
    /// bent, how far to the side of that, and how far it is twisted. A cone has no side, and
    /// its bend is told from its middle. Without limits there is nothing to tell it from.
    pub fn turn_parts(&self, joint: JointId, bend: Quat, limits: Turning) -> [f32; 3] {
        let [along, _] = self.limb_beyond(joint);
        match limits {
            Turning::Free | Turning::Locked => [0.0; 3],
            Turning::Hinge {
                way,
                twist,
                follows,
                ..
            } => {
                let plane = [along, self.toward(joint, way)];
                hinge_parts(bend, plane, follows && twist != [0.0; 2])
            }
            Turning::Cone { way, lean, .. } => {
                let middle = along * lean.cos() + self.toward(joint, way) * lean.sin();
                let now = bend * along;
                let twist = untwisted(bend, along, Quat::from_rotation_arc(along, now));
                [middle.angle_between(now), 0.0, twist]
            }
        }
    }

    /// Which way a hinge bends, and whether that turns along with its twist.
    pub(crate) fn hinge_plane(&self, joint: JointId) -> Option<([Vec3; 2], bool)> {
        let Turning::Hinge {
            way,
            twist,
            follows,
            ..
        } = self.turning(joint)
        else {
            return None;
        };
        let [along, _] = self.limb_beyond(joint);
        Some((
            [along, self.toward(joint, way)],
            follows && twist != [0.0; 2],
        ))
    }

    /// How a joint's twist turns the way that it bends.
    pub fn wound_bend(&self, joint: JointId, bend: Quat) -> Quat {
        match self.hinge_plane(joint) {
            Some(([along, _], true)) => Quat::from_axis_angle(along, self.twist(joint, bend)),
            _ => Quat::IDENTITY,
        }
    }

    /// A turn of a joint, bent further, leaned further to the side of that and twisted
    /// further. It may be more than the joint can do.
    pub fn turned_further(&self, joint: JointId, bend: Quat, by: [f32; 3]) -> Quat {
        let [bent, aside, twist] = by;
        if let Some((plane, follows)) = self.hinge_plane(joint) {
            let [was_bent, was_aside, was_twisted] = hinge_parts(bend, plane, follows);
            let parts = [was_bent + bent, was_aside + aside, was_twisted + twist];
            return hinge_turn(parts, plane, follows).normalize();
        }
        let [along, front] = self.limb_beyond(joint);
        let more = Quat::from_axis_angle(along.cross(front).normalize(), bent)
            * Quat::from_axis_angle(-front, aside)
            * Quat::from_axis_angle(along, twist);
        (bend * more).normalize()
    }

    /// Whether a joint can turn this way in a pose, with its limits and its flesh.
    pub fn allows(&self, pose: &Pose, joint: JointId, bend: Quat) -> bool {
        !self.is_locked(joint) && self.held_in(pose, joint.0, bend).angle_between(bend) < 2e-3
    }

    /// The nearest turn that a joint can make.
    pub(crate) fn limited(&self, joint: JointId, bend: Quat) -> Quat {
        let turning = self.turning(joint);
        if matches!(turning, Turning::Free | Turning::Locked) {
            return bend;
        }
        let [along, front] = self.limb_beyond(joint);
        let toward = |way: f32| front * way.cos() + along.cross(front) * way.sin();
        match turning {
            Turning::Free | Turning::Locked => bend,
            Turning::Hinge {
                way,
                range,
                give,
                twist,
                follows,
            } => {
                let plane = [along, toward(way)];
                within_hinge(
                    bend,
                    plane,
                    range,
                    [give, twist],
                    follows && twist != [0.0; 2],
                )
            }
            Turning::Cone {
                width,
                way,
                lean,
                twist,
            } => {
                let middle = along * lean.cos() + toward(way) * lean.sin();
                within_cone(bend, along, middle, width, twist)
            }
        }
    }
}
