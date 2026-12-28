//! Posing jaws and eyelids.

use std::sync::Arc;

use flesh_kernel::{Mouth, Pose, PosedEye, PosedHead, Vec3, twin_name};

use super::{Change, Studio};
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

/// A jaw or an eyelid in the hand, to pose it.
pub(crate) struct FaceGrab {
    /// The head or eye.
    name: Arc<str>,
    pull: Pull,
    /// How far it was open.
    from: f32,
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
        Self::new(camera, hit, eye.turn * Vec3::Y * (LID * eye.size), false)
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
        Some(self.face_at(camera, ray)?.0)
    }

    fn face_at(&self, camera: &OrbitCamera, ray: Vec3) -> Option<(Arc<str>, Pull)> {
        let hit = self.flesh.raycast(camera.eye(), ray)?;
        if let Some(name) = self.eye_under(camera.eye(), ray) {
            let eye = self.flesh.eyes().iter().find(|eye| eye.name == name)?;
            return Some((name, Pull::lid(camera, eye, hit)));
        }
        let head = self.flesh.head_at(hit)?;
        let pull = Pull::jaw(camera, head, head.mouth?, hit, false)?;
        Some((head.name.clone(), pull))
    }

    /// Takes hold of the jaw or eyelid under a ray, to pose it. Returns false if there is
    /// none.
    pub fn face_press(&mut self, camera: &OrbitCamera, ray: Vec3) -> bool {
        let face = self.face_at(camera, ray);
        let grabbed = face.map(|(name, pull)| self.hold_face(name, pull));
        grabbed.is_some()
    }

    pub(super) fn hold_face(&mut self, name: Arc<str>, pull: Pull) {
        self.face_grab = Some(FaceGrab {
            from: self.opening(&name),
            before: self.pose.clone(),
            name,
            pull,
        });
    }

    /// Opens or shuts what is in hand, to follow the pointer.
    pub fn face_drag(&mut self, origin: Vec3, ray: Vec3) {
        let grab = self.face_grab.as_ref();
        let to = grab.and_then(|grab| {
            let by = grab.pull.by(origin, ray)?;
            Some((grab.name.clone(), grab.from + by))
        });
        if let Some((name, to)) = to {
            self.set_opening(&name, to);
            self.repose();
        }
    }

    /// Lets go of a jaw or an eyelid, as one step to undo.
    pub fn face_release(&mut self) {
        let Some(grab) = self.face_grab.take() else {
            return;
        };
        if self.pose.openings() != grab.before.openings() {
            let change = Change::Pose(grab.before);
            self.changes.push((self.strokes.len(), change));
            self.undone.clear();
        }
    }

    /// Whether a jaw or an eye is not as it is at rest.
    pub(super) fn is_face_posed(&self, name: &str) -> bool {
        self.pose.opening(name).is_some()
    }

    /// Poses a jaw or an eye with a dial.
    pub(super) fn turn_face(&mut self, name: &Arc<str>, to: f32) {
        if self.face_grab.is_none() {
            let pull = Pull {
                hit: Vec3::ZERO,
                facing: Vec3::Z,
                way: Vec3::Y,
            };
            self.hold_face(name.clone(), pull);
        }
        self.set_opening(name, to);
        self.repose();
    }

    /// How far a jaw or an eye is open now.
    pub(super) fn opening(&self, name: &str) -> f32 {
        let posed = self.pose.opening(name);
        posed.or(self.opening_at_rest(name)).unwrap_or(0.0)
    }

    fn opening_at_rest(&self, name: &str) -> Option<f32> {
        let mut heads = self.armature.heads().iter();
        let mut eyes = self.armature.eyes().iter();
        let head = heads.find(|head| *head.name == *name);
        let mut eye = || eyes.find(|eye| *eye.name == *name);
        match head {
            Some(head) => Some(head.mouth?.open),
            None => Some(eye()?.open),
        }
    }

    /// Opens a jaw or an eye this far, and its twin if the mirror is on.
    fn set_opening(&mut self, name: &str, to: f32) {
        let mut eyes = self.armature.eyes().iter();
        let most = if eyes.any(|eye| *eye.name == *name) {
            1.0
        } else {
            Mouth::WIDEST
        };
        let to = to.clamp(0.0, most);
        let twin = twin_name(name).filter(|_| self.mirror);
        for name in [Some(name.to_owned()), twin].into_iter().flatten() {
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
        }
    }
}
