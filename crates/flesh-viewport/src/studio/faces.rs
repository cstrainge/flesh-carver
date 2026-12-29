//! Posing jaws and eyelids.

use std::sync::Arc;

use flesh_kernel::{Eye, Mouth, Pose, PosedEye, PosedHead, Vec2, Vec3, twin_name};

use super::Studio;
use crate::OrbitCamera;

/// What is seen moving by less than this, relative to how much it does, goes by up and down
/// on the screen instead.
const LEAST_SEEN: f32 = 0.3;
/// This close to how it is at rest counts as at rest.
const AT_REST: f32 = 0.01;
/// How far the upper lid goes from shut to wide open, relative to the size of the eye.
const LID: f32 = 0.8;
/// How far a jaw opens while playing, in radians, if nothing says how the creature moves.
const BITE: f32 = 0.6;
/// How often eyes blink while playing, and how long that takes, in seconds.
const BLINK_EVERY: f32 = 3.7;
const BLINK: f32 = 0.25;
/// The furthest that an eyeball turns, in radians.
const MOST_LOOK: f32 = 0.8;
/// Eyes that face ahead at least this much look at one thing together.
const IN_FRONT: f32 = 0.6;

/// A jaw or an eyelid in the hand, to pose it.
pub(crate) struct FaceGrab {
    /// The names of what it opens or turns, and how far each was.
    pulls: Vec<(Arc<str>, Pull, f32)>,
    before: Pose,
}

/// How the pointer opens something.
pub(crate) struct Pull {
    /// Where it took hold, and the way the camera faced.
    hit: Vec3,
    facing: Vec3,
    /// Where that goes for each unit that it opens, as seen from the camera.
    way: Vec3,
}

impl Pull {
    fn new(camera: &OrbitCamera, hit: Vec3, way: Vec3, is_down: bool) -> Self {
        let [_, up, facing] = camera.axes();
        let seen = way.reject_from_normalized(facing);
        let sign = if is_down { -1.0 } else { 1.0 };
        let is_seen = seen.length() >= LEAST_SEEN * way.length();
        Self {
            hit,
            facing,
            way: if is_seen {
                seen
            } else {
                up * sign * way.length()
            },
        }
    }

    /// Something that a pull of `way` changes by 1.
    pub(crate) fn along(camera: &OrbitCamera, hit: Vec3, way: Vec3) -> Self {
        Self::new(camera, hit, way, false)
    }

    /// The jaw of a head. The upper one can be pulled away from the lower one too, if
    /// `both` are to be had.
    pub(crate) fn jaw(
        camera: &OrbitCamera,
        head: &PosedHead,
        mouth: Mouth,
        hit: Vec3,
        both: bool,
    ) -> Option<Self> {
        let at = head.inside(hit);
        let way = head.posed.turn * mouth.turning(at) * head.posed.length;
        let is_lower = head.mouth.is_none() || mouth.is_on_jaw(at);
        let pull = Self::new(camera, hit, way, true);
        (is_lower || both).then(|| Self {
            way: if is_lower { pull.way } else { -pull.way },
            ..pull
        })
    }

    fn lid(camera: &OrbitCamera, eye: &PosedEye, hit: Vec3) -> Self {
        // The lid that comes from where the pointer is.
        let at = (eye.turn.inverse() * (hit - eye.center)).truncate();
        let lids = eye.lids.iter().map(|lid| lid.way);
        let way = lids.max_by(|a, b| a.dot(at).total_cmp(&b.dot(at)));
        let way = way.unwrap_or(Vec2::Y).extend(0.0);
        Self::new(camera, hit, eye.turn * way * (LID * eye.size), false)
    }

    /// How much further open a ray pulls it. `None` if that misses.
    pub(crate) fn by(&self, origin: Vec3, ray: Vec3) -> Option<f32> {
        let ahead = (self.hit - origin).dot(self.facing) / ray.dot(self.facing);
        let pull = origin + ray * ahead - self.hit;
        let by = pull.dot(self.way) / self.way.length_squared();
        (ahead > 0.0 && by.is_finite()).then_some(by)
    }
}

impl Studio {
    /// The lower jaw or the eye under a ray that Pose would take hold of.
    pub fn face_under(&self, camera: &OrbitCamera, ray: Vec3) -> Option<Arc<str>> {
        Some(self.face_at(camera, ray)?.swap_remove(0).0)
    }

    fn face_at(&self, camera: &OrbitCamera, ray: Vec3) -> Option<Vec<(Arc<str>, Pull)>> {
        let hit = self.seen().raycast(camera.eye(), ray)?;
        if let Some(name) = self.eye_under(camera.eye(), ray) {
            let eye = self.flesh().eyes().iter().find(|eye| eye.name == name)?;
            if self
                .flesh()
                .eye_at(hit)
                .is_some_and(|seen| seen.name == name)
            {
                let part = |part: &str| format!("{name}.{part}").into();
                let turning = |way: Vec3| Pull::along(camera, hit, eye.turn * way * eye.size);
                return Some(vec![
                    (part("look_front"), turning(Vec3::X * eye.front)),
                    (part("look_up"), turning(Vec3::Y)),
                ]);
            }
            return (!eye.lids.is_empty()).then(|| vec![(name, Pull::lid(camera, eye, hit))]);
        }
        let head = self.flesh().head_at(hit)?;
        let pull = Pull::jaw(camera, head, head.mouth?, hit, false)?;
        Some(vec![(head.name.clone(), pull)])
    }

    /// Takes hold of the jaw or eyelid under a ray, to pose it. Returns false if there is
    /// none.
    pub fn face_press(&mut self, camera: &OrbitCamera, ray: Vec3) -> bool {
        let face = self.face_at(camera, ray);
        let grabbed = face.map(|pulls| self.hold_face(pulls));
        grabbed.is_some()
    }

    pub(super) fn hold_face(&mut self, pulls: Vec<(Arc<str>, Pull)>) {
        let pulls = pulls.into_iter().map(|(name, pull)| {
            let from = self.opening(&name);
            (name, pull, from)
        });
        self.take_hold(FaceGrab {
            pulls: pulls.collect(),
            before: self.pose.clone(),
        });
    }

    /// Opens or shuts what is in hand, to follow the pointer.
    pub fn face_drag(&mut self, origin: Vec3, ray: Vec3) {
        let pulls = self
            .in_hand
            .get::<FaceGrab>()
            .into_iter()
            .flat_map(|grab| &grab.pulls);
        let to = pulls.filter_map(|(name, pull, from)| {
            let by = pull.by(origin, ray)?;
            Some((name.clone(), from + by))
        });
        let to: Vec<_> = to.collect();
        if !to.is_empty() {
            to.iter().for_each(|(name, to)| self.set_opening(name, *to));
            self.repose();
        }
    }

    /// Lets go of a jaw or an eyelid, as one step to undo.
    pub fn face_release(&mut self) {
        let Some(grab) = self.in_hand.take::<FaceGrab>() else {
            return;
        };
        let before = &grab.before;
        if self.pose.openings() != before.openings()
            || self.pose.expressions() != before.expressions()
        {
            self.note_pose(grab.before);
        }
    }

    /// Whether a jaw or an eye is not as it is at rest.
    pub(super) fn is_face_posed(&self, name: &str) -> bool {
        self.pose.opening(name).is_some()
    }

    /// Poses a jaw or an eye with a dial.
    pub(super) fn turn_face(&mut self, name: &Arc<str>, to: f32) {
        if !self.in_hand.has::<FaceGrab>() {
            let pull = Pull {
                hit: Vec3::ZERO,
                facing: Vec3::Z,
                way: Vec3::Y,
            };
            self.hold_face(vec![(name.clone(), pull)]);
        }
        self.set_opening(name, to);
        self.repose();
    }

    /// How far a jaw or an eye is open now.
    pub(super) fn opening(&self, name: &str) -> f32 {
        let posed = self.pose.opening(name);
        posed.or(self.opening_at_rest(name)).unwrap_or(0.0)
    }

    /// The eye that something in a pose is of, and which part of it.
    fn eye_part<'a>(&self, name: &'a str) -> Option<(&Eye, &'a str)> {
        let mut eyes = self.armature.eyes().iter();
        eyes.find_map(|eye| {
            let part = name.strip_prefix(&*eye.name)?;
            (part.is_empty() || part.starts_with('.')).then_some((eye, part))
        })
    }

    fn opening_at_rest(&self, name: &str) -> Option<f32> {
        let mut heads = self.armature.heads().iter();
        if let Some(head) = heads.find(|head| *head.name == *name) {
            return Some(head.mouth?.open);
        }
        let (eye, part) = self.eye_part(name)?;
        Some(match part {
            ".look_front" => eye.look.x,
            ".look_up" => eye.look.y,
            _ => eye.open,
        })
    }

    /// Opens a jaw or an eye this far, and its twin if the mirror is on.
    fn set_opening(&mut self, name: &str, to: f32) {
        let part = self
            .eye_part(name)
            .map(|(eye, part)| (eye.name.clone(), part));
        let [least, most] = match &part {
            Some((_, ".look_front" | ".look_up")) => [-MOST_LOOK, MOST_LOOK],
            Some(_) => [0.0, 1.0],
            None => [0.0, Mouth::WIDEST],
        };
        let to = to.clamp(least, most);
        let twin = match &part {
            Some((eye, part)) => twin_name(eye).map(|eye| format!("{eye}{part}")),
            None => twin_name(name),
        };
        // Two eyes in front look at the same thing, but those on the sides of a head do the
        // same as each other.
        let mut eyes = self.flesh().eyes().iter();
        let crosses = part.as_ref().is_some_and(|(name, part)| {
            let eye = eyes.find(|eye| eye.name == *name);
            *part == ".look_front" && eye.is_some_and(|eye| (eye.turn * Vec3::Z).z > IN_FRONT)
        });
        let other = if crosses { -to } else { to };
        let twin = twin.filter(|_| self.mirror).map(|twin| (twin, other));
        for (name, to) in [Some((name.to_owned(), to)), twin].into_iter().flatten() {
            if let Some(rest) = self.opening_at_rest(&name) {
                let is_open = (to - rest).abs() > AT_REST;
                self.pose.open(&name, is_open.then_some(to));
            }
        }
    }

    /// Whether there is a mouth or an eye.
    pub(super) fn has_face(&self) -> bool {
        let mut heads = self.armature.heads().iter();
        heads.any(|head| head.mouth.is_some()) || !self.armature.eyes().is_empty()
    }

    /// Whether there is anything to blink with.
    pub fn has_lids(&self) -> bool {
        self.armature.eyes().iter().any(|eye| eye.lids > 0)
    }

    /// Whether there are eyeballs to turn.
    pub fn has_gaze(&self) -> bool {
        self.armature.eyes().iter().any(|eye| eye.has_ball)
    }

    /// Turns all eyes to a point, as far as they go, as one step to undo.
    pub fn look_at(&mut self, point: Vec3) {
        let before = self.pose.clone();
        for eye in self.flesh.eyes().iter().filter(|eye| eye.has_ball) {
            let way = eye.turn.inverse() * (point - eye.center).normalize_or(eye.turn * Vec3::Z);
            let front = eye.front * way.x.atan2(way.z);
            let up = way.y.clamp(-1.0, 1.0).asin();
            for (part, to) in [("look_front", front), ("look_up", up)] {
                let to = to.clamp(-MOST_LOOK, MOST_LOOK);
                self.pose.open(&format!("{}.{part}", eye.name), Some(to));
            }
        }
        if self.pose.openings() != before.openings() {
            self.note_pose(before);
            self.repose();
        }
    }

    /// Puts jaws and eyes in `pose` on their way from rest, at 0, to `goal`, at 1. Eyes
    /// blink. If the creature does not move otherwise, `bites` opens and shuts its jaws.
    pub(super) fn play_face(
        &self,
        pose: &mut Pose,
        goal: &Pose,
        amount: f32,
        seconds: f32,
        bites: bool,
    ) {
        let between = |rest: f32, to: f32| rest + (to - rest) * amount;
        for head in self.armature.heads() {
            let Some(mouth) = head.mouth else {
                continue;
            };
            let bite = if mouth.open < 0.5 * BITE { BITE } else { 0.0 };
            let to = goal.opening(&head.name).or(bites.then_some(bite));
            pose.open(&head.name, to.map(|to| between(mouth.open, to)));
        }
        // The first one comes soon.
        let blink = (seconds + 0.6 * BLINK_EVERY) % BLINK_EVERY / BLINK;
        let lids = (2.0 * blink - 1.0).abs().min(1.0);
        for eye in self.armature.eyes() {
            let to = goal.opening(&eye.name).unwrap_or(eye.open);
            pose.open(&eye.name, Some(between(eye.open, to) * lids));
            for i in 1..=eye.lids {
                let name = format!("{}.lid{i}", eye.name);
                let own = goal.opening(&name);
                pose.open(&name, own.map(|own| between(eye.open, own) * lids));
            }
            for (part, rest) in [("look_front", eye.look.x), ("look_up", eye.look.y)] {
                let name = format!("{}.{part}", eye.name);
                let to = goal.opening(&name);
                pose.open(&name, to.map(|to| between(rest, to)));
            }
        }
    }
}
