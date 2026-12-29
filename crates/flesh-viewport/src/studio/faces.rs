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

/// What Pose would take hold of in a face.
#[derive(Clone, Debug, PartialEq)]
pub enum FacePart {
    Jaw(Arc<str>),
    Lids(Arc<str>),
    Ball(Arc<str>),
}

/// A slider for something in a face.
pub struct FaceDial {
    pub label: String,
    pub more: &'static str,
    pub value: f32,
    pub range: [f32; 2],
    /// Whether it opens by an angle.
    pub is_jaw: bool,
    names: Vec<Arc<str>>,
}

/// So many jaws get a slider each at most.
const MOST_JAWS: usize = 6;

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

    /// The same, and what that is.
    pub fn face_kind(&self, camera: &OrbitCamera, ray: Vec3) -> Option<FacePart> {
        let name = self.face_under(camera, ray)?;
        if self.flesh().heads().iter().any(|head| head.name == name) {
            return Some(FacePart::Jaw(name));
        }
        Some(match name.strip_suffix(".look_front") {
            Some(eye) => FacePart::Ball(eye.into()),
            None => FacePart::Lids(name),
        })
    }

    /// The edge of what can be opened, and the way that a pull opens it.
    pub fn face_lines(&self, face: &FacePart) -> [Vec<Vec3>; 2] {
        match face {
            FacePart::Jaw(name) => {
                let head = self.flesh().heads().iter().find(|head| head.name == *name);
                head.map_or_else(Default::default, |head| [head.lower_lip(), head.jaw_way()])
            }
            FacePart::Lids(name) | FacePart::Ball(name) => {
                let eye = self.flesh().eyes().iter().find(|eye| eye.name == *name);
                let rim = eye.map_or_else(Vec::new, |eye| {
                    const STEPS: usize = 40;
                    let edge = (0..=STEPS).map(|i| {
                        let turn = i as f32 / STEPS as f32 * std::f32::consts::TAU;
                        eye.lid(Vec2::from_angle(turn), 2.0)
                    });
                    edge.collect()
                });
                [rim, Vec::new()]
            }
        }
    }

    /// The jaws and eyelids of the creature, to open and shut.
    pub fn face_dials(&self) -> Vec<FaceDial> {
        let mouths = self.armature.heads().iter().filter(|head| {
            let is_first = twin_name(&head.name).is_none_or(|twin| {
                let mut before = self.armature.heads().iter();
                let mut before = before.by_ref().take_while(|own| own.name != head.name);
                !before.any(|own| *own.name == *twin)
            });
            head.mouth.is_some() && (is_first || !self.mirror)
        });
        let mouths: Vec<_> = mouths.map(|head| head.name.clone()).collect();
        let is_alone = mouths.len() == 1;
        let jaws = mouths.into_iter().take(MOST_JAWS).map(|name| FaceDial {
            label: match is_alone {
                true => "Jaw".to_owned(),
                false => format!("Jaw of {}", name.replace('_', " ")),
            },
            more: "You can also drag the lower jaw itself",
            value: self.opening(&name),
            range: [0.0, Mouth::WIDEST],
            is_jaw: true,
            names: vec![name],
        });
        let mut dials: Vec<_> = jaws.collect();
        let eyes = self.armature.eyes().iter().filter(|eye| eye.lids > 0);
        let names: Vec<Arc<str>> = eyes.map(|eye| eye.name.clone()).collect();
        if let Some(first) = names.first() {
            dials.push(FaceDial {
                label: "Eyelids".to_owned(),
                more: "Of all eyes together. Drag a lid to move only that one",
                value: self.opening(first),
                range: [0.0, 1.0],
                is_jaw: false,
                names,
            });
        }
        dials
    }

    /// Opens what one of these is for, until [`face_release`](Self::face_release).
    pub fn set_face_dial(&mut self, index: usize, to: f32) {
        let Some(dial) = self.face_dials().into_iter().nth(index) else {
            return;
        };
        for name in &dial.names {
            self.hold_to_turn(name);
            self.set_opening(name, to);
        }
        self.repose();
    }

    /// Opens or shuts all jaws, or all eyelids, in one step to undo.
    pub fn open_faces(&mut self, jaws: bool, open: bool) {
        /// How much of the widest a mouth opens at once.
        const OPEN: f32 = 0.6;
        for (index, dial) in self.face_dials().into_iter().enumerate() {
            if dial.is_jaw != jaws {
                continue;
            }
            let to = match (open, jaws) {
                (false, _) => dial.range[0],
                (true, false) => dial.range[1],
                (true, true) => dial.value.max(OPEN * dial.range[1]),
            };
            self.set_face_dial(index, to);
        }
        self.face_release();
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
        self.hold_to_turn(name);
        self.set_opening(name, to);
        self.repose();
    }

    /// So that all that a dial does until it is let go is one step to undo.
    fn hold_to_turn(&mut self, name: &Arc<str>) {
        if !self.in_hand.has::<FaceGrab>() {
            let pull = Pull {
                hit: Vec3::ZERO,
                facing: Vec3::Z,
                way: Vec3::Y,
            };
            self.hold_face(vec![(name.clone(), pull)]);
        }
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

    /// Whether there are more eyes than a mirror can pose at once.
    pub fn has_many_eyes(&self) -> bool {
        self.armature.eyes().len() > 2
    }

    /// Whether all eyes do what one of them is posed to do.
    pub fn eyes_together(&self) -> bool {
        self.eyes_together
    }

    pub fn set_eyes_together(&mut self, together: bool) {
        self.eyes_together = together;
    }

    /// The same part of all eyes that have it, to look the same way or be as open.
    fn all_eyes(&self, of: &str, part: &str, to: f32) -> Vec<(String, f32)> {
        let lid = part.strip_prefix(".lid").and_then(|lid| lid.parse().ok());
        let eyes = self.armature.eyes().iter().filter(|eye| match part {
            ".look_front" | ".look_up" => eye.has_ball,
            _ => eye.lids >= lid.unwrap_or(1),
        });
        // Eyes in front look at the same thing, as two of them do under a mirror.
        let flesh = self.flesh();
        let way = |name: &str| {
            let mut eyes = flesh.eyes().iter().filter(|_| part == ".look_front");
            let eye = eyes.find(|eye| *eye.name == *name);
            let eye = eye.filter(|eye| (eye.turn * Vec3::Z).z > IN_FRONT);
            eye.map_or(1.0, |eye| eye.front)
        };
        let to = to * way(of);
        eyes.map(|eye| (format!("{}{part}", eye.name), to * way(&eye.name)))
            .collect()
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
        let all = match &part {
            Some((eye, part)) if self.eyes_together && self.has_many_eyes() => {
                self.all_eyes(eye, part, to)
            }
            _ => [Some((name.to_owned(), to)), twin]
                .into_iter()
                .flatten()
                .collect(),
        };
        for (name, to) in all {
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

#[cfg(test)]
mod tests {
    use flesh_creature::Document;

    use super::*;

    #[test]
    fn seventeen_eyes_blink_as_one() {
        use std::fmt::Write as _;
        let mut text = "creature watcher {\n  anatomy {\n    bone body {\n      \
             points = [(0, 0, 0), (0, 0.4, 0)]\n      radius = 0.2\n    }\n"
            .to_owned();
        for i in 0..17 {
            let (across, up) = (0.4 * (i % 5) as f32 - 0.8, 0.1 + 0.2 * (i / 5) as f32);
            let lids = if i == 16 { 0 } else { 2 };
            writeln!(
                text,
                "    eye watch{i} {{\n      parent = body.points[{up}]\n      \
                 toward = ({across}, 0, 1)\n      size = 0.03\n      lids = {lids}\n    }}"
            )
            .unwrap();
        }
        text.push_str("  }\n}\n");
        let folder = std::env::temp_dir().join(format!("flesh-watcher-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("watcher.flesh");
        std::fs::write(&path, text).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(studio.has_many_eyes());
        let moved = |studio: &Studio| {
            let eyes = (0..17).filter(|i| studio.is_face_posed(&format!("watch{i}")));
            eyes.count()
        };

        studio.new_expression("eyeBlink");
        studio.turn_face(&"watch3".into(), 0.0);
        studio.face_release();
        assert_eq!(moved(&studio), 1);
        studio.undo();
        assert_eq!(moved(&studio), 0);

        // The one without lids stays out of it.
        studio.set_eyes_together(true);
        studio.turn_face(&"watch3".into(), 0.0);
        studio.face_release();
        assert_eq!(moved(&studio), 16);
        studio.finish_expression();
        assert_eq!(moved(&studio), 0);
        studio.express("eyeBlink", 1.0);
        let open = |studio: &Studio| {
            let eyes = studio.flesh().eyes().iter();
            eyes.flat_map(|eye| &eye.lids)
                .filter(|lid| lid.open > 0.01)
                .count()
        };
        assert_eq!(open(&studio), 0);
        studio.express("eyeBlink", 0.0);

        // They look the same way, not crosswise.
        studio.turn_face(&"watch3.look_front".into(), 0.4);
        studio.face_release();
        let flesh = studio.flesh();
        let mut turned = flesh.eyes().iter().map(|eye| {
            let ahead = eye.turn.inverse() * (eye.gaze * Vec3::Z);
            ahead.x
        });
        let first = turned.next().unwrap();
        assert!(first.abs() > 0.2);
        assert!(turned.all(|x| (x - first).abs() < 1e-3));
    }
}
