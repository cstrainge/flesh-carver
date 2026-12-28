//! Opening eyes in the skin, and moving them around.

use std::sync::Arc;

use flesh_creature::Called;
use flesh_kernel::{Eye, Field, Pupil, Seat, Side, Vec3};

use super::{Body, Change, Studio};
use crate::{Dial, OrbitCamera};

/// The radius of a first eye, relative to how far the skin there is from the bone.
const SIZE: f32 = 0.3;
/// The smallest and largest eyes, in meters.
const SIZES: [f32; 2] = [0.002, 0.08];
/// How near the middle an eye has to be to be the only one, as a share of straight ahead.
const MIDDLE: f32 = 0.12;
/// The lids count as the eye too, up to here from its middle, relative to its size.
const LIDS: f32 = 1.25;

/// An eye in the hand, or one that is being tuned.
pub(crate) struct EyeGrab {
    before: Body,
    /// The body without this eye and its twin, to feel for the skin.
    bare: Field,
    /// `None` while it is new.
    name: Option<Arc<str>>,
    eye: Eye,
}

impl Studio {
    fn eye_named(&self, name: &str) -> Option<&Eye> {
        self.armature.eyes().iter().find(|eye| *eye.name == *name)
    }

    /// The eye under a ray, by its ball or its lids.
    pub fn eye_under(&self, origin: Vec3, ray: Vec3) -> Option<Arc<str>> {
        let hit = self.flesh.raycast(origin, ray)?;
        let away = |eye: &flesh_kernel::PosedEye| hit.distance(eye.center) / eye.size;
        let eyes = self.flesh.eyes().iter().filter(|eye| away(eye) < LIDS);
        let nearest = eyes.min_by(|a, b| away(a).total_cmp(&away(b)));
        nearest.map(|eye| eye.name.clone())
    }

    /// Takes hold of the eye under a ray, or opens a new one there. Returns false if there
    /// is no skin.
    pub fn eye_press(&mut self, camera: &OrbitCamera, ray: Vec3) -> bool {
        if let Some(name) = self.eye_under(camera.eye(), ray) {
            self.eye_in_hand = Some(name.clone());
            self.eye_grab = self.hold_eye(&name);
            return self.eye_grab.is_some();
        }
        let hit = self.flesh.raycast(camera.eye(), ray);
        let hit = hit.filter(|hit| !self.flesh.is_hard_at(*hit));
        let Some(eye) = hit.and_then(|hit| self.new_eye(hit)) else {
            return false;
        };
        let grab = EyeGrab {
            before: self.body(),
            bare: self.flesh.clone(),
            name: None,
            eye,
        };
        self.show_eye(&grab);
        self.eye_grab = Some(grab);
        true
    }

    /// An eye like the last one.
    fn new_eye(&self, hit: Vec3) -> Option<Eye> {
        let eye = Eye::on("new", &self.flesh, hit, 1.0)?;
        let last = self.eye_in_hand.as_ref();
        let last = last.and_then(|name| self.eye_named(name));
        let last = last.or(self.armature.eyes().last());
        let size = || {
            let bone = &self.flesh.part(&eye.home)?.posed;
            let seat = bone.start().lerp(bone.end(), eye.along);
            Some((SIZE * hit.distance(seat)).clamp(SIZES[0], SIZES[1]))
        };
        Some(match last {
            Some(last) => Eye {
                size: last.size,
                open: last.open,
                tilt: last.tilt,
                pupil: last.pupil,
                ..eye
            },
            None => Eye {
                size: size()?,
                ..eye
            },
        })
    }

    fn hold_eye(&self, name: &Arc<str>) -> Option<EyeGrab> {
        let before = self.body();
        let mut bare = before.armature.clone();
        bare.remove_eye(name);
        if let Some(twin) = self.other(name) {
            bare.remove_eye(&twin);
        }
        Some(EyeGrab {
            bare: bare.compile_posed(&self.pose).ok()?,
            before,
            name: Some(name.clone()),
            eye: self.eye_named(name)?.clone(),
        })
    }

    /// Moves the eye in hand over the skin, to where a ray meets it.
    pub fn eye_drag(&mut self, origin: Vec3, ray: Vec3) {
        let Some(mut grab) = self.eye_grab.take() else {
            return;
        };
        let hit = grab.bare.raycast(origin, ray);
        let there = hit.and_then(|hit| Eye::on("new", &grab.bare, hit, 1.0));
        if let Some(there) = there {
            grab.eye = Eye {
                home: there.home,
                along: there.along,
                toward: there.toward,
                ..grab.eye
            };
            self.show_eye(&grab);
        }
        self.eye_grab = Some(grab);
    }

    /// Makes the eye in hand bigger or smaller.
    pub fn eye_wheel(&mut self, factor: f32) {
        self.tune_eye(|eye| eye.size = (eye.size * factor).clamp(SIZES[0], SIZES[1]));
    }

    /// Lets go of an eye, as one step to undo.
    pub fn eye_release(&mut self) {
        self.face_release();
        let Some(grab) = self.eye_grab.take() else {
            return;
        };
        if self.armature.eyes() == grab.before.armature.eyes() {
            if let Some(document) = &mut self.document {
                document.cancel();
            }
            return;
        }
        let change = Change::Shape(grab.before);
        self.changes.push((self.strokes.len(), change));
        self.undone.clear();
        if let Some(document) = &mut self.document {
            document.release();
        }
    }

    /// Puts the eye in hand on the body as it was before, and its twin if the mirror is on.
    fn show_eye(&mut self, grab: &EyeGrab) {
        let body = &grab.before.armature;
        let mut eye = grab.eye.clone();
        let is_twin = |name: &Arc<str>| self.other(name).is_some();
        let has_twin = grab.name.as_ref().is_some_and(is_twin);
        let is_in_middle = |home: &str| body.find(home).is_some_and(|home| body.is_in_middle(home));
        if self.mirror
            && !has_twin
            && is_in_middle(&eye.home)
            && eye.toward.x.abs() < MIDDLE * eye.toward.length()
        {
            eye.toward.x = 0.0;
        }
        let twin = eye.twin(body).filter(|_| self.mirror);
        let shown = match &grab.name {
            Some(name) => {
                let twin = twin.zip(self.other(name));
                self.change_eye(body, eye, twin.map(|(twin, name)| Eye { name, ..twin }))
            }
            None => self.open_eye(body, eye, twin),
        };
        if shown.is_some() {
            self.repose();
        }
    }

    fn change_eye(
        &mut self,
        body: &flesh_kernel::Armature,
        eye: Eye,
        twin: Option<Eye>,
    ) -> Option<()> {
        if let Some(document) = &mut self.document {
            document.cancel();
            if !document.set_eye(&eye) {
                document.cancel();
                return None;
            }
            if let Some(twin) = twin {
                document.also(|document| document.set_eye(&twin));
            }
            self.armature = document.build().armature?;
        } else {
            self.armature = body.clone();
            for eye in [Some(eye), twin].into_iter().flatten() {
                if let Some(old) = self.armature.eye_mut(&eye.name) {
                    *old = eye;
                }
            }
        }
        Some(())
    }

    fn open_eye(
        &mut self,
        body: &flesh_kernel::Armature,
        mut eye: Eye,
        twin: Option<Eye>,
    ) -> Option<()> {
        let called = match (&twin, Side::of(&eye.home)) {
            (None, _) => Called::Alone,
            (_, Some(side)) => Called::On(side),
            (_, None) => {
                let rest = body.compile().ok()?;
                let seat: Seat = body.seat_at_rest(&rest, &eye.home, eye.along)?;
                let is_left = (seat.turn * eye.toward).x > 0.0;
                Called::On(if is_left { Side::Left } else { Side::Right })
            }
        };
        if let Some(document) = &mut self.document {
            document.cancel();
            let name = document.add_eye(&eye, called)?;
            if let Some(twin) = twin {
                document.also(|document| document.add_eye(&twin, Called::TwinOf(&name)));
            }
            self.armature = document.build().armature?;
            self.eye_in_hand = Some(name.into());
            return Some(());
        }
        self.armature = body.clone();
        let mut names = (1..).map(|i| format!("eye{i}"));
        let name: Arc<str> = names.find(|name| self.eye_named(name).is_none())?.into();
        eye.name = name.clone();
        self.armature.add_eye(eye);
        self.eye_in_hand = Some(name);
        Some(())
    }

    /// The eye that was in hand last.
    pub fn tuned_eye(&self) -> Option<&Eye> {
        self.eye_named(self.eye_in_hand.as_ref()?)
    }

    pub fn eye_dials(&self) -> Vec<Dial> {
        let Some(eye) = self.tuned_eye() else {
            return Vec::new();
        };
        let dial = |label: &str, value, range| Dial {
            label: label.to_owned(),
            value,
            range,
        };
        vec![
            dial("Size", eye.size, SIZES),
            dial("Open", self.opening(&eye.name), [0.0, 1.0]),
            dial("Angry", eye.tilt, [-0.8, 0.8]),
        ]
    }

    pub fn set_eye_dial(&mut self, index: usize, value: f32) {
        let name = self.tuned_eye().map(|eye| eye.name.clone());
        if let Some(name) = name.filter(|name| index == 1 && self.is_face_posed(name)) {
            return self.turn_face(&name, value);
        }
        self.tune_eye(|eye| match index {
            0 => eye.size = value,
            1 => eye.open = value,
            _ => eye.tilt = value,
        });
    }

    /// Gives the eye that was in hand last another pupil, as one step to undo.
    pub fn set_pupil(&mut self, pupil: Pupil) {
        self.tune_eye(|eye| eye.pupil = pupil);
        self.eye_release();
    }

    fn tune_eye(&mut self, change: impl FnOnce(&mut Eye)) {
        if self.eye_grab.is_none() {
            let name = self.eye_in_hand.clone();
            self.eye_grab = name.and_then(|name| self.hold_eye(&name));
        }
        let Some(mut grab) = self.eye_grab.take() else {
            return;
        };
        change(&mut grab.eye);
        self.show_eye(&grab);
        self.eye_grab = Some(grab);
    }

    /// Takes an eye out of the creature. Returns false if there is none by that name, or if
    /// the creature's file inherits it.
    pub fn eye_delete(&mut self, name: &str) -> bool {
        if self.eye_named(name).is_none() {
            return false;
        }
        let before = self.body();
        let twin = self.other(name);
        if let Some(document) = &mut self.document {
            if !document.delete_eye(name) {
                document.cancel();
                return false;
            }
            if let Some(twin) = &twin {
                document.also(|document| document.delete_eye(twin));
            }
            document.release();
        }
        self.armature.remove_eye(name);
        if let Some(twin) = &twin {
            self.armature.remove_eye(twin);
        }
        self.changes
            .push((self.strokes.len(), Change::Shape(before)));
        self.undone.clear();
        self.repose();
        true
    }
}

#[cfg(test)]
mod tests {
    use flesh_creature::Document;

    use super::*;

    #[test]
    fn eyes_open_in_pairs_and_move_together() {
        let folder = std::env::temp_dir().join(format!("flesh-eyes-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("beast.flesh");
        let mut studio = Studio::open(Document::create(&path).unwrap()).unwrap();
        studio.set_mirror(true);
        let text = |studio: &Studio| studio.document.as_ref().unwrap().text();
        let bare = text(&studio);
        let (middle, radius) = studio.flesh().bounding_sphere();
        let mut camera = OrbitCamera::framing((middle, radius));
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        let ray = |x: f32, y: f32| {
            let at = camera.locate(middle + Vec3::new(x, y, 0.7) * radius);
            camera.ray(at[0], at[1])
        };

        // Pressed near the middle, and pulled to the side.
        assert!(studio.eye_press(&camera, ray(0.02, 0.2)));
        assert_eq!(studio.armature.eyes().len(), 1);
        studio.eye_drag(camera.eye(), ray(0.4, 0.2));
        studio.eye_release();
        let eyes = |studio: &Studio| -> Vec<Vec3> {
            studio.flesh.eyes().iter().map(|eye| eye.center).collect()
        };
        let [a, b] = eyes(&studio)[..] else {
            panic!("{} eyes", eyes(&studio).len());
        };
        assert!(
            (a.x + b.x).abs() < 1e-3 && (a.y - b.y).abs() < 1e-3,
            "{a} {b}"
        );
        assert!(a.x.abs() > 0.2 * radius);
        let pair = text(&studio);

        // The one on the other side takes this one along.
        assert!(studio.eye_press(&camera, ray(-0.4, 0.2)));
        studio.eye_drag(camera.eye(), ray(-0.4, 0.4));
        studio.eye_wheel(1.2);
        studio.eye_release();
        let [c, d] = eyes(&studio)[..] else {
            panic!("an eye got lost");
        };
        assert!(c.y > a.y + 0.05 * radius && (c.y - d.y).abs() < 1e-3);
        studio.set_eye_dial(1, 0.3);
        studio.eye_release();
        studio.set_pupil(Pupil::Slit);
        assert!(studio.armature.eyes().iter().all(|eye| eye.open == 0.3));

        // Pose pulls the lids open and shut, on both sides.
        let shape = text(&studio);
        let eye = studio.flesh.eyes()[0].center;
        let lid = |up: f32| {
            let at = camera.locate(eye + Vec3::Y * up);
            camera.ray(at[0], at[1])
        };
        assert!(studio.face_press(&camera, lid(0.0)));
        studio.face_drag(camera.eye(), lid(0.1 * radius));
        studio.face_release();
        let lids = |studio: &Studio| -> Vec<f32> {
            studio.flesh.eyes().iter().map(|eye| eye.open).collect()
        };
        let [a, b] = lids(&studio)[..] else {
            panic!("an eye got lost");
        };
        assert!(a > 0.4 && a == b, "{a} {b}");
        assert_eq!(text(&studio), shape);
        studio.undo();
        assert_eq!(lids(&studio), [0.3, 0.3]);
        // They blink now and then.
        assert!(studio.can_play());
        let blinks = (0..100).map(|i| {
            studio.play(0.0, 0.05 * i as f32);
            lids(&studio)[0]
        });
        let blinks: Vec<_> = blinks.collect();
        assert!(blinks.iter().any(|open| *open < 0.1));
        assert!(blinks.iter().filter(|open| **open == 0.3).count() > 80);
        studio.stop_playing();

        // It is all in the file.
        studio.save().unwrap();
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert_eq!(again.armature.eyes(), studio.armature.eyes());
        let name = studio.armature.eyes()[0].name.clone();
        assert!(studio.eye_delete(&name));
        assert_eq!(text(&studio), bare);
        for _ in 0..4 {
            studio.undo();
        }
        assert_eq!(text(&studio), pair);
        studio.undo();
        assert_eq!(text(&studio), bare);
        assert!(studio.flesh.eyes().is_empty());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
