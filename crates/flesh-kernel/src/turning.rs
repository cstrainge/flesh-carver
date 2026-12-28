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
        /// How far it gives to either side, like a knee.
        give: f32,
        /// How far the limb turns about itself, either way.
        twist: f32,
    },
    /// Any way within a cone, like a hip.
    Cone {
        /// From the middle of the cone to its edge.
        width: f32,
        /// Which way the middle of the cone leans, and how far from rest. Never so far
        /// that rest is not in it.
        way: f32,
        lean: f32,
        /// How far the limb turns about itself, either way. A forearm is a cone with hardly
        /// any width and a lot of this.
        twist: f32,
    },
}

/// How far off still counts as within a limit, so that a limb at its stop stays put.
const SLACK: f32 = 1e-5;

impl Turning {
    /// Nothing goes all the way around, or front and back would be the same.
    pub const FARTHEST: f32 = 175.0 / 180.0 * PI;
    /// The most that a hinge gives. Further to the side it would be another way to bend.
    pub const MOST_GIVE: f32 = 80.0 / 180.0 * PI;

    /// The same with numbers that make sense.
    pub fn tidy(self) -> Self {
        let sane = |x: f32| if x.is_finite() { x } else { 0.0 };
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
            } => Self::Hinge {
                give: sane(give).clamp(0.0, Self::MOST_GIVE),
                twist: sane(twist).clamp(0.0, Self::FARTHEST),
                way: around(way),
                range: [
                    sane(range[0]).clamp(-Self::FARTHEST, 0.0),
                    sane(range[1]).clamp(0.0, Self::FARTHEST),
                ],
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
                    twist: sane(twist).clamp(0.0, Self::FARTHEST),
                }
            }
        }
    }

    /// The same for the joint on the other side of the body.
    pub fn mirrored(mut self) -> Self {
        if let Self::Hinge { way, .. } | Self::Cone { way, .. } = &mut self {
            *way = -*way;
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

/// The nearest rotation that a hinge can make. `toward` is where the limb goes as it closes.
fn within_hinge(rotation: Quat, plane: [Vec3; 2], range: [f32; 2], give: f32, twist: f32) -> Quat {
    let [along, _] = plane;
    let [bent, aside] = hinged(rotation * along, plane);
    let turned = untwisted(rotation, along, hinge_swing([bent, aside], plane));
    let turned = Quat::from_axis_angle(along, turned.clamp(-twist, twist));
    let held = hinge_swing([stop(range, bent), aside.clamp(-give, give)], plane) * turned;
    if held.angle_between(rotation) < SLACK {
        rotation
    } else {
        held.normalize()
    }
}

/// The nearest rotation that keeps a limb in a cone.
fn within_cone(rotation: Quat, along: Vec3, middle: Vec3, width: f32, twist: f32) -> Quat {
    let now = rotation * along;
    let swing = Quat::from_rotation_arc(along, now);
    let turned = untwisted(rotation, along, swing);
    let away = middle.angle_between(now);
    let is_in = away <= width + SLACK;
    if is_in && turned.abs() <= twist + SLACK {
        return rotation;
    }
    let swing = if is_in {
        swing
    } else {
        let axis = middle.cross(now).try_normalize();
        let axis = axis.unwrap_or_else(|| middle.any_orthonormal_vector());
        Quat::from_rotation_arc(along, Quat::from_axis_angle(axis, width) * middle)
    };
    let turned = Quat::from_axis_angle(along, turned.clamp(-twist, twist));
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
            Turning::Hinge { give, twist, .. } if give.max(twist) > 0.0 => None,
            _ => self.hinge(joint),
        }
    }

    /// How far a turn of a joint twists the limb beyond it about itself.
    pub fn twist(&self, joint: JointId, bend: Quat) -> f32 {
        let [along, _] = self.limb_beyond(joint);
        let now = bend * along;
        let swing = match self.turning(joint) {
            Turning::Hinge { way, .. } => {
                let plane = [along, self.toward(joint, way)];
                hinge_swing(hinged(now, plane), plane)
            }
            _ => Quat::from_rotation_arc(along, now),
        };
        untwisted(bend, along, swing)
    }

    /// Whether a joint can turn this way in a pose, with its limits and its flesh.
    pub fn allows(&self, pose: &Pose, joint: JointId, bend: Quat) -> bool {
        !self.is_locked(joint) && self.held_in(pose, joint.0, bend).angle_between(bend) < 2e-3
    }

    /// The nearest turn that a joint can make.
    pub(crate) fn limited(&self, joint: JointId, bend: Quat) -> Quat {
        match self.turning(joint) {
            Turning::Free | Turning::Locked => bend,
            Turning::Hinge {
                way,
                range,
                give,
                twist,
            } => {
                let [along, _] = self.limb_beyond(joint);
                let toward = self.toward(joint, way);
                within_hinge(bend, [along, toward], range, give, twist)
            }
            Turning::Cone {
                width,
                way,
                lean,
                twist,
            } => {
                let [along, _] = self.limb_beyond(joint);
                let middle = along * lean.cos() + self.toward(joint, way) * lean.sin();
                within_cone(bend, along, middle, width, twist)
            }
        }
    }
}
