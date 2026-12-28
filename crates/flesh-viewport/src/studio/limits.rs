//! Locks joints, and sets how far they turn and which way.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};

use flesh_kernel::{Armature, JointId, Pose, Quat, Turning, Vec3};

use super::{
    Part, Studio,
    select::{SHAKE, height_at, length, minus, plus},
};
use crate::{OrbitCamera, Tool};

/// How big the dial is, in window heights.
const DIAL: f32 = 0.12;
/// How far out the marks are that would lie on each other, relative to that.
const OPEN: f32 = 0.78;
const RING: f32 = 0.5;
/// Where the ring for twisting is on the limb, and how big.
const TWIST_AT: f32 = 1.3;
const TWIST: f32 = 0.4;
/// How far out the handles are that bend a limb, and how far from the limb.
const BEND_AT: f32 = 1.25;
const BESIDE: f32 = 35.0 / 180.0 * PI;
/// How far to either side of the limb their arcs go.
const ARC: f32 = 75.0 / 180.0 * PI;
/// A joint with less room than this cannot be turned by hand.
const STUCK: f32 = 2.0 / 180.0 * PI;
/// How far a new cone lets a limb twist, and how far it goes about itself or to the side
/// once that is unlocked.
const NEW_TWIST: f32 = FRAC_PI_4;
const NEW_GIVE: f32 = PI / 9.0;
/// The least that a new cone lets a joint swing, and that a new hinge closes.
const NEW_CONE: f32 = PI / 3.0;
const NEW_HINGE: f32 = 140.0 / 180.0 * PI;
/// How far a joint on the side of the body goes back and forth to begin with.
const NEW_SWING: [f32; 2] = [-FRAC_PI_4, 2.0 * FRAC_PI_4];
/// The least bend that tells which way a joint goes.
const BENT: f32 = 0.15;
/// The same for one that is about to get a limit where it is.
const BENT_BY_HAND: f32 = 3.0 / 180.0 * PI;
/// How close to its limit a joint counts as being there. More than the half degree that a
/// limit is rounded by.
const AT_STOP: f32 = 1.0 / 180.0 * PI;
/// How far a handle would turn a limb in the hint of what it does.
const GHOST: f32 = 35.0 / 180.0 * PI;
/// How far beyond a handle the lock is that shows that it goes no further.
const BEYOND: f32 = 14.0 / 180.0 * PI;
/// How close a direction has to be to straight or diagonal to stick to it.
const STICKY: f32 = 4.0 / 180.0 * PI;
/// How much a mark would rather stay on its side of the dial than jump to the other when
/// that is as close on the image, in window heights per radian.
const STAY: f32 = 0.01;

/// The ways a joint can turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Free,
    Cone,
    Hinge,
    Locked,
}

/// A mark on the dial that can be dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnGrip {
    /// Where a hinge stops when it opens, and when it closes.
    Open,
    Closed,
    /// Which way a hinge bends.
    Way,
    /// How wide a cone is.
    Edge,
    /// Which way a cone leans.
    Middle,
    /// How far a hinge gives to the side.
    Aside,
    /// How far the limb turns about itself.
    Spin,
    /// These change the pose and not the limits: they bend the limb forward and back or to
    /// the side, and turn it about itself.
    Nod,
    Sway,
    Twist,
}

impl TurnGrip {
    fn poses(self) -> bool {
        matches!(self, Self::Nod | Self::Sway | Self::Twist)
    }
}

/// Where a joint is now, to make that its limit or to let it go further.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stop {
    /// Which way it was turned: one of the grips that pose.
    pub way: TurnGrip,
    pub angle: f32,
    /// Whether that is as far as its limits let it go already.
    pub is_limit: bool,
    /// Which end of a hinge that is.
    is_back: bool,
}

/// How far a joint goes, each way that it can.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Room {
    /// How far a hinge opens and closes from rest.
    Back,
    Forward,
    /// How wide a cone is.
    Around,
    /// How far the limb turns about itself, either way.
    Twist,
    /// How far a hinge gives, to either side.
    Aside,
    /// How far its limb glides over the body, in meters.
    Glide,
}

impl Room {
    pub const ALL: [Self; 6] = [
        Self::Back,
        Self::Forward,
        Self::Around,
        Self::Aside,
        Self::Twist,
        Self::Glide,
    ];
}

/// The limits of a joint on the image, in window heights.
pub struct TurnDial {
    pub middle: [f32; 2],
    pub is_cone: bool,
    /// Where the tip of the limb can go: from one stop of a hinge to the other, or once
    /// around the edge of a cone.
    pub edge: Vec<[f32; 2]>,
    /// The way that the limb goes now.
    pub needle: [f32; 2],
    /// Around the limb, to turn a hinge.
    pub ring: Vec<[f32; 2]>,
    /// Around the limb further out, as far as it can twist.
    pub twist: Vec<[f32; 2]>,
    /// The ways of the handles that bend the limb forward and back, and to the side.
    pub bends: Vec<(TurnGrip, Vec<[f32; 2]>)>,
    /// Where to show a lock for each way that it cannot turn.
    pub stuck: Vec<[f32; 2]>,
    pub grips: Vec<(TurnGrip, [f32; 2])>,
}

/// A mark in the hand.
pub(super) struct TurnGrab {
    joint: JointId,
    grip: TurnGrip,
    /// The pose to go back to. The limb shows the limit while it is dragged.
    pose: Pose,
    from: [f32; 2],
    /// From the pointer to the mark.
    hold: [f32; 2],
    /// Which part of a cone's edge is in the hand.
    way: f32,
    has_moved: bool,
}

/// A joint as the dial sees it.
struct Pivot<'a> {
    armature: &'a Armature,
    joint: JointId,
    at: Vec3,
    /// How the body before it is turned.
    turn: Quat,
    along: Vec3,
    /// How the twist of the joint turns the way that it bends.
    wound: Quat,
    camera: &'a OrbitCamera,
    size: f32,
}

impl Pivot<'_> {
    /// The direction at rest that is this far from the limb.
    fn tilted(&self, way: f32, angle: f32) -> Vec3 {
        let toward = self.armature.toward(self.joint, way);
        self.wound * (self.along * angle.cos() + toward * angle.sin())
    }

    fn place(&self, direction: Vec3, out: f32) -> [f32; 2] {
        let to = self.at + self.turn * direction * (out * self.size);
        self.camera.locate(to)
    }

    /// The mark for the limb twisted `by` further than it is `now`.
    fn twisted(&self, now: Quat, by: f32) -> [f32; 2] {
        let front = self.armature.toward(self.joint, 0.0);
        let out = Quat::from_axis_angle(self.along, by) * front;
        self.place(now * (TWIST_AT * self.along + TWIST * out), 1.0)
    }

    /// The mark for how far a hinge gives to the side.
    fn aside(&self, way: f32, give: f32) -> [f32; 2] {
        self.place(self.tilted(way + FRAC_PI_2, give), BEND_AT)
    }

    /// The angle whose mark is nearest to a point of the image. Starts from the one it
    /// has, because both sides of a dial can lie on the same spot.
    fn nearest(
        &self,
        to: [f32; 2],
        now: f32,
        angles: impl Iterator<Item = f32>,
        mark: impl Fn(f32) -> [f32; 2],
    ) -> f32 {
        let cost = |angle: f32| {
            let apart = (angle - now).abs();
            length(minus(mark(angle), to)) + STAY * apart.min((TAU - apart).abs())
        };
        let costs = angles.map(|angle| (angle, cost(angle)));
        let nearest = costs.min_by(|a, b| a.1.total_cmp(&b.1));
        nearest.map_or(now, |(angle, _)| angle)
    }
}

fn degrees(from: i32, to: i32) -> impl Iterator<Item = f32> {
    (from..=to).map(|angle| (angle as f32).to_radians())
}

/// Sticks to eighths of a turn.
fn sticky(way: f32) -> f32 {
    let eighth = (way / FRAC_PI_4).round() * FRAC_PI_4;
    if (way - eighth).abs() < STICKY {
        eighth
    } else {
        way
    }
}

impl Studio {
    /// The handle whose limits are to be set when this one was touched: itself, or the one
    /// before the end of a limb. `None` if nothing turns there.
    pub fn turning_handle(&self, handle: usize) -> Option<usize> {
        let mut joint = self.handles.get(handle)?.joint;
        while !self.armature.turns(joint) || !self.points.contains(&joint) {
            joint = self.armature.parent_of(joint)?;
        }
        self.handles.iter().position(|h| h.joint == joint)
    }

    /// Whether a handle's joint has anything beyond it that it turns.
    pub fn turns(&self, handle: usize) -> bool {
        self.armature.turns(self.handles[handle].joint)
    }

    pub fn turning(&self, handle: usize) -> Turning {
        self.armature.turning(self.handles[handle].joint)
    }

    pub fn turning_kind(&self, handle: usize) -> Kind {
        match self.turning(handle) {
            Turning::Free => Kind::Free,
            Turning::Locked => Kind::Locked,
            Turning::Hinge { .. } => Kind::Hinge,
            Turning::Cone { .. } => Kind::Cone,
        }
    }

    /// Where the locked joints are.
    pub fn locks(&self) -> Vec<Vec3> {
        let locked = self.handles.iter();
        let locked = locked.filter(|handle| {
            let is_locked = self.armature.is_locked(handle.joint);
            is_locked && self.armature.turns(handle.joint) && self.shows_joint(handle.joint)
        });
        locked.map(|handle| handle.position).collect()
    }

    /// Whether pulling a handle with Pose cannot move it, because all before it is locked.
    pub fn is_stuck(&self, handle: usize) -> bool {
        let joint = self.handles[handle].joint;
        joint != Armature::ROOT && !self.armature.can_reach(joint)
    }

    /// Whether the dial shows the limits to drag, and not the handles that pose the limb.
    pub fn sets_limits(&self) -> bool {
        self.sets_limits
    }

    pub fn set_sets_limits(&mut self, sets_limits: bool) {
        self.sets_limits = sets_limits;
    }

    /// The limits to look at and change. What is free is a hinge that goes nearly all the
    /// way around, so that every joint has the same ones.
    fn limits(&self, handle: usize) -> Turning {
        match self.turning(handle) {
            Turning::Free => Turning::Hinge {
                way: self.new_way(self.handles[handle].joint),
                range: [-Turning::FARTHEST, Turning::FARTHEST],
                give: Turning::MOST_GIVE,
                twist: Turning::FARTHEST,
                follows: true,
            },
            Turning::Locked => Turning::Hinge {
                way: self.new_way(self.handles[handle].joint),
                range: [0.0; 2],
                give: 0.0,
                twist: 0.0,
                follows: true,
            },
            turning => turning,
        }
    }

    /// Which way a new hinge would bend.
    fn new_way(&self, joint: JointId) -> f32 {
        match self.new_hinge(joint) {
            Turning::Hinge { way, .. } => way,
            _ => 0.0,
        }
    }

    /// Whether a joint cannot bend forward and back, bend to the side, or twist.
    pub fn locked_ways(&self, handle: usize) -> [bool; 3] {
        let none = |room: f32| room < 1e-3;
        match self.turning(handle) {
            Turning::Free => [false; 3],
            Turning::Locked => [true; 3],
            Turning::Hinge {
                range, give, twist, ..
            } => [none(range[1] - range[0]), none(give), none(twist)],
            Turning::Cone { width, twist, .. } => [none(width), none(width), none(twist)],
        }
    }

    /// Where a joint is on the way that it was turned last, or else the way that it is turned
    /// the most. `None` if it is at rest and was not just brought there, or is locked.
    pub fn stop(&self, handle: usize) -> Option<Stop> {
        let joint = self.handles[handle].joint;
        if !self.armature.turns(joint) || self.armature.is_locked(joint) {
            return None;
        }
        let last = self.last_turn.filter(|(turned, ..)| *turned == joint);
        let limits = self.limits_from(handle, last.map(|(_, way, _)| way));
        let turn = self.armature.settled(&self.pose).rotation(joint);
        let parts = self.armature.turn_parts(joint, turn, limits);
        let ways = [TurnGrip::Nod, TurnGrip::Sway, TurnGrip::Twist];
        let is_cone = matches!(limits, Turning::Cone { .. });
        let (way, angle, is_back) = match last {
            // Around a cone it is all the same.
            Some((_, TurnGrip::Sway, _)) if is_cone => (TurnGrip::Nod, parts[0], false),
            Some((_, way, is_back)) => {
                let angle = parts[ways.iter().position(|other| *other == way)?];
                let is_at_rest = angle.abs() < BENT_BY_HAND;
                (way, angle, if is_at_rest { is_back } else { angle < 0.0 })
            }
            None => {
                let most = ways.into_iter().zip(parts);
                let (way, angle) = most.max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))?;
                if angle.abs() < BENT_BY_HAND {
                    return None;
                }
                (way, angle, angle < 0.0)
            }
        };
        let [limit, most] = match (limits, way) {
            (Turning::Hinge { range, .. }, TurnGrip::Nod) => {
                [range[usize::from(!is_back)].abs(), Turning::FARTHEST]
            }
            (Turning::Hinge { give, .. }, TurnGrip::Sway) => [give, Turning::MOST_GIVE],
            (Turning::Cone { width, .. }, TurnGrip::Nod) => [width, Turning::FARTHEST],
            (Turning::Hinge { twist, .. } | Turning::Cone { twist, .. }, _) => {
                [twist, Turning::FARTHEST]
            }
            (Turning::Free | Turning::Locked, _) => return None,
        };
        // The end of a hinge that it is not at can be at rest, but never past it.
        let angle = match (way, is_back) {
            (TurnGrip::Nod, true) => (-angle).max(0.0),
            (TurnGrip::Nod, false) => angle.max(0.0),
            _ => angle.abs(),
        };
        // Nobody brings a joint back to rest by hand to the degree.
        let angle = if angle < BENT_BY_HAND { 0.0 } else { angle };
        Some(Stop {
            way,
            angle,
            is_limit: !self.pose.is_broken(joint)
                && limit < most - AT_STOP
                && angle > limit - AT_STOP,
            is_back,
        })
    }

    /// The limits to change by posing. A joint without any gets a hinge that bends the way
    /// that its handles do, or the way that it was pulled.
    fn limits_from(&self, handle: usize, turned: Option<TurnGrip>) -> Turning {
        let mut limits = self.limits(handle);
        if self.turning(handle) == Turning::Free
            && turned.is_some()
            && let Turning::Hinge { way, .. } = &mut limits
        {
            *way = 0.0;
        }
        limits
    }

    /// Makes the way that a joint is posed now the farthest that it goes that way. Returns
    /// false if the creature's file keeps it from changing.
    pub fn stop_here(&mut self, handle: usize) -> bool {
        let Some(stop) = self.stop(handle) else {
            return true;
        };
        // Numbers that are easy to read in the file.
        let angle = stop.angle.to_degrees().round().to_radians();
        let changed = self.set_stop(handle, stop, angle);
        if changed && self.is_broken(handle) {
            self.heal(handle);
        }
        changed
    }

    /// Takes away the limit that a joint is at. The others stay. Returns false if the
    /// creature's file keeps it from changing.
    pub fn go_further(&mut self, handle: usize) -> bool {
        let Some(stop) = self.stop(handle).filter(|stop| stop.is_limit) else {
            return true;
        };
        let most = match stop.way {
            TurnGrip::Sway => Turning::MOST_GIVE,
            _ => Turning::FARTHEST,
        };
        self.set_stop(handle, stop, most)
    }

    fn set_stop(&mut self, handle: usize, stop: Stop, angle: f32) -> bool {
        let joint = self.handles[handle].joint;
        let last = self.last_turn;
        let turned = last.filter(|(turned, ..)| *turned == joint);
        let mut limits = self.limits_from(handle, turned.map(|(_, way, _)| way));
        match (&mut limits, stop.way) {
            (Turning::Hinge { range, .. }, TurnGrip::Nod) if stop.is_back => range[0] = -angle,
            (Turning::Hinge { range, .. }, TurnGrip::Nod) => range[1] = angle,
            (Turning::Hinge { give, .. }, TurnGrip::Sway) => *give = angle,
            (Turning::Cone { width, .. }, TurnGrip::Nod) => *width = angle,
            (Turning::Hinge { twist, .. } | Turning::Cone { twist, .. }, _) => *twist = angle,
            (Turning::Free | Turning::Locked, _) => {}
        }
        let changed = self.set_turnings(&[(joint, limits)]);
        self.drop_joint();
        // It is still about the same way.
        self.last_turn = last;
        changed
    }

    /// Locks one of the ways a joint turns, or gives it some room again. `way` is one of
    /// the grips that pose. Returns false if the creature's file keeps it from changing.
    pub fn lock_way(&mut self, handle: usize, way: TurnGrip, locks: bool) -> bool {
        let joint = self.handles[handle].joint;
        let mut turning = self.limits(handle);
        if let Turning::Cone {
            width,
            way: to,
            lean,
            twist,
        } = turning
            && way != TurnGrip::Twist
        {
            // It is not round any more.
            turning = Turning::Hinge {
                way: to,
                range: [lean - width, lean + width],
                give: width,
                twist,
                follows: true,
            };
        }
        match (&mut turning, way) {
            (Turning::Hinge { way, range, .. }, TurnGrip::Nod) => {
                *range = match self.new_hinge(joint) {
                    _ if locks => [0.0; 2],
                    Turning::Hinge {
                        way: new, range, ..
                    } if (new - *way).abs() < 1e-3 => range,
                    _ => NEW_SWING,
                };
            }
            (Turning::Hinge { give, .. }, TurnGrip::Sway) => {
                *give = if locks { 0.0 } else { NEW_GIVE };
            }
            (Turning::Hinge { twist, .. } | Turning::Cone { twist, .. }, TurnGrip::Twist) => {
                *twist = if locks { 0.0 } else { NEW_TWIST };
            }
            _ => return true,
        }
        if let Turning::Hinge {
            range, give, twist, ..
        } = turning
            && range == [0.0; 2]
            && give.max(twist) == 0.0
        {
            turning = Turning::Locked;
        }
        let changed = self.set_turnings(&[(joint, turning)]);
        self.drop_joint();
        changed
    }

    /// Makes a joint turn in another way, with limits that fit how the limb is bent.
    /// Returns false if the creature's file keeps it from changing.
    pub fn set_turning_kind(&mut self, handle: usize, kind: Kind) -> bool {
        let joint = self.handles[handle].joint;
        let turning = match kind {
            Kind::Free => Turning::Free,
            Kind::Locked => Turning::Locked,
            Kind::Hinge => self.new_hinge(joint),
            Kind::Cone => {
                let [along, _] = self.armature.limb_beyond(joint);
                let bent = (self.pose.rotation(joint) * along).angle_between(along);
                let width = NEW_CONE.max(bent + 0.1);
                Turning::Cone {
                    width,
                    way: 0.0,
                    lean: 0.0,
                    twist: NEW_TWIST.max(self.twist(joint).abs()),
                }
            }
        };
        let changed = self.set_turnings(&[(joint, turning)]);
        self.drop_joint();
        changed
    }

    /// A hinge that bends the way that the limb is posed, or else further the way that it is
    /// bent at rest.
    fn new_hinge(&self, joint: JointId) -> Turning {
        let body = &self.armature;
        let [along, _] = body.limb_beyond(joint);
        let posed = self.pose.rotation(joint) * along;
        let angle = posed.angle_between(along);
        let hinge = |way: f32, range: [f32; 2]| Turning::Hinge {
            way,
            range,
            give: 0.0,
            twist: 0.0,
            follows: true,
        };
        if angle > BENT {
            let way = sticky(body.way_toward(joint, posed));
            return hinge(way, [0.0, NEW_HINGE.max(angle + 0.1)]);
        }
        if body.is_sprout(joint) {
            return hinge(0.0, NEW_SWING);
        }
        let at = |joint| body.joint_at_rest(joint).position;
        let back = body.parent_of(joint).map(|parent| at(parent) - at(joint));
        let back = back.and_then(Vec3::try_normalize).unwrap_or(-along);
        let bent = PI - back.angle_between(along);
        if bent > BENT {
            let range = [-bent, (NEW_HINGE - bent).max(0.5)];
            return hinge(body.way_toward(joint, back), range);
        }
        hinge(0.0, [0.0, NEW_HINGE])
    }

    /// How far a limb is twisted about itself in the pose.
    fn twist(&self, joint: JointId) -> f32 {
        let turn = self.armature.settled(&self.pose).rotation(joint);
        self.armature.twist(joint, turn)
    }

    /// How much room a joint has, and the most that it can have. `None` if it does not turn
    /// that way.
    pub fn room(&self, handle: usize, room: Room) -> Option<[f32; 2]> {
        match (self.limits(handle), room) {
            (Turning::Hinge { range, .. }, Room::Back) => Some([-range[0], Turning::FARTHEST]),
            (Turning::Hinge { range, .. }, Room::Forward) => Some([range[1], Turning::FARTHEST]),
            (Turning::Cone { width, .. }, Room::Around) => Some([width, Turning::FARTHEST]),
            (Turning::Hinge { twist, .. } | Turning::Cone { twist, .. }, Room::Twist) => {
                Some([twist, Turning::FARTHEST])
            }
            (Turning::Hinge { give, .. }, Room::Aside) => Some([give, Turning::MOST_GIVE]),
            (_, Room::Glide) => self.glide(handle),
            _ => None,
        }
    }

    /// Whether the bend of a joint turns along with its twist. `None` if it does not have
    /// limits for both.
    pub fn bend_follows(&self, handle: usize) -> Option<bool> {
        match self.turning(handle) {
            Turning::Hinge { twist, follows, .. } if twist > 0.0 => Some(follows),
            _ => None,
        }
    }

    /// Lets it turn along, or keeps it where it is. Returns false if the creature's file
    /// keeps it from changing.
    pub fn set_bend_follows(&mut self, handle: usize, follow: bool) -> bool {
        let mut turning = self.turning(handle);
        if let Turning::Hinge { follows, .. } = &mut turning {
            *follows = follow;
        }
        let changed = self.set_turnings(&[(self.handles[handle].joint, turning)]);
        self.drop_joint();
        changed
    }

    /// Gives a joint more or less room. Finish with [`drop_joint`](Self::drop_joint).
    /// Returns false if the creature's file keeps it from changing.
    pub fn set_room(&mut self, handle: usize, room: Room, angle: f32) -> bool {
        if room == Room::Glide {
            return self.set_glide(handle, angle);
        }
        let mut turning = self.limits(handle);
        match (&mut turning, room) {
            (Turning::Hinge { range, .. }, Room::Back) => range[0] = -angle,
            (Turning::Hinge { range, .. }, Room::Forward) => range[1] = angle,
            (Turning::Cone { width, .. }, Room::Around) => *width = angle,
            (Turning::Hinge { twist, .. } | Turning::Cone { twist, .. }, Room::Twist) => {
                *twist = angle;
            }
            (Turning::Hinge { give, .. }, Room::Aside) => *give = angle,
            _ => return true,
        }
        self.set_turnings(&[(self.handles[handle].joint, turning)])
    }

    /// The other joints of a limb that turn, as the artist placed them.
    fn rest_of_limb(&self, handle: usize) -> Vec<JointId> {
        let Some((limb, _)) = self.handle_name(handle).rsplit_once('.') else {
            return Vec::new();
        };
        let is_other = |other: &usize| {
            let name = self.handle_name(*other).rsplit_once('.');
            *other != handle
                && name.is_some_and(|(other, _)| other == limb)
                && self.turns(*other)
                && self.handles[*other].joint != Armature::ROOT
        };
        let others = (0..self.handles.len()).filter(is_other);
        others.map(|other| self.handles[other].joint).collect()
    }

    /// Whether the other joints of the limb turn in another way than this one.
    pub fn can_share_turning(&self, handle: usize) -> bool {
        let turning = self.turning(handle);
        let others = self.rest_of_limb(handle);
        others
            .iter()
            .any(|joint| self.armature.turning(*joint) != turning)
    }

    /// Makes all joints of a limb turn like this one. Returns false if the creature's file
    /// keeps them from changing.
    pub fn share_turning(&mut self, handle: usize) -> bool {
        let turning = self.turning(handle);
        let others = self.rest_of_limb(handle).into_iter();
        let turnings: Vec<_> = others.map(|joint| (joint, turning)).collect();
        let changed = self.set_turnings(&turnings);
        self.drop_joint();
        changed
    }

    /// Changes how joints turn, on both sides if the mirror is on. All of them, or none if
    /// the creature's file keeps one from changing. Finish with
    /// [`drop_joint`](Self::drop_joint).
    fn set_turnings(&mut self, turnings: &[(JointId, Turning)]) -> bool {
        let Some((first, _)) = turnings.first() else {
            return false;
        };
        if self.grab.is_none() {
            self.grab = Some(self.hold(*first, Tool::Stretch, Vec3::ZERO, Vec3::Z));
        }
        let name = |joint: JointId| self.armature.name(joint).to_owned();
        let named: Vec<_> = turnings.iter().map(|(j, t)| (name(*j), t.tidy())).collect();
        let twins = named.iter().filter_map(|(joint, turning)| {
            let twin = self.other(joint)?.to_string();
            let is_new = !named.iter().any(|(other, _)| *other == twin);
            is_new.then(|| (twin, turning.mirrored()))
        });
        let twins: Vec<_> = twins.collect();
        if let Some(document) = &mut self.document {
            let mut named = named.iter();
            let Some((first, turning)) = named.next() else {
                return false;
            };
            let changed = document.set_turning(first, *turning)
                && named.all(|(joint, turning)| {
                    document.also(|document| document.set_turning(joint, *turning))
                });
            if !changed {
                document.cancel();
                return false;
            }
            for (twin, turning) in &twins {
                document.also(|document| document.set_turning(twin, *turning));
            }
            let Some(armature) = document.build().armature else {
                document.cancel();
                return false;
            };
            self.armature = armature;
        } else {
            for (joint, turning) in named.iter().chain(&twins) {
                if let Some(joint) = self.armature.find(joint) {
                    self.armature.set_turning(joint, *turning);
                }
            }
        }
        if let Some(grab) = &mut self.grab {
            grab.moved = true;
        }
        self.repose();
        true
    }

    /// The joints that have to be locked to make one piece of those that are selected.
    fn joints_to_lock(&self) -> Vec<JointId> {
        let joints = self.group.iter().filter_map(|part| match part {
            Part::Joint(name) => self.armature.find(name),
            Part::Plate(_) | Part::Limb(_) => None,
        });
        let joints: Vec<_> = joints.collect();
        let mut between = self.armature.joints_between(&joints);
        // Curves bend at the points that the artist placed.
        between.retain(|joint| self.points.contains(joint));
        between
    }

    /// Whether the selected joints are locked into one piece. `None` if there are not
    /// several.
    pub fn is_group_locked(&self) -> Option<bool> {
        let joints = self.joints_to_lock();
        let is_locked = joints.iter().all(|joint| self.armature.is_locked(*joint));
        (!joints.is_empty()).then_some(is_locked)
    }

    /// Makes one solid piece of the selected joints, or lets them turn again. Returns false
    /// if the creature's file keeps them from changing.
    pub fn lock_group(&mut self, locks: bool) -> bool {
        let turning = if locks {
            Turning::Locked
        } else {
            Turning::Free
        };
        let joints = self.joints_to_lock().into_iter();
        let turnings: Vec<_> = joints.map(|joint| (joint, turning)).collect();
        let changed = self.set_turnings(&turnings);
        self.drop_joint();
        changed
    }

    fn pivot<'a>(&'a self, handle: usize, camera: &'a OrbitCamera) -> Pivot<'a> {
        let joint = self.handles[handle].joint;
        let at = self.handles[handle].position;
        let [along, _] = self.armature.limb_beyond(joint);
        let now = self.armature.settled(&self.pose).rotation(joint);
        Pivot {
            armature: &self.armature,
            joint,
            at,
            turn: self.armature.turn_before(&self.pose, joint),
            along,
            wound: self.armature.wound_bend(joint, now),
            camera,
            size: DIAL * height_at(camera, at),
        }
    }

    /// The turn of a joint once a handle has turned it `by` further than it is `now`.
    fn turned_by(&self, pivot: &Pivot<'_>, grip: TurnGrip, now: Quat, by: f32) -> Quat {
        let by = match grip {
            TurnGrip::Nod => [by, 0.0, 0.0],
            TurnGrip::Sway => [0.0, by, 0.0],
            _ => [0.0, 0.0, by],
        };
        self.armature.turned_further(pivot.joint, now, by)
    }

    /// Where a handle is once it has turned the limb `by` further.
    fn handle_at(&self, pivot: &Pivot<'_>, grip: TurnGrip, now: Quat, by: f32) -> [f32; 2] {
        if grip == TurnGrip::Twist {
            return pivot.twisted(self.turned_by(pivot, grip, now, by), 0.0);
        }
        let limb = self.turned_by(pivot, grip, now, by + BESIDE) * pivot.along;
        pivot.place(limb, BEND_AT)
    }

    /// How much further a handle can turn a joint, each way.
    fn room_to_turn(&self, pivot: &Pivot<'_>, grip: TurnGrip, now: Quat) -> [f32; 2] {
        if grip == TurnGrip::Twist {
            return self.twist_left(pivot).unwrap_or_default();
        }
        let is_free = |by: f32| {
            let turned = self.turned_by(pivot, grip, now, by);
            self.armature.allows(&self.pose, pivot.joint, turned)
        };
        [-1.0, 1.0].map(|side| {
            let steps = degrees(1, 170).take_while(|by| is_free(side * by));
            side * steps.last().unwrap_or(0.0)
        })
    }

    /// The handles that turn a joint, or its limits to look at and drag if those are being
    /// [set](Self::set_sets_limits). `None` if there is nothing beyond it.
    pub fn turn_dial(&self, handle: usize, camera: &OrbitCamera) -> Option<TurnDial> {
        let pivot = self.pivot(handle, camera);
        let all_around = || (0..=48).map(|i| TAU * i as f32 / 48.0);
        let limits = self.limits(handle);
        let (edge, ring, mut grips): (Vec<_>, Vec<_>, Vec<_>) = match limits {
            _ if !self.armature.turns(pivot.joint) => return None,
            _ if !self.sets_limits || self.armature.is_locked(pivot.joint) => Default::default(),
            Turning::Free | Turning::Locked => Default::default(),
            Turning::Hinge {
                way,
                range: [open, closed],
                ..
            } => {
                let mark = |angle: f32, out: f32| pivot.place(pivot.tilted(way, angle), out);
                let steps = (0..=32).map(|i| open + (closed - open) * i as f32 / 32.0);
                let toward = |way: f32| pivot.wound * self.armature.toward(pivot.joint, way);
                let around = all_around().map(toward);
                let toward = toward(way);
                (
                    steps.map(|angle| mark(angle, 1.0)).collect(),
                    around.map(|toward| pivot.place(toward, RING)).collect(),
                    vec![
                        (TurnGrip::Way, pivot.place(toward, RING)),
                        (TurnGrip::Open, mark(open, OPEN)),
                        (TurnGrip::Closed, mark(closed, 1.0)),
                    ],
                )
            }
            Turning::Cone {
                width, way, lean, ..
            } => {
                let rim = all_around().map(|side| self.on_rim(&pivot, [width, way, lean], side));
                let rim: Vec<_> = rim.map(|at| pivot.place(at, 1.0)).collect();
                let middle = pivot.place(pivot.tilted(way, lean), 1.0);
                // Where it is easiest to take hold of.
                let away = |at: &[f32; 2]| length(minus(*at, middle));
                let far = rim.iter().max_by(|a, b| away(a).total_cmp(&away(b)));
                let far = far.copied().unwrap_or(middle);
                let grips = vec![(TurnGrip::Middle, middle), (TurnGrip::Edge, far)];
                (rim, Vec::new(), grips)
            }
        };
        let now = self.armature.settled(&self.pose).rotation(pivot.joint);
        let mut twist = Vec::new();
        let mut bends = Vec::new();
        let mut stuck = Vec::new();
        let locked = self.locked_ways(handle);
        if self.sets_limits && !grips.is_empty() {
            if locked[0] {
                // Nothing to drag there until it is unlocked.
                stuck.push(pivot.place(pivot.along, 1.0));
                grips.clear();
            }
            let steps = |most: f32| (0..=48).map(move |i| most * (i as f32 / 24.0 - 1.0));
            if let Turning::Hinge { way, give, .. } = limits {
                let mark = |aside: f32| pivot.aside(way, aside);
                if locked[1] {
                    stuck.push(mark(0.0));
                } else {
                    bends.push((TurnGrip::Sway, steps(give).map(mark).collect()));
                    grips.push((TurnGrip::Aside, mark(give)));
                }
            }
            if let Turning::Hinge { twist: most, .. } | Turning::Cone { twist: most, .. } = limits {
                let mark = |by: f32| pivot.twisted(Quat::IDENTITY, by);
                if locked[2] {
                    stuck.push(mark(0.0));
                } else {
                    twist = steps(most).map(mark).collect();
                    grips.push((TurnGrip::Spin, mark(most)));
                }
            }
        }
        let handles = [TurnGrip::Nod, TurnGrip::Sway, TurnGrip::Twist];
        for grip in handles.into_iter().filter(|_| !self.sets_limits) {
            let line = |[least, most]: [f32; 2]| -> Vec<[f32; 2]> {
                let steps = (0..=48).map(|i| least + (most - least) * i as f32 / 48.0);
                let marks = steps.map(|by| self.handle_at(&pivot, grip, now, by));
                marks.collect()
            };
            let [least, most] = self.room_to_turn(&pivot, grip, now);
            // As far to one side of the limb as to the other.
            let arc = [-ARC - BESIDE, ARC - BESIDE];
            let is_twist = grip == TurnGrip::Twist;
            if most - least < STUCK {
                stuck.push(self.handle_at(&pivot, grip, now, 0.0));
                continue;
            }
            if self.turn_grip_in_hand() == Some(grip)
                && let Some(stop) = self.stop_in_hand(handle)
            {
                let side = if stop.is_back { -1.0 } else { 1.0 };
                stuck.push(self.handle_at(&pivot, grip, now, side * BEYOND));
            }
            grips.push((grip, self.handle_at(&pivot, grip, now, 0.0)));
            if is_twist {
                twist = line([least, most]);
            } else {
                bends.push((grip, line([least.max(arc[0]), most.min(arc[1])])));
            }
        }
        Some(TurnDial {
            twist,
            bends,
            stuck,
            middle: camera.locate(pivot.at),
            is_cone: ring.is_empty() && !edge.is_empty(),
            edge,
            needle: pivot.place(now * pivot.along, 1.0),
            ring,
            grips,
        })
    }

    /// The limit that a joint is at while one of its handles is dragged.
    fn stop_in_hand(&self, handle: usize) -> Option<Stop> {
        self.stop(handle).filter(|stop| stop.is_limit)
    }

    /// The bones beyond a joint, on the image, where a handle would bring them: some way to
    /// one side and to the other, as far as there is room.
    pub fn ghosts(
        &self,
        handle: usize,
        camera: &OrbitCamera,
        grip: TurnGrip,
    ) -> Vec<[[f32; 2]; 2]> {
        if !grip.poses() {
            return Vec::new();
        }
        let pivot = self.pivot(handle, camera);
        let joint = pivot.joint;
        let now = self.armature.settled(&self.pose).rotation(joint);
        let ways = self.room_to_turn(&pivot, grip, now);
        let ways = ways.map(|room| room.clamp(-GHOST, GHOST));
        let ways = ways.into_iter().filter(|by| by.abs() > STUCK);
        let ghosts = ways.flat_map(|by| {
            let mut pose = self.pose.clone();
            pose.bend(joint, self.turned_by(&pivot, grip, now, by));
            let at = self.armature.joints(&pose);
            let place = |joint: JointId| {
                let found = at.iter().find(|(other, _)| *other == joint);
                found.map(|(_, at)| camera.locate(*at))
            };
            let before = |joint: JointId| {
                let mut before = self.armature.parent_of(joint)?;
                while self.armature.is_belly(before) {
                    before = self.armature.parent_of(before)?;
                }
                Some(before)
            };
            let is_beyond = |mut at: JointId| loop {
                match self.armature.parent_of(at) {
                    Some(parent) if parent == joint => return true,
                    Some(parent) => at = parent,
                    None => return false,
                }
            };
            let bones = at.iter().map(|(end, _)| *end);
            let bones = bones.filter(|end| !self.armature.is_belly(*end) && is_beyond(*end));
            let bones = bones.filter_map(|end| Some([place(before(end)?)?, place(end)?]));
            bones.collect::<Vec<_>>()
        });
        ghosts.collect()
    }

    /// How much further a limb can twist about itself, each way. `None` if it cannot.
    fn twist_left(&self, pivot: &Pivot<'_>) -> Option<[f32; 2]> {
        let room = match self.armature.turning(pivot.joint) {
            _ if self.pose.is_broken(pivot.joint) => return Some([-PI, PI]),
            Turning::Free => return Some([-PI, PI]),
            Turning::Locked => return None,
            Turning::Hinge { twist, .. } | Turning::Cone { twist, .. } => twist,
        };
        let now = self.twist(pivot.joint);
        (room > 0.0).then_some([-room - now, room - now].map(|by| by.clamp(-TAU, TAU)))
    }

    /// A direction on the edge of a cone, at rest.
    fn on_rim(&self, pivot: &Pivot<'_>, [width, way, lean]: [f32; 3], side: f32) -> Vec3 {
        let toward = self.armature.toward(pivot.joint, way);
        let axis = pivot.along.cross(toward);
        Quat::from_axis_angle(axis.normalize(), lean) * pivot.tilted(way + side, width)
    }

    pub fn turn_grip_near(
        &self,
        handle: usize,
        camera: &OrbitCamera,
        at: [f32; 2],
        reach: f32,
    ) -> Option<TurnGrip> {
        let dial = self.turn_dial(handle, camera)?;
        let away = |(_, mark): &&(TurnGrip, [f32; 2])| length(minus(*mark, at));
        let near = dial.grips.iter().filter(|grip| away(grip) < reach);
        let near = near.min_by(|a, b| away(a).total_cmp(&away(b)));
        let rim = || {
            let mut rim = dial.edge.iter().filter(|_| dial.is_cone);
            let is_on_rim = rim.any(|mark| length(minus(*mark, at)) < 0.7 * reach);
            is_on_rim.then_some(TurnGrip::Edge)
        };
        near.map(|(grip, _)| *grip).or_else(rim)
    }

    /// Takes hold of a mark on the dial of a joint. Returns false if there is none here.
    pub fn turn_press(
        &mut self,
        handle: usize,
        camera: &OrbitCamera,
        at: [f32; 2],
        reach: f32,
    ) -> bool {
        let grip = self.turn_grip_near(handle, camera, at, reach);
        let Some((grip, dial)) = grip.zip(self.turn_dial(handle, camera)) else {
            return false;
        };
        let turning = self.limits(handle);
        let pivot = self.pivot(handle, camera);
        let mut mark = dial.grips.iter().find(|(other, _)| *other == grip);
        let mut way = 0.0;
        let mut on_rim = (grip, at);
        if let (
            TurnGrip::Edge,
            Turning::Cone {
                width,
                way: to,
                lean,
                ..
            },
        ) = (grip, turning)
        {
            let mark_at = |side: f32| {
                let at = self.on_rim(&pivot, [width, to, lean], side);
                pivot.place(at, 1.0)
            };
            let away = |side: f32| length(minus(mark_at(side), at));
            let sides = degrees(-180, 179);
            let nearest = sides.min_by(|a, b| away(*a).total_cmp(&away(*b)));
            way = nearest.unwrap_or(0.0);
            on_rim.1 = mark_at(way);
            mark = Some(&on_rim);
        }
        let hold = mark.map_or([0.0; 2], |(_, mark)| minus(*mark, at));
        let joint = self.handles[handle].joint;
        self.turn_grab = Some(TurnGrab {
            joint,
            grip,
            pose: self.pose.clone(),
            from: at,
            hold,
            way,
            has_moved: false,
        });
        true
    }

    /// Moves the mark in hand. The limb goes along to show what that means. Returns false if
    /// the creature's file keeps the limit from changing.
    pub fn turn_drag(&mut self, camera: &OrbitCamera, at: [f32; 2]) -> bool {
        let Some(held) = &mut self.turn_grab else {
            return true;
        };
        held.has_moved |= length(minus(at, held.from)) > SHAKE;
        if !held.has_moved {
            return true;
        }
        let (joint, grip, side) = (held.joint, held.grip, held.way);
        let to = plus(at, held.hold);
        let Some(handle) = self.handles.iter().position(|h| h.joint == joint) else {
            return true;
        };
        let pivot = self.pivot(handle, camera);
        let mark = |way: f32, angle: f32, out: f32| pivot.place(pivot.tilted(way, angle), out);
        if grip.poses() {
            self.turn_to(camera, handle, grip, to);
            return true;
        }
        // Each move goes on from the last one, so that a mark can go around the back.
        let mut turning = self.limits(handle);
        match (&mut turning, grip) {
            (Turning::Hinge { way, give, .. }, TurnGrip::Aside) => {
                let most = Turning::MOST_GIVE.to_degrees() as i32;
                *give = pivot.nearest(to, *give, degrees(0, most), |a| pivot.aside(*way, a));
            }
            (Turning::Hinge { twist, .. } | Turning::Cone { twist, .. }, TurnGrip::Spin) => {
                let mark = |by: f32| pivot.twisted(Quat::IDENTITY, by);
                *twist = pivot.nearest(to, *twist, degrees(0, 175), mark);
            }
            (Turning::Hinge { way, range, .. }, TurnGrip::Open) => {
                let angles = degrees(-175, 0);
                range[0] = pivot.nearest(to, range[0], angles, |a| mark(*way, a, OPEN));
            }
            (Turning::Hinge { way, range, .. }, TurnGrip::Closed) => {
                let angles = degrees(0, 175);
                range[1] = pivot.nearest(to, range[1], angles, |a| mark(*way, a, 1.0));
            }
            (Turning::Hinge { way, .. }, TurnGrip::Way) => {
                let toward = |way: f32| pivot.wound * self.armature.toward(joint, way);
                let place = |way: f32| pivot.place(toward(way), RING);
                *way = sticky(pivot.nearest(to, *way, degrees(-180, 179), place));
            }
            (
                Turning::Cone {
                    width, way, lean, ..
                },
                TurnGrip::Edge,
            ) => {
                let place = |width: f32| {
                    let at = self.on_rim(&pivot, [width, *way, *lean], side);
                    pivot.place(at, 1.0)
                };
                let least = lean.to_degrees().ceil().max(3.0) as i32;
                *width = pivot.nearest(to, *width, degrees(least, 175), place);
            }
            (
                Turning::Cone {
                    width, way, lean, ..
                },
                TurnGrip::Middle,
            ) => {
                let last = pivot.tilted(*way, *lean);
                let most = width.to_degrees().floor() as i32;
                let spots = degrees(0, most).step_by(2).flat_map(|lean| {
                    let ways = degrees(-180, 179).step_by(4);
                    ways.map(move |way| (way, lean))
                });
                let cost = |(way, lean): (f32, f32)| {
                    let spot = pivot.tilted(way, lean);
                    length(minus(pivot.place(spot, 1.0), to)) + STAY * spot.angle_between(last)
                };
                let spots = spots.map(|spot| (spot, cost(spot)));
                let nearest = spots.min_by(|a, b| a.1.total_cmp(&b.1));
                (*way, *lean) = nearest.map_or((*way, *lean), |(spot, _)| spot);
            }
            _ => {}
        }
        let shown = match turning {
            Turning::Hinge { way, give, .. } if grip == TurnGrip::Aside => {
                pivot.tilted(way + FRAC_PI_2, give)
            }
            _ if grip == TurnGrip::Spin => pivot.along,
            Turning::Hinge { way, range, .. } => {
                let angle = match grip {
                    TurnGrip::Open => range[0],
                    TurnGrip::Closed => range[1],
                    _ => (0.6 * range[1]).max(0.3),
                };
                pivot.tilted(way, angle)
            }
            Turning::Cone {
                width, way, lean, ..
            } if grip == TurnGrip::Edge => self.on_rim(&pivot, [width, way, lean], side),
            Turning::Cone { way, lean, .. } => pivot.tilted(way, lean),
            Turning::Free | Turning::Locked => pivot.along,
        };
        let axis = pivot.along.cross(shown).try_normalize();
        let angle = pivot.along.angle_between(shown);
        let turn = match turning {
            Turning::Hinge { twist, .. } | Turning::Cone { twist, .. }
                if grip == TurnGrip::Spin =>
            {
                Quat::from_axis_angle(pivot.along, twist)
            }
            _ => axis.map_or(pivot.wound, |axis| {
                Quat::from_axis_angle(axis, angle) * pivot.wound
            }),
        };
        if !self.set_turnings(&[(joint, turning)]) {
            return false;
        }
        let before = self.pose.clone();
        self.pose.bend(joint, turn);
        self.mirror_pose(&before);
        self.repose();
        true
    }

    /// Turns a limb with one of its handles until that is nearest to a point of the image.
    fn turn_to(&mut self, camera: &OrbitCamera, handle: usize, grip: TurnGrip, to: [f32; 2]) {
        let pivot = self.pivot(handle, camera);
        let joint = pivot.joint;
        let now = self.armature.settled(&self.pose).rotation(joint);
        let [least, most] = self.room_to_turn(&pivot, grip, now);
        let steps = ((most - least).to_degrees().ceil() as usize).max(1);
        let turns = (0..=steps).map(|i| least + (most - least) * i as f32 / steps as f32);
        let by = pivot.nearest(to, 0.0, turns, |by| self.handle_at(&pivot, grip, now, by));
        let turn = self.turned_by(&pivot, grip, now, by);
        if self.grab.is_none() {
            self.grab = Some(self.hold(joint, Tool::Pose, Vec3::ZERO, Vec3::Z));
        }
        if let Some(grab) = &mut self.grab {
            grab.moved = true;
        }
        let before = self.pose.clone();
        self.pose.bend(joint, turn);
        self.pose_along(&before, joint, true);
        self.repose();
        // Told from where the drag began, so that a shaking hand does not matter.
        if let Some(held) = &self.turn_grab {
            let limits = self.limits_from(handle, Some(grip));
            let part = match grip {
                TurnGrip::Nod => 0,
                TurnGrip::Sway => 1,
                _ => 2,
            };
            let [from, to] = [&held.pose, &self.pose].map(|pose| {
                let turn = self.armature.settled(pose).rotation(joint);
                self.armature.turn_parts(joint, turn, limits)[part]
            });
            self.last_turn = Some((joint, grip, to < from));
        }
    }

    /// Lets go of the mark, and puts the limb back. Returns false if none was in hand.
    pub fn turn_release(&mut self) -> bool {
        let Some(held) = self.turn_grab.take() else {
            return false;
        };
        if held.has_moved {
            if !held.grip.poses() {
                self.pose = held.pose;
            }
            let last = self.last_turn;
            self.drop_joint();
            self.last_turn = last;
            self.repose();
        }
        true
    }

    pub fn turn_grip_in_hand(&self) -> Option<TurnGrip> {
        self.turn_grab.as_ref().map(|grab| grab.grip)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flesh_creature::Document;
    use flesh_kernel::Follow;
    use std::path::PathBuf;

    const REACH: f32 = 0.014;
    const BEAST: &str = "creature beast {
    anatomy {
        bone body {
            points = [(0, 0, 0), (0, 0.4, 0), (0, 0.8, 0)]
            radius = 0.08
        }
        bone arm_left {
            parent = body.points[1]
            points = [(0.1, 0.1, 0), (0.3, 0.1, 0), (0.55, 0.1, 0), (0.8, 0.1, 0)]
            radius = 0.05
        }
        bone arm_right {
            parent = body.points[1]
            points = [(-0.1, 0.1, 0), (-0.3, 0.1, 0), (-0.55, 0.1, 0), (-0.8, 0.1, 0)]
            radius = 0.05
        }
    }
}";

    fn beast(name: &str) -> (Studio, OrbitCamera, PathBuf) {
        let folder = std::env::temp_dir().join(format!("flesh-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("beast.flesh");
        std::fs::write(&path, BEAST).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        studio.set_mirror(true);
        studio.set_clean();
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        (studio, camera, folder)
    }

    fn handle(studio: &Studio, name: &str) -> usize {
        studio.handle_named(name).unwrap()
    }

    fn place(studio: &Studio, name: &str) -> Vec3 {
        studio.handles()[handle(studio, name)].position
    }

    /// Pulls a joint this far with a tool, as seen from the front.
    fn pull(studio: &mut Studio, camera: &OrbitCamera, name: &str, by: Vec3, tool: Tool) {
        let at = place(studio, name);
        let ray = |p: Vec3| (p - camera.eye()).normalize();
        studio.grab(handle(studio, name), camera, ray(at), tool);
        studio.pull(camera.eye(), ray(at + by), Follow::Limb);
        studio.drop_joint();
    }

    fn group(studio: &mut Studio, names: &[&str]) {
        let parts = names.iter().map(|name| Part::Joint((*name).into()));
        studio.group = parts.collect();
    }

    #[test]
    fn a_locked_shoulder_is_one_piece() {
        let (mut studio, camera, folder) = beast("lock-group");
        assert_eq!(studio.is_group_locked(), None);
        group(&mut studio, &["body.1", "arm_left.0", "arm_left.1"]);
        assert_eq!(studio.is_group_locked(), Some(false));
        assert!(studio.lock_group(true));
        assert_eq!(studio.is_group_locked(), Some(true));
        // The other side too, and nothing that would keep the arms from swinging.
        let mut locks = studio.locks();
        locks.sort_by(|a, b| a.x.total_cmp(&b.x));
        let locked = ["arm_right.0", "body.1", "arm_left.0"].map(|name| place(&studio, name));
        assert_eq!(locks, locked);

        // Pose: the shoulder takes the chest along, and the elbow does not.
        let names = [
            "body.1",
            "body.2",
            "arm_left.0",
            "arm_left.1",
            "arm_right.1",
        ];
        let at = |studio: &Studio| names.map(|name| place(studio, name));
        let shape = |at: [Vec3; 5]| at.map(|a| at.map(|b| a.distance(b)));
        let same = |a: [[f32; 5]; 5], b: [[f32; 5]; 5]| {
            let mut both = a.iter().flatten().zip(b.iter().flatten());
            both.all(|(a, b)| (a - b).abs() < 1e-3)
        };
        let before = at(&studio);
        let up = Vec3::new(-0.05, 0.12, 0.0);
        pull(&mut studio, &camera, "arm_left.1", up, Tool::Pose);
        assert!(place(&studio, "body.2").distance(before[1]) > 0.02);
        assert!(same(shape(at(&studio)), shape(before)));
        studio.undo();
        pull(&mut studio, &camera, "arm_left.2", up, Tool::Pose);
        assert!(place(&studio, "body.2").distance(before[1]) < 1e-5);
        studio.undo();

        // Stretch reshapes it. Only what is pulled moves, and it is still one piece.
        let up = Vec3::new(0.0, 0.1, 0.0);
        pull(&mut studio, &camera, "arm_left.1", up, Tool::Stretch);
        let after = at(&studio);
        assert!(after[3].distance(before[3] + up) < 2e-3, "{}", after[3]);
        // Its twin does the same, once.
        assert!(after[4].distance(before[4] + up) < 2e-3, "{}", after[4]);
        for i in [0, 1, 2] {
            assert!(after[i].distance(before[i]) < 1e-3, "{}", names[i]);
        }
        assert_eq!(studio.locks().len(), 3);
        studio.undo();

        assert!(studio.lock_group(false));
        assert!(studio.locks().is_empty());
        studio.undo();
        studio.undo();
        assert!(studio.locks().is_empty() && !studio.is_unsaved());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_limb_does_not_slide_off_a_locked_piece() {
        let (mut studio, camera, folder) = beast("lock-slide");
        let arm = handle(&studio, "arm_left.0");
        assert!(studio.starts_limb(arm));
        let chest = handle(&studio, "body.1");
        assert!(studio.set_turning_kind(chest, Kind::Locked));
        let arm = handle(&studio, "arm_left.0");
        assert!(!studio.starts_limb(arm));
        // Thickness is still that of the joint itself.
        studio.set_thickness(arm, 0.07);
        studio.drop_joint();
        assert!((studio.thickness(arm) - 0.07).abs() < 1e-3);
        assert!((studio.thickness(handle(&studio, "body.1")) - 0.08).abs() < 1e-3);
        for name in ["body.0", "body.1"] {
            assert!(studio.set_turning_kind(handle(&studio, name), Kind::Locked));
        }
        assert!(studio.is_stuck(handle(&studio, "body.2")));
        assert!(!studio.is_stuck(handle(&studio, "arm_left.1")));
        let _ = camera;
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_new_hinge_bends_the_way_it_is_posed() {
        let (mut studio, camera, folder) = beast("new-hinge");
        let up = Vec3::new(-0.12, 0.2, 0.0);
        let elbow = handle(&studio, "arm_left.2");
        pull(&mut studio, &camera, "arm_left.3", up, Tool::Pose);
        let joint = studio.handles[elbow].joint;
        let turn = studio.pose.rotation(joint);
        assert!(turn.angle_between(Quat::IDENTITY) > 0.2);
        assert!(studio.set_turning_kind(elbow, Kind::Hinge));
        let posed = studio.armature.settled(&studio.pose).rotation(joint);
        assert!(posed.angle_between(turn) < 0.08, "{posed} {turn}");
        let Turning::Hinge { way, .. } = studio.turning(elbow) else {
            panic!("it is a hinge");
        };
        assert!(studio.armature.toward(joint, way).y > 0.99);
        let twin = handle(&studio, "arm_right.2");
        let Turning::Hinge { way: other, .. } = studio.turning(twin) else {
            panic!("so is the other");
        };
        let toward = studio.armature.toward(studio.handles[twin].joint, other);
        assert!(toward.y > 0.99);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn limits_are_dragged_on_the_dial_and_the_limb_shows_them() {
        let (mut studio, mut camera, folder) = beast("dial");
        let elbow = handle(&studio, "arm_left.2");
        // While posing there are only the handles that turn it.
        let free = studio.turn_dial(elbow, &camera).unwrap();
        assert!(free.edge.is_empty() && free.grips.len() == 3);
        assert!(studio.set_turning_kind(elbow, Kind::Hinge));
        let posing = studio.turn_dial(elbow, &camera).unwrap();
        assert!(posing.edge.is_empty() && posing.ring.is_empty());
        assert!(posing.grips.iter().all(|(grip, _)| grip.poses()));
        studio.set_sets_limits(true);
        let grip = |studio: &Studio, camera: &OrbitCamera, grip: TurnGrip| {
            let dial = studio.turn_dial(elbow, camera).unwrap();
            let mark = dial.grips.iter().find(|(other, _)| *other == grip);
            mark.unwrap().1
        };
        // From above, the arm closes to the front, which is down on the image.
        camera.pitch = 1.5;
        let from = grip(&studio, &camera, TurnGrip::Closed);
        let middle = studio.turn_dial(elbow, &camera).unwrap().middle;
        assert!(studio.turn_press(elbow, &camera, from, REACH));
        let to = plus(middle, [0.0, -0.11]);
        assert!(studio.turn_drag(&camera, to));
        // It is shown on both sides while it is dragged, and then all is as before.
        let front = |studio: &Studio, name: &str| place(studio, name).z;
        assert!(front(&studio, "arm_left.3") > 0.2);
        assert!(front(&studio, "arm_right.3") > 0.2);
        assert!(studio.turn_release());
        assert!(front(&studio, "arm_left.3").abs() < 1e-5 && !studio.is_posed());
        let hinge = |studio: &Studio| match studio.turning(elbow) {
            Turning::Hinge { way, range, .. } => (way, range),
            _ => panic!("it is a hinge"),
        };
        let (way, [open, closed]) = hinge(&studio);
        assert!((closed - 0.5 * PI).abs() < 0.1, "{closed}");
        assert_eq!((way, open), (0.0, 0.0));

        // From outside, along the arm, the blue mark goes around it.
        (camera.yaw, camera.pitch) = (0.5 * PI, 0.0);
        let from = grip(&studio, &camera, TurnGrip::Way);
        let middle = studio.turn_dial(elbow, &camera).unwrap().middle;
        assert!(studio.turn_press(elbow, &camera, from, REACH));
        for i in 1..=6 {
            let t = i as f32 / 6.0;
            let side = minus(from, middle)[0] * (1.0 - t);
            assert!(studio.turn_drag(&camera, plus(middle, [side, 0.06 * t])));
        }
        assert!(studio.turn_release());
        let joint = studio.handles[elbow].joint;
        let toward = studio.armature.toward(joint, hinge(&studio).0);
        assert!(toward.y > 0.99, "{toward}");
        studio.undo();
        assert_eq!(hinge(&studio).0, 0.0);
        studio.redo();

        // It holds, and comes back from the file.
        camera.yaw = 0.0;
        let up = Vec3::new(-0.3, 0.4, 0.0);
        pull(&mut studio, &camera, "arm_left.3", up, Tool::Pose);
        let angle = |studio: &Studio| {
            let hinge = studio.armature.hinge(joint).unwrap();
            hinge.angle(studio.pose.rotation(joint))
        };
        assert!(angle(&studio) <= closed + 1e-3);
        studio.save().unwrap();
        let again = Studio::open(Document::open(&folder.join("beast.flesh")).unwrap()).unwrap();
        assert_eq!(again.turning_kind(elbow), Kind::Hinge);
        assert!((angle(&again) - angle(&studio)).abs() < 1e-3);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_cone_gets_wider_and_leans() {
        let (mut studio, camera, folder) = beast("cone");
        let shoulder = handle(&studio, "arm_left.1");
        assert!(studio.set_turning_kind(shoulder, Kind::Cone));
        studio.set_sets_limits(true);
        let cone = |studio: &Studio| match studio.turning(shoulder) {
            Turning::Cone {
                width, way, lean, ..
            } => (width, way, lean),
            _ => panic!("it is a cone"),
        };
        assert_eq!(cone(&studio), (NEW_CONE, 0.0, 0.0));
        let dial = studio.turn_dial(shoulder, &camera).unwrap();
        // The top of the rim, dragged down toward the limb.
        let top = dial.edge.iter().max_by(|a, b| a[1].total_cmp(&b[1]));
        let top = *top.unwrap();
        assert!(studio.turn_press(shoulder, &camera, top, REACH));
        let to = plus(dial.middle, [0.1, 0.06]);
        assert!(studio.turn_drag(&camera, to));
        assert!(studio.turn_release());
        let (width, ..) = cone(&studio);
        assert!((width - 0.54).abs() < 0.06, "{width}");
        // The yellow dot tips it up, but never so far that rest is left out.
        let dial = studio.turn_dial(shoulder, &camera).unwrap();
        let (_, dot) = dial.grips[0];
        assert!(studio.turn_press(shoulder, &camera, dot, REACH));
        assert!(studio.turn_drag(&camera, plus(dial.middle, [0.0, 0.12])));
        assert!(studio.turn_release());
        let (same, way, lean) = cone(&studio);
        assert!((same - width).abs() < 1e-3 && lean <= width && lean > width - 0.1);
        let joint = studio.handles[shoulder].joint;
        assert!(studio.armature.toward(joint, way).y > 0.9);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn play_leaves_what_is_locked_as_it_is_posed() {
        let (mut studio, camera, folder) = beast("play-lock");
        let up = Vec3::new(-0.12, 0.2, 0.0);
        pull(&mut studio, &camera, "arm_left.3", up, Tool::Pose);
        let elbow = handle(&studio, "arm_left.2");
        let joint = studio.handles[elbow].joint;
        let turn = studio.pose.rotation(joint);
        assert!(studio.set_turning_kind(elbow, Kind::Locked));
        studio.play(0.0, 0.0);
        assert_eq!(studio.pose.rotation(joint), turn);
        studio.stop_playing();
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_limb_twists_as_far_as_it_has_room() {
        let (mut studio, mut camera, folder) = beast("twist");
        // Along the arm, so that the ring is a circle.
        camera.yaw = 1.2;
        let elbow = handle(&studio, "arm_left.2");
        let joint = studio.handles[elbow].joint;
        let wrist = place(&studio, "arm_left.3");
        assert!(studio.set_turning_kind(elbow, Kind::Cone));
        assert!(studio.set_room(elbow, Room::Twist, 0.8));
        studio.drop_joint();
        let twist_by = |studio: &mut Studio, by: f32| {
            let pivot = studio.pivot(elbow, &camera);
            let now = studio.pose.rotation(joint);
            let to = pivot.twisted(now, by);
            let dial = studio.turn_dial(elbow, &camera).unwrap();
            let grips = &dial.grips;
            let (_, dot) = *grips.iter().find(|(g, _)| *g == TurnGrip::Twist).unwrap();
            assert!(studio.turn_press(elbow, &camera, dot, REACH));
            assert!(studio.turn_drag(&camera, to));
            assert!(studio.turn_release());
        };
        twist_by(&mut studio, 0.5);
        assert!((studio.twist(joint) - 0.5).abs() < 0.03);
        assert!(place(&studio, "arm_left.3").distance(wrist) < 1e-4);
        // The other arm does the same, mirrored.
        let twin = studio.armature.find("arm_right.2").unwrap();
        assert!((studio.twist(twin) + 0.5).abs() < 0.03);
        twist_by(&mut studio, 1.0);
        assert!((studio.twist(joint) - 0.8).abs() < 0.03);
        studio.undo();
        assert!((studio.twist(joint) - 0.5).abs() < 0.03);
        // An elbow does not twist until it is given room.
        assert!(studio.set_turning_kind(elbow, Kind::Hinge));
        let has_twist = |studio: &Studio| {
            let dial = studio.turn_dial(elbow, &camera).unwrap();
            dial.grips.iter().any(|(grip, _)| *grip == TurnGrip::Twist)
        };
        assert!(!has_twist(&studio));
        assert!(studio.set_room(elbow, Room::Twist, 0.2));
        studio.drop_joint();
        assert!(has_twist(&studio));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_whole_limb_can_turn_like_one_joint() {
        let (mut studio, _, folder) = beast("share");
        let elbow = handle(&studio, "arm_left.1");
        assert!(!studio.can_share_turning(elbow));
        assert!(studio.set_turning_kind(elbow, Kind::Cone));
        assert!(studio.can_share_turning(elbow));
        assert!(studio.share_turning(elbow));
        assert!(!studio.can_share_turning(elbow));
        for name in ["arm_left.0", "arm_left.2", "arm_right.0", "arm_right.2"] {
            let joint = handle(&studio, name);
            assert_eq!(studio.turning_kind(joint), Kind::Cone, "{name}");
        }
        assert_eq!(studio.turning_kind(handle(&studio, "body.1")), Kind::Free);
        studio.undo();
        assert_eq!(
            studio.turning_kind(handle(&studio, "arm_left.2")),
            Kind::Free
        );
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_shoulder_glides_over_the_body_on_both_sides() {
        let (mut studio, camera, folder) = beast("glide");
        let hand = handle(&studio, "arm_left.3");
        // The arm starts beside the body here, and that is fine as well.
        let [none, most] = studio.room(hand, Room::Glide).unwrap();
        assert!(none == 0.0 && most > 0.05);
        assert!(
            studio
                .room(handle(&studio, "body.1"), Room::Glide)
                .is_none()
        );
        assert!(studio.set_room(hand, Room::Glide, 0.08));
        studio.drop_joint();
        let start = handle(&studio, "arm_left.0");
        assert_eq!(studio.room(start, Room::Glide).unwrap()[0], 0.08);
        assert!(studio.glide_rim(hand).len() > 40);

        let up = Vec3::new(0.0, 0.06, 0.0);
        let rest = ["arm_left.0", "arm_right.0"].map(|name| place(&studio, name));
        pull(&mut studio, &camera, "arm_left.0", up, Tool::Pose);
        let now = ["arm_left.0", "arm_right.0"].map(|name| place(&studio, name));
        for i in 0..2 {
            assert!(
                now[i].distance(rest[i] + up) < 5e-3,
                "{:?} {:?}",
                now[i],
                rest[i]
            );
        }
        assert!(studio.is_posed());
        // Play goes there and back.
        studio.play(0.0, 0.0);
        assert!(place(&studio, "arm_left.0").distance(rest[0]) < 1e-5);
        studio.stop_playing();
        assert!(place(&studio, "arm_left.0").distance(now[0]) < 1e-5);

        studio.save().unwrap();
        let again = Studio::open(Document::open(&folder.join("beast.flesh")).unwrap()).unwrap();
        for (i, name) in ["arm_left.0", "arm_right.0"].into_iter().enumerate() {
            assert!(place(&again, name).distance(now[i]) < 1e-3);
        }
        studio.undo();
        assert!(place(&studio, "arm_left.0").distance(rest[0]) < 1e-5);
        studio.undo();
        assert_eq!(studio.room(start, Room::Glide).unwrap()[0], 0.0);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn every_joint_of_the_sample_arm_bends_by_its_handles() {
        let mut arm = crate::clawed_arm();
        // Its own limits have another test.
        for (joint, _) in arm.joints(&Pose::default()) {
            arm.set_turning(joint, Turning::Free);
        }
        let mut studio = Studio::new(arm);
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (camera.yaw, camera.pitch) = (0.4, 0.2);
        let ways = [TurnGrip::Nod, TurnGrip::Sway, TurnGrip::Twist];
        let mut free = 0;
        for i in 0..studio.handles().len() {
            if studio.turning_handle(i) != Some(i) {
                continue;
            }
            let name = studio.handle_name(i).to_owned();
            let dial = studio.turn_dial(i, &camera).unwrap();
            let has = |way: TurnGrip| dial.grips.iter().any(|(grip, _)| *grip == way);
            let shown = ways.iter().filter(|way| has(**way)).count();
            assert_eq!(shown + dial.stuck.len(), 3, "{name} misses a way to turn");
            assert!(has(TurnGrip::Nod), "{name} does not bend");
            free += 1;
            for grip in ways {
                let dial = studio.turn_dial(i, &camera).unwrap();
                let (_, at) = dial.grips.iter().find(|(other, _)| *other == grip).unwrap();
                let joint = studio.handles()[i].joint;
                let now = studio.armature.settled(&studio.pose).rotation(joint);
                let pivot = studio.pivot(i, &camera);
                let to = studio.handle_at(&pivot, grip, now, 0.4);
                let wanted = studio.turned_by(&pivot, grip, now, 0.4);
                studio.turn_grab = Some(TurnGrab {
                    joint,
                    grip,
                    pose: studio.pose.clone(),
                    from: *at,
                    hold: [0.0; 2],
                    way: 0.0,
                    has_moved: false,
                });
                assert!(studio.turn_drag(&camera, to));
                let turned = studio.pose.rotation(joint);
                studio.turn_release();
                let off = turned.angle_between(wanted);
                assert!(off < 0.1, "{name} {grip:?} is off by {off}");
                assert!(turned.angle_between(now) > 0.2, "{name} {grip:?}");
                studio.undo();
            }
        }
        assert!(free > 5 && studio.handle_named("wrist").is_some());
    }

    #[test]
    fn a_twisted_wrist_bends_the_way_the_hand_faces() {
        let mut studio = Studio::new(crate::clawed_arm());
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (camera.yaw, camera.pitch) = (0.4, 0.2);
        let wrist = studio.handle_named("wrist").unwrap();
        let joint = studio.handles()[wrist].joint;
        let turned = |studio: &Studio, by: [f32; 3]| {
            let now = studio.armature.settled(&studio.pose).rotation(joint);
            studio.armature.turned_further(joint, now, by)
        };
        let Turning::Hinge { way, .. } = studio.turning(wrist) else {
            panic!("it has limits");
        };
        let [along, _] = studio.armature.limb_beyond(joint);
        let palm = studio.armature.toward(joint, way);
        for twist in [0.0, 1.2, -1.2] {
            let turn = turned(&studio, [0.0, 0.0, twist]);
            studio.pose.bend(joint, turn);
            studio.repose();
            let pivot = studio.pivot(wrist, &camera);
            let to = studio.handle_at(&pivot, TurnGrip::Nod, turn, 0.6);
            studio.turn_to(&camera, wrist, TurnGrip::Nod, to);
            // The palm is where the twist has turned it, and the hand goes there.
            let now = studio.pose.rotation(joint) * along;
            let wanted = turn * (along * 0.6_f32.cos() + palm * 0.6_f32.sin());
            assert!(now.angle_between(wanted) < 0.05, "{twist}: {now} {wanted}");
            // While its limits are set, the dial lies the same way.
            studio.set_sets_limits(true);
            let dial = studio.turn_dial(wrist, &camera).unwrap();
            studio.set_sets_limits(false);
            let closed = dial
                .grips
                .iter()
                .find(|(grip, _)| *grip == TurnGrip::Closed);
            let at =
                turn * (along * 70.0_f32.to_radians().cos() + palm * 70.0_f32.to_radians().sin());
            let base = studio.pivot(wrist, &camera);
            assert!(length(minus(closed.unwrap().1, base.place(at, 1.0))) < 0.01);
            studio.drop_joint();
            studio.pose = Pose::default();
            studio.repose();
        }
    }

    #[test]
    fn every_joint_locks_each_way_it_turns() {
        let (mut studio, camera, folder) = beast("ways");
        let elbow = handle(&studio, "arm_left.2");
        let ways = [TurnGrip::Nod, TurnGrip::Sway, TurnGrip::Twist];
        for kind in [Kind::Free, Kind::Cone, Kind::Hinge, Kind::Locked] {
            for (i, way) in ways.into_iter().enumerate() {
                studio.set_turning_kind(elbow, kind);
                assert!(studio.lock_way(elbow, way, false));
                let mut expected = studio.locked_ways(elbow);
                assert!(!expected[i], "{kind:?} {way:?}");
                assert!(studio.lock_way(elbow, way, true));
                expected[i] = true;
                assert_eq!(studio.locked_ways(elbow), expected, "{kind:?} {way:?}");
                let twin = handle(&studio, "arm_right.2");
                assert_eq!(studio.locked_ways(twin), expected);
                // The handle for it is gone too.
                let dial = studio.turn_dial(elbow, &camera).unwrap();
                assert!(!dial.grips.iter().any(|(grip, _)| *grip == way));
            }
        }
        studio.set_turning_kind(elbow, Kind::Free);
        for way in ways {
            studio.lock_way(elbow, way, true);
        }
        assert_eq!(studio.turning_kind(elbow), Kind::Locked);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn side_and_twist_limits_are_dragged_from_a_free_joint() {
        let (mut studio, mut camera, folder) = beast("drag-free");
        (camera.yaw, camera.pitch) = (1.2, 0.3);
        let elbow = handle(&studio, "arm_left.2");
        studio.set_sets_limits(true);
        let drag = |studio: &mut Studio, grip: TurnGrip, to: [f32; 2]| {
            let dial = studio.turn_dial(elbow, &camera).unwrap();
            let (_, at) = *dial.grips.iter().find(|(g, _)| *g == grip).unwrap();
            assert!(studio.turn_press(elbow, &camera, at, REACH));
            assert_eq!(studio.turn_grip_in_hand(), Some(grip));
            for i in 1..=8 {
                let t = i as f32 / 8.0;
                let step = plus(at, minus(to, at).map(|x| x * t));
                assert!(studio.turn_drag(&camera, step));
            }
            assert!(studio.turn_release());
        };
        let pivot = studio.pivot(elbow, &camera);
        let way = studio.new_way(pivot.joint);
        let (aside, spin) = (pivot.aside(way, 0.4), pivot.twisted(Quat::IDENTITY, 0.9));
        drag(&mut studio, TurnGrip::Aside, aside);
        drag(&mut studio, TurnGrip::Spin, spin);
        let room = |room| studio.room(elbow, room).unwrap()[0];
        assert!((room(Room::Aside) - 0.4).abs() < 0.05);
        assert!((room(Room::Twist) - 0.9).abs() < 0.05);
        assert_eq!(room(Room::Forward), Turning::FARTHEST);
        assert!(!studio.is_posed());
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Drags one of the handles that pose until the joint has turned `by` more.
    fn turn(studio: &mut Studio, camera: &OrbitCamera, name: &str, grip: TurnGrip, by: f32) {
        let joint = handle(studio, name);
        let steps = 12;
        let dial = studio.turn_dial(joint, camera).unwrap();
        let (_, at) = *dial.grips.iter().find(|(g, _)| *g == grip).unwrap();
        assert!(studio.turn_press(joint, camera, at, REACH));
        assert_eq!(studio.turn_grip_in_hand(), Some(grip));
        let pivot = studio.pivot(joint, camera);
        let now = studio.armature.settled(&studio.pose).rotation(pivot.joint);
        let way = (1..=steps).map(|i| by * i as f32 / steps as f32);
        let way: Vec<_> = way
            .map(|by| studio.handle_at(&pivot, grip, now, by))
            .collect();
        for to in way {
            assert!(studio.turn_drag(camera, to));
        }
        assert!(studio.turn_release());
    }

    #[test]
    fn limits_are_set_by_posing_and_then_hold() {
        let (mut studio, mut camera, folder) = beast("stop-here");
        (camera.yaw, camera.pitch) = (1.2, 0.3);
        let elbow = handle(&studio, "arm_left.2");
        assert_eq!(studio.stop(elbow), None, "nothing to go by yet");
        let rooms = |studio: &Studio, handle: usize| {
            [Room::Back, Room::Forward, Room::Aside, Room::Twist]
                .map(|room| studio.room(handle, room).unwrap()[0].to_degrees().round())
        };
        let nod = TurnGrip::Nod;

        // Forward, and back past rest.
        turn(&mut studio, &camera, "arm_left.2", nod, 1.2);
        let posed = studio.stop(elbow).unwrap();
        assert!(!posed.is_limit && posed.way == nod, "{posed:?}");
        assert!((posed.angle - 1.2).abs() < 0.1, "{posed:?}");
        assert!(studio.stop_here(elbow));
        let forward = posed.angle.to_degrees().round();
        assert_eq!(rooms(&studio, elbow), [175.0, forward, 80.0, 175.0]);
        assert!(studio.stop(elbow).unwrap().is_limit);
        turn(&mut studio, &camera, "arm_left.2", nod, -1.6);
        let back = studio.stop(elbow).unwrap();
        assert!(!back.is_limit && (back.angle - 0.4).abs() < 0.1, "{back:?}");
        assert!(studio.stop_here(elbow));
        let back = back.angle.to_degrees().round();
        assert_eq!(rooms(&studio, elbow), [back, forward, 80.0, 175.0]);
        let twin = handle(&studio, "arm_right.2");
        assert_eq!(rooms(&studio, twin), [back, forward, 80.0, 175.0]);

        // Back to rest makes rest the end on that side, as for a knee.
        turn(&mut studio, &camera, "arm_left.2", nod, 1.0);
        let left = studio.stop(elbow).unwrap().angle;
        turn(&mut studio, &camera, "arm_left.2", nod, -left);
        let stop = studio.stop(elbow).unwrap();
        assert!(stop.angle == 0.0 && !stop.is_limit, "{stop:?}");
        assert!(studio.stop_here(elbow));
        assert_eq!(rooms(&studio, elbow), [0.0, forward, 80.0, 175.0]);

        // The other ways too, one at a time.
        turn(&mut studio, &camera, "arm_left.2", TurnGrip::Sway, 0.3);
        let stop = studio.stop(elbow).unwrap();
        assert!((stop.angle - 0.3).abs() < 0.07, "{stop:?}");
        assert!(studio.stop_here(elbow));
        turn(&mut studio, &camera, "arm_left.2", TurnGrip::Twist, -0.5);
        assert!(studio.stop_here(elbow));
        let [_, _, aside, twist] = rooms(&studio, elbow);
        assert!((aside - 17.0).abs() < 4.0, "{aside}");
        assert!((twist - 29.0).abs() < 4.0, "{twist}");
        assert_eq!(rooms(&studio, twin), rooms(&studio, elbow));

        // However wild the drags, no joint of the two ends up past its limits.
        for i in 0..60_u32 {
            let far = |k: u32| ((i * k) % 17) as f32 * 0.4 - 3.2;
            let by = Vec3::new(far(7), far(11), far(5));
            let name = ["arm_left.3", "arm_left.2", "arm_right.3"][i as usize % 3];
            pull(&mut studio, &camera, name, by, Tool::Pose);
            for handle in [elbow, twin] {
                let joint = studio.handles[handle].joint;
                let turn = studio.armature.settled(&studio.pose).rotation(joint);
                assert!(studio.armature.allows(&studio.pose, joint, turn));
                let parts = studio
                    .armature
                    .turn_parts(joint, turn, studio.turning(handle));
                let [bent, aside, twist] = parts.map(f32::to_degrees);
                let [back, forward, give, most] = rooms(&studio, handle);
                assert!(bent > -back - 0.6 && bent < forward + 0.6, "{parts:?}");
                assert!(
                    aside.abs() < give + 0.6 && twist.abs() < most + 0.6,
                    "{parts:?}"
                );
            }
        }

        // A limit goes away again, and undo brings it back.
        studio.pose = Pose::default();
        studio.repose();
        turn(&mut studio, &camera, "arm_left.2", nod, 1.6);
        let stop = studio.stop(elbow).unwrap();
        assert!(stop.is_limit, "{stop:?}");
        assert!(studio.go_further(elbow));
        assert_eq!(rooms(&studio, elbow)[..2], [0.0, 175.0]);
        studio.undo();
        assert_eq!(rooms(&studio, elbow)[..2], [0.0, forward]);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_handle_hints_at_where_the_limb_would_go() {
        let (mut studio, mut camera, folder) = beast("ghosts");
        (camera.yaw, camera.pitch) = (0.6, 0.3);
        let shoulder = handle(&studio, "arm_left.1");
        let ways = [TurnGrip::Nod, TurnGrip::Sway];
        // Two bones beyond it, to both sides.
        for way in ways {
            assert_eq!(studio.ghosts(shoulder, &camera, way).len(), 4, "{way:?}");
        }
        let joint = camera.locate(place(&studio, "arm_left.1"));
        let ghosts = studio.ghosts(shoulder, &camera, TurnGrip::Nod);
        for start in [ghosts[0][0], ghosts[2][0]] {
            assert!(length(minus(start, joint)) < 1e-4);
        }
        let ends = [ghosts[1][1], ghosts[3][1]];
        assert!(length(minus(ends[0], ends[1])) > 0.05);
        // None where a limit is in the way, and none for the limits themselves.
        studio.set_turning_kind(shoulder, Kind::Hinge);
        assert_eq!(studio.ghosts(shoulder, &camera, TurnGrip::Nod).len(), 2);
        assert!(studio.ghosts(shoulder, &camera, TurnGrip::Sway).is_empty());
        assert!(
            studio
                .ghosts(shoulder, &camera, TurnGrip::Closed)
                .is_empty()
        );
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_is_held_swings_from_where_it_starts() {
        let (mut studio, mut camera, folder) = beast("swings");
        (camera.yaw, camera.pitch) = (0.6, 0.3);
        let [_, _, facing] = camera.axes();
        let eye = camera.eye();
        let ray = |at: Vec3| (at - eye).normalize();
        let before = ["arm_left.1", "arm_left.2", "arm_left.3"].map(|name| place(&studio, name));
        let hand = before[1].lerp(before[2], 0.6);
        let way = facing.cross(before[2] - before[1]).normalize() * 0.05;
        assert!(studio.grab_to_swing(&camera, ray(hand)));
        studio.pull(eye, ray(hand + way), Follow::Limb);
        studio.drop_joint();
        // The arm before it stays, and the flesh is still under the pointer.
        let after = ["arm_left.1", "arm_left.2", "arm_left.3"].map(|name| place(&studio, name));
        assert!(after[0].distance(before[0]) < 1e-4 && after[1].distance(before[1]) < 1e-4);
        let off = after[1].lerp(after[2], 0.6) - hand - way;
        let off = off.reject_from(facing).length();
        assert!(off < 0.4 * way.length(), "{off}");
        // Right on a joint, the whole limb comes along.
        assert!(!studio.grab_to_swing(&camera, ray(after[1])));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_sample_arm_moves_like_an_arm() {
        let studio = Studio::new(crate::clawed_arm());
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        for i in 0..studio.handles().len() {
            let is_free = studio.turning_kind(i) == Kind::Free;
            assert!(!is_free || !studio.turns(i), "{}", studio.handle_name(i));
        }
        let at = |name: &str| studio.armature.find(name).unwrap();
        let bent = |name: &str, end: &str, by: f32| {
            let hinge = studio.armature.hinge(at(name)).unwrap();
            let mut pose = Pose::default();
            pose.bend(at(name), Quat::from_axis_angle(hinge.axis, by));
            let joints = studio.armature.joints(&pose);
            joints
                .iter()
                .find(|(joint, _)| *joint == at(end))
                .unwrap()
                .1
        };
        // The elbow only bends, all but straight and up to the shoulder.
        let elbow = studio.handle_named("elbow").unwrap();
        let grips = studio.turn_dial(elbow, &camera).unwrap().grips;
        assert!(matches!(grips[..], [(TurnGrip::Nod, _)]));
        let reach = |by| bent("elbow", "wrist", by).distance(bent("elbow", "shoulder", 0.0));
        let bone = |a, b| bent("elbow", a, 0.0).distance(bent("elbow", b, 0.0));
        let whole = bone("shoulder", "elbow") + bone("elbow", "wrist");
        let reaches = [-1.6, 1.6].map(|by| reach(by) / whole);
        assert!(reaches[0] > 0.98 && reaches[1] < 0.6, "{reaches:?}");
        // Fingers close into the palm, and never onto the back of the hand.
        for finger in ["pinky", "ring", "middle", "index"] {
            let knuckle = format!("{finger}.knuckle");
            let tip = format!("{finger}.tip");
            let front = studio.armature.limb_beyond(at("wrist"))[1];
            let out = |by| bent(&knuckle, &tip, by).dot(front);
            assert!(out(1.0) < out(0.0) - 0.03 && out(-1.0) < out(0.0) + 0.1);
        }
    }

    #[test]
    fn a_locked_joint_shows_that_it_goes_nowhere() {
        let (mut studio, camera, folder) = beast("stuck");
        let elbow = handle(&studio, "arm_left.2");
        studio.set_turning_kind(elbow, Kind::Locked);
        let dial = studio.turn_dial(elbow, &camera).unwrap();
        assert!(dial.grips.is_empty() && dial.stuck.len() == 3);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
