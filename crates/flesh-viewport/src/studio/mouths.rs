//! Cutting mouths into heads, and opening their jaws.

use std::sync::Arc;

use flesh_kernel::{Mouth, Vec3, twin_name};

use super::{Studio, faces::Pull};
use crate::{Dial, OrbitCamera};

/// What a click on a head with the Hand, head tool puts there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feature {
    Eye,
    Mouth,
}

/// Whether it shows. A mouth without a corner is only there in the file.
fn is_cut(mouth: Mouth) -> bool {
    mouth.corner < Mouth::NONE - 1e-3
}

/// A jaw in the hand.
pub(crate) struct JawGrab {
    head: Arc<str>,
    pull: Pull,
    /// The mouth as it was.
    from: Mouth,
}

impl Studio {
    /// What a click with the Hand, head tool makes, if that is not to pull out a limb.
    pub fn feature(&self) -> Option<Feature> {
        self.feature
    }

    pub fn set_feature(&mut self, feature: Option<Feature>) {
        self.feature = feature;
    }

    fn mouth_of(&self, head: &str) -> Option<Mouth> {
        let mut heads = self.armature.heads().iter();
        heads.find(|now| *now.name == *head)?.mouth
    }

    /// The head under a ray, and whether it has a mouth.
    pub fn mouth_under(&self, origin: Vec3, ray: Vec3) -> Option<bool> {
        let hit = self.flesh.raycast(origin, ray)?;
        Some(self.flesh.head_at(hit)?.mouth.is_some_and(is_cut))
    }

    /// Selects the mouth of the head under a ray, to tune it. Returns false if there is none.
    pub fn pick_mouth(&mut self, origin: Vec3, ray: Vec3) -> bool {
        let hit = self.flesh.raycast(origin, ray);
        let head = hit.and_then(|hit| self.flesh.head_at(hit));
        let Some(head) = head.filter(|head| head.mouth.is_some_and(is_cut)) else {
            return false;
        };
        self.mouth_in_hand = Some(head.name.clone());
        true
    }

    /// Takes hold of the jaw under a ray. A head without a mouth gets one there first.
    /// Returns false if there is no head, or if the creature's file keeps it as it is.
    pub fn jaw_press(&mut self, camera: &OrbitCamera, ray: Vec3) -> bool {
        let grab = self.flesh.raycast(camera.eye(), ray).and_then(|hit| {
            let head = self.flesh.head_at(hit)?;
            let at = head.inside(hit);
            let from = head
                .mouth
                .filter(|mouth| is_cut(*mouth))
                .unwrap_or_else(|| {
                    let last = self.mouth_of(&head.name).unwrap_or_default();
                    let corner = Mouth::default().corner;
                    Mouth { corner, ..last }.through(at)
                });
            let pull = Pull::jaw(camera, head, from, hit, true)?;
            let head = head.name.clone();
            Some(JawGrab { head, pull, from })
        });
        let Some(grab) = grab else {
            return false;
        };
        let is_there = self.flesh.heads().iter();
        let mut is_there = is_there.filter(|head| head.name == grab.head);
        let is_new = is_there.all(|head| !head.mouth.is_some_and(is_cut));
        if is_new && !self.set_mouth(&grab.head, grab.from) {
            self.drop_joint();
            return false;
        }
        self.mouth_in_hand = Some(grab.head.clone());
        if self.is_face_posed(&grab.head) {
            // How it is at rest would not show.
            self.hold_face(grab.head, grab.pull);
            return true;
        }
        self.jaw_grab = Some(grab);
        true
    }

    /// Closes up the mouth that was in hand last, as if it was never cut. Returns false if
    /// there is none, or if the creature's file keeps it.
    pub fn mouth_delete(&mut self) -> bool {
        let Some((head, mouth)) = self.tuned_mouth() else {
            return false;
        };
        let gone = Mouth {
            corner: Mouth::NONE,
            open: 0.0,
            ..mouth
        };
        let is_gone = self.set_mouth(&head, gone);
        self.drop_joint();
        is_gone
    }

    /// Opens or shuts the jaw in hand, to follow the pointer.
    pub fn jaw_drag(&mut self, origin: Vec3, ray: Vec3) {
        self.face_drag(origin, ray);
        let Some(grab) = &self.jaw_grab else {
            return;
        };
        let Some(by) = grab.pull.by(origin, ray) else {
            return;
        };
        let mouth = Mouth {
            open: grab.from.open + by,
            ..grab.from
        };
        let head = grab.head.clone();
        self.set_mouth(&head, mouth.limited());
    }

    /// Lets go of a jaw or its dials, as one step to undo.
    pub fn jaw_release(&mut self) {
        self.jaw_grab = None;
        self.face_release();
        self.drop_joint();
    }

    /// Gives a head this mouth, and its twin if the mirror is on. Returns false if the
    /// creature's file keeps that from changing.
    fn set_mouth(&mut self, head: &str, mouth: Mouth) -> bool {
        let twin = twin_name(head).filter(|_| self.mirror);
        self.hold_all();
        let Some(document) = &mut self.document else {
            if let Some(head) = self.armature.head_mut(head) {
                head.mouth = Some(mouth);
            }
            self.reshaped();
            return true;
        };
        if !document.set_mouth(head, &mouth) {
            return false;
        }
        if let Some(twin) = twin {
            document.also(|document| document.set_mouth(&twin, &mouth));
        }
        let Some(armature) = document.build().armature else {
            return false;
        };
        self.armature = armature;
        self.reshaped();
        true
    }

    /// The head whose mouth was in hand last, or else the first that has one.
    fn tuned_mouth(&self) -> Option<(Arc<str>, Mouth)> {
        let last = self.mouth_in_hand.as_ref();
        let last = last.and_then(|head| Some((head.clone(), self.mouth_of(head)?)));
        let mut heads = self.armature.heads().iter();
        let last = last.filter(|(_, mouth)| is_cut(*mouth));
        last.or_else(|| {
            heads.find_map(|head| Some((head.name.clone(), head.mouth.filter(|m| is_cut(*m))?)))
        })
    }

    pub fn mouth_dials(&self) -> Vec<Dial> {
        let Some((head, mouth)) = self.tuned_mouth() else {
            return Vec::new();
        };
        let dial = |label: &str, value, range| Dial {
            label: label.to_owned(),
            value,
            range,
        };
        vec![
            dial("Open", self.opening(&head), [0.0, Mouth::WIDEST]),
            dial("Wide", 1.0 - mouth.corner, [1.0 - Mouth::NONE, 0.6]),
            dial("Low", mouth.line, [-0.2, 0.4]),
            dial("Smile", mouth.smile, [-1.0, 1.0]),
            dial("Teeth", mouth.teeth as f32, [0.0, Mouth::MOST_TEETH as f32]),
            dial("Long", mouth.long, [0.01, 0.1]),
            dial("Fangs", mouth.fangs, [0.0, 1.0]),
        ]
    }

    pub fn set_mouth_dial(&mut self, index: usize, value: f32) {
        let Some((head, mut mouth)) = self.tuned_mouth() else {
            return;
        };
        if index == 0 && self.is_face_posed(&head) {
            return self.turn_face(&head, value);
        }
        match index {
            0 => mouth.open = value,
            1 => mouth.corner = 1.0 - value,
            2 => mouth.line = value,
            3 => mouth.smile = value,
            4 => mouth.teeth = value.round() as usize,
            5 => mouth.long = value,
            _ => mouth.fangs = value,
        }
        self.set_mouth(&head, mouth.limited());
    }
}

#[cfg(test)]
mod tests {
    use flesh_creature::Document;
    use flesh_kernel::Side;

    use super::*;

    /// A chest with a head on each side.
    const BEAST: &str = "creature beast {
  anatomy {
    bone chest {
      points = [(0, 0, 0), (0, 0.3, 0)]
      radius = [0.1, 0.08]
    }
    bone neck_left {
      parent = chest.points[1]
      points = [(0.05, 0, 0.05), (0.15, 0.05, 0.35)]
      radius = [0.04, 0.02]
    }
    head head_left { parent = neck_left.points[1] }
    bone neck_right {
      parent = chest.points[1]
      points = [(-0.05, 0, 0.05), (-0.15, 0.05, 0.35)]
      radius = [0.04, 0.02]
    }
    head head_right { parent = neck_right.points[1] }
  }
}
";

    #[test]
    fn a_mouth_is_cut_and_opened_by_dragging() {
        let folder = std::env::temp_dir().join(format!("flesh-mouths-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("beast.flesh");
        std::fs::write(&path, BEAST).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert_eq!(studio.flesh.heads().len(), 2);
        studio.set_mirror(true);
        let text = |studio: &Studio| studio.document.as_ref().unwrap().text();
        let mouths = |studio: &Studio| -> Vec<Option<Mouth>> {
            let heads = studio.armature.heads().iter();
            heads.map(|head| head.mouth).collect()
        };
        let bare = text(&studio);
        let mut camera = OrbitCamera::framing(studio.flesh.bounding_sphere());
        (camera.yaw, camera.pitch) = (std::f32::consts::FRAC_PI_2, 0.0);
        let is_seen = |head: &&flesh_kernel::PosedHead| Side::of(&head.name) == Some(Side::Left);
        let head = studio.flesh.heads().iter().find(is_seen).unwrap();
        let place = head.posed;
        let head_name = head.name.clone();
        let at = |up: f32| {
            let p = place.origin + place.turn * Vec3::new(0.0, up, 0.75) * place.length;
            let [x, y] = camera.locate(p);
            camera.ray(x, y)
        };

        // The body has no mouth, a head does, and a click there cuts it.
        let chest = camera.locate(Vec3::new(0.0, 0.05, 0.0));
        assert!(!studio.jaw_press(&camera, camera.ray(chest[0], chest[1])));
        assert_eq!(text(&studio), bare);
        assert!(studio.jaw_press(&camera, at(-0.05)));
        studio.jaw_release();
        let [Some(a), b] = mouths(&studio)[..] else {
            panic!("no mouth");
        };
        assert_eq!(Some(a), b);
        assert_eq!(a.open, 0.0);
        let cut = text(&studio);

        // The jaw follows the pointer down, and stops when it is shut.
        assert!(studio.jaw_press(&camera, at(-0.1)));
        studio.jaw_drag(camera.eye(), at(-0.3));
        let open = mouths(&studio)[0].unwrap().open;
        assert!((open - 0.2 / 0.48).abs() < 0.06, "{open}");
        studio.jaw_drag(camera.eye(), at(0.3));
        assert_eq!(mouths(&studio)[0].unwrap().open, 0.0);
        studio.jaw_drag(camera.eye(), at(-0.4));
        studio.jaw_release();
        // A click on it changes nothing.
        let wide = text(&studio);
        assert!(studio.jaw_press(&camera, at(0.05)));
        studio.jaw_release();
        assert_eq!(text(&studio), wide);
        // Up on the upper jaw opens it further.
        let open = mouths(&studio)[0].unwrap().open;
        assert!(studio.jaw_press(&camera, at(0.05)));
        studio.jaw_drag(camera.eye(), at(0.1));
        studio.jaw_release();
        assert!(mouths(&studio)[0].unwrap().open > open + 0.05);
        studio.undo();
        assert_eq!(text(&studio), wide);

        // The dials change both, as one step.
        assert_eq!(studio.mouth_dials().len(), 7);
        for value in [3.0, 7.4, 12.2] {
            studio.set_mouth_dial(4, value);
        }
        studio.jaw_release();
        let teeth = |mouth: &Option<Mouth>| mouth.unwrap().teeth;
        assert!(mouths(&studio).iter().all(|mouth| teeth(mouth) == 12));
        assert_eq!(studio.flesh.heads()[0].teeth.len(), 24);

        // A mouth can be taken off again, on both sides, and cut anew.
        let toothy = text(&studio);
        let shown = |studio: &Studio| {
            let mouths = mouths(studio).into_iter().flatten();
            mouths.filter(|mouth| is_cut(*mouth)).count()
        };
        assert!(studio.mouth_delete());
        assert_eq!(shown(&studio), 0);
        assert!(studio.mouth_dials().is_empty());
        let [x, y] = camera.locate(place.origin);
        assert!(!studio.pick_mouth(camera.eye(), camera.ray(x, y)));
        assert!(studio.jaw_press(&camera, at(-0.05)));
        studio.jaw_release();
        assert_eq!(shown(&studio), 2);
        studio.undo();
        studio.undo();
        assert_eq!(text(&studio), toothy);

        // Posing the jaw leaves the shape alone, and takes the other one along.
        let shape = text(&studio);
        let name = head_name.clone();
        assert!(studio.face_press(&camera, at(-0.44)));
        studio.face_drag(camera.eye(), at(0.3));
        studio.face_release();
        assert_eq!(text(&studio), shape);
        let jaws = |studio: &Studio| -> Vec<f32> {
            let heads = studio.flesh.heads().iter();
            heads.map(|head| head.mouth.unwrap().open).collect()
        };
        assert_eq!(jaws(&studio), [0.0, 0.0]);
        assert!(studio.is_posed() && studio.is_face_posed(&name));
        // Now that is what the Mouth tool changes.
        assert_eq!(studio.mouth_dials()[0].value, 0.0);
        studio.set_mouth_dial(0, 0.2);
        studio.jaw_release();
        assert_eq!(jaws(&studio), [0.2, 0.2]);
        assert_eq!(text(&studio), shape);
        // Play goes there from rest and back.
        let rest = mouths(&studio)[0].unwrap().open;
        studio.play(0.0, 0.0);
        assert!((jaws(&studio)[0] - rest).abs() < 1e-5);
        studio.play(1.0, 1.0);
        assert!(jaws(&studio).iter().all(|open| (open - 0.2).abs() < 1e-5));
        studio.stop_playing();
        studio.save().unwrap();
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert_eq!(jaws(&again), jaws(&studio));
        studio.undo();
        studio.undo();
        assert!(!studio.is_posed());
        // At rest it bites.
        assert!(studio.can_play());
        studio.play(1.0, 1.0);
        assert!((jaws(&studio)[0] - rest).abs() > 0.2);
        studio.stop_playing();
        assert_eq!(jaws(&studio)[0], rest);

        // It is all in the file.
        studio.save().unwrap();
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert_eq!(mouths(&again), mouths(&studio));
        studio.undo();
        assert_eq!(text(&studio), wide);
        studio.undo();
        assert_eq!(text(&studio), cut);
        studio.undo();
        assert_eq!(text(&studio), bare);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
