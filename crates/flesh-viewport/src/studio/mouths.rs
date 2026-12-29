//! Cutting mouths into heads, and opening their jaws.

use std::sync::Arc;

use flesh_kernel::{Mouth, PosedHead, Quat, Vec3, twin_name};

use super::{Studio, faces::Pull};
use crate::{Dial, OrbitCamera};

/// What a click on a head with the Pieces tool puts there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Feature {
    Eye,
    Mouth,
}

/// This close to where the lips meet, a drag bends them. Relative to the length of the head.
const LIPS: f32 = 0.012;
/// How far around that reaches.
const BEND: f32 = 0.05;
/// This close to its corner, a drag makes a mouth wider. It counts as much up and down.
const CORNER: f32 = 0.025;
/// How much of its length shut lips look closed from the corner on.
const PARTS: f32 = 0.3;

/// How far a point of the shut head is in front of the corner of its mouth, and above it.
/// `None` if that is too far to take hold of the corner.
fn at_corner(mouth: Mouth, head: &PosedHead, hit: Vec3) -> Option<[f32; 2]> {
    let [ahead, above] = mouth.from_lips(head.shut_at(hit));
    let ahead = ahead * (1.0 - mouth.corner);
    // Lips that are shut part only some way in front of the corner, and that looks like it.
    let near = (ahead - PARTS * head.mouth_length()).max((-ahead).max(0.0));
    (near.hypot(above) < CORNER).then_some([ahead, above])
}

/// What a drag on a mouth changes.
#[derive(Clone, Copy)]
enum Hold {
    Jaw,
    /// The place from the corner, at 0, to the front, at 1.
    Lips(f32),
    /// How far in front of the pointer and above it the corner is.
    Corner([f32; 2]),
    /// Which one of the upper or the lower jaw.
    Tooth(usize, usize),
}

/// Whether it shows. A mouth without a corner is only there in the file.
fn is_cut(mouth: Mouth) -> bool {
    mouth.corner < Mouth::NONE - 1e-3
}

/// A mouth that got another number of teeth.
pub(super) struct Recounted {
    head: Arc<str>,
    /// The mouth with the teeth that the artist shaped.
    from: Mouth,
    /// What became of it.
    now: Mouth,
}

/// A piece of a mouth in the hand.
pub(crate) struct JawGrab {
    head: Arc<str>,
    hold: Hold,
    pull: Pull,
    /// The mouth as it was.
    from: Mouth,
}

impl Studio {
    /// Takes one in hand by name, or by that of its head.
    #[cfg(test)]
    pub(crate) fn tune_this_mouth(&mut self, name: &str) {
        self.mouth_in_hand = Some(name.into());
    }

    /// What a click with the Pieces tool makes, if that is not to pull out a limb.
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
        let hit = self.seen().raycast(origin, ray)?;
        Some(self.flesh().head_at(hit)?.mouth.is_some_and(is_cut))
    }

    /// Whether a drag from here would take hold of the corner of a mouth.
    pub fn is_on_mouth_corner(&self, origin: Vec3, ray: Vec3) -> bool {
        let hit = self.seen().raycast(origin, ray);
        let found = hit.and_then(|hit| Some((hit, self.flesh().head_at(hit)?)));
        found.is_some_and(|(hit, head)| {
            let mouth = head.mouth.filter(|mouth| is_cut(*mouth));
            mouth.is_some_and(|mouth| {
                head.tooth_at(hit).is_none() && at_corner(mouth, head, hit).is_some()
            })
        })
    }

    /// Selects the mouth of the head under a ray, to tune it. Returns false if there is none.
    pub fn pick_mouth(&mut self, origin: Vec3, ray: Vec3) -> bool {
        let hit = self.seen().raycast(origin, ray);
        let head = hit.and_then(|hit| self.flesh().head_at(hit));
        let Some(head) = head.filter(|head| head.mouth.is_some_and(is_cut)) else {
            return false;
        };
        self.mouth_in_hand = Some(head.name.clone());
        true
    }

    /// Takes hold of the jaw under a ray. A head without a mouth gets one there first.
    /// Returns false if there is no head, or if the creature's file keeps it as it is.
    pub fn jaw_press(&mut self, camera: &OrbitCamera, ray: Vec3) -> bool {
        let hit = self.seen().raycast(camera.eye(), ray);
        if let Some(hit) = hit.filter(|hit| self.flesh().head_at(*hit).is_none()) {
            let last = self.tuned_mouth().map(|(_, mouth)| mouth);
            let open = 0.0;
            let mouth = Mouth {
                open,
                ..last.unwrap_or_default()
            };
            let cover = self.cover(hit, Some(mouth));
            if cover.is_none() {
                self.drop_joint();
            }
            // The next drag opens it.
            self.mouth_in_hand = cover;
            return self.mouth_in_hand.is_some();
        }
        let grab = hit.and_then(|hit| {
            let head = self.flesh().head_at(hit)?;
            let at = head.inside(hit);
            let from = head
                .mouth
                .filter(|mouth| is_cut(*mouth))
                .unwrap_or_else(|| {
                    let last = self.mouth_of(&head.name).unwrap_or_default();
                    let corner = Mouth::default().corner;
                    Mouth { corner, ..last }.through(at)
                });
            let [ahead, above] = from.from_lips(head.shut_at(hit));
            let is_shown = head.mouth.is_some_and(is_cut);
            let length = head.posed.length;
            let (hold, pull) = if let Some(tooth) = head.tooth_at(hit) {
                let way = tooth.tip - tooth.root;
                let jaw = usize::from(tooth.is_lower);
                let now = from.longer[jaw][tooth.index].max(1e-3);
                let open = if tooth.is_lower { from.open } else { 0.0 };
                let way = Quat::from_rotation_x(open) * way;
                let way = head.posed.turn * way * (length / now);
                (Hold::Tooth(jaw, tooth.index), Pull::along(camera, hit, way))
            } else if let Some([ahead, above]) = at_corner(from, head, hit).filter(|_| is_shown) {
                let up = head.posed.turn * Vec3::Y * length;
                let hold = Hold::Corner([-ahead, -above]);
                (hold, Pull::along(camera, hit, up))
            } else if is_shown && above.abs() < LIPS && (0.0..=1.0).contains(&ahead) {
                let up = head.posed.turn * Vec3::Y * length;
                (Hold::Lips(ahead), Pull::along(camera, hit, up))
            } else {
                (Hold::Jaw, Pull::jaw(camera, head, from, hit, true)?)
            };
            let head = head.name.clone();
            Some(JawGrab {
                head,
                hold,
                pull,
                from,
            })
        });
        let Some(grab) = grab else {
            return false;
        };
        let is_there = self.flesh().heads().iter();
        let mut is_there = is_there.filter(|head| head.name == grab.head);
        let is_new = is_there.all(|head| !head.mouth.is_some_and(is_cut));
        if is_new && !self.set_mouth(&grab.head, grab.from) {
            self.drop_joint();
            return false;
        }
        self.mouth_in_hand = Some(grab.head.clone());
        if matches!(grab.hold, Hold::Jaw) && self.is_face_posed(&grab.head) {
            // How it is at rest would not show.
            self.hold_face(vec![(grab.head, grab.pull)]);
            return true;
        }
        self.take_hold(grab);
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
        let Some(grab) = self.in_hand.get::<JawGrab>() else {
            return;
        };
        let mut mouth = grab.from;
        if let Hold::Corner(off) = grab.hold {
            // It goes where the pointer is on the skin.
            let hit = self.seen().raycast(origin, ray);
            let mut heads = self.flesh().heads().iter();
            let head = heads.find(|head| head.name == grab.head);
            let Some((hit, head)) = hit.zip(head) else {
                return;
            };
            let [ahead, above] = mouth.from_lips(head.shut_at(hit));
            let corner = mouth.corner + ahead * (1.0 - mouth.corner) + off[0];
            let mouth = mouth.with_corner(corner).bent(0.0, above + off[1], BEND);
            let head = grab.head.clone();
            self.set_mouth(&head, mouth);
            return;
        }
        let Some(by) = grab.pull.by(origin, ray) else {
            return;
        };
        match grab.hold {
            Hold::Jaw => mouth.open += by,
            Hold::Corner(_) => {}
            Hold::Lips(ahead) => mouth = mouth.bent(ahead, by, BEND),
            Hold::Tooth(jaw, index) => mouth.longer[jaw][index] += by,
        }
        let head = grab.head.clone();
        self.set_mouth(&head, mouth.limited());
    }

    /// Lets go of a jaw or its dials, as one step to undo.
    pub fn jaw_release(&mut self) {
        self.in_hand.take::<JawGrab>();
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
            dial("Open", self.opening(&head), [0.0, mouth.stop]),
            dial("Wide", 1.0 - mouth.corner, [1.0 - Mouth::NONE, 0.9]),
            dial("Low", mouth.line, [-Mouth::STEEPEST, Mouth::STEEPEST]),
            dial("Smile", mouth.smile, [-1.0, 1.0]),
            dial("Teeth", mouth.teeth as f32, [0.0, Mouth::MOST_TEETH as f32]),
            dial("Long", mouth.long, [0.01, 0.1]),
            dial("Fangs", mouth.fangs, [0.0, 1.0]),
            dial("Thick", mouth.thick, [0.3, 2.0]),
            dial("Blunt", mouth.blunt, [0.0, 1.0]),
            dial("Flat", mouth.flat, [0.0, 1.0]),
            dial("Overbite", mouth.overbite, [0.0, 1.0]),
            dial("Gums", mouth.gums, [0.0, Mouth::HIGHEST_GUMS]),
            dial("Ridged roof", mouth.ridges, [0.0, 1.0]),
            dial("Lips", mouth.full, [0.0, 2.0]),
            dial("Tongue", mouth.tongue, [0.0, 1.0]),
            dial("Lean", mouth.lean, [-0.5, 1.0]),
            dial("Crooked", mouth.uneven, [0.0, 1.0]),
            dial("Interlock", mouth.cross, [0.0, 1.0]),
            dial("Stops at", mouth.stop, [0.05, Mouth::WIDEST]),
            dial("Cheeks", mouth.cheeks, [0.0, 0.4]),
            dial("Throat", mouth.throat, [0.5, 1.9]),
            dial("Round corners", mouth.round_corners, [0.005, 0.2]),
            dial("Hinge", mouth.hinge.x, [-0.1, 0.5]),
            dial("Gullet", mouth.gullet, [0.0, 1.0]),
            dial("Stretched corners", mouth.folds, [0.0, 1.0]),
            dial("Sockets", mouth.sockets, [0.0, 1.0]),
        ]
    }

    /// The colors inside of the mouth that was in hand last, and of its teeth.
    pub fn mouth_colors(&self) -> Option<[Vec3; 2]> {
        let (_, mouth) = self.tuned_mouth()?;
        Some([mouth.color, mouth.ivory])
    }

    /// Finish with [`jaw_release`](Self::jaw_release).
    pub fn set_mouth_colors(&mut self, [color, ivory]: [Vec3; 2]) {
        if let Some((head, mouth)) = self.tuned_mouth() {
            let mouth = Mouth {
                color,
                ivory,
                ..mouth
            };
            self.set_mouth(&head, mouth);
        }
    }

    /// Gives a mouth this many teeth. How long they are is worked out from the ones that it had
    /// before the first change, so that they come back with the number.
    fn set_teeth(&mut self, head: &Arc<str>, mouth: Mouth, count: usize) {
        let lengths = |mouth: &Mouth| (mouth.teeth, mouth.longer);
        let last = self
            .recounted
            .take()
            .filter(|last| last.head == *head && lengths(&last.now) == lengths(&mouth));
        let from = last.map_or(mouth, |last| last.from);
        let old = Mouth {
            teeth: from.teeth,
            longer: from.longer,
            ..mouth
        };
        self.set_mouth(head, old.with_teeth(count).limited());
        self.recounted = self.mouth_of(head).map(|now| Recounted {
            head: head.clone(),
            from,
            now,
        });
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
            1 => mouth = mouth.with_corner(1.0 - value),
            2 => mouth.line = value,
            3 => mouth.smile = value,
            4 => return self.set_teeth(&head, mouth, value.round() as usize),
            5 => mouth.long = value,
            6 => mouth.fangs = value,
            7 => mouth.thick = value,
            8 => mouth.blunt = value,
            9 => mouth.flat = value,
            10 => mouth.overbite = value,
            11 => mouth.gums = value,
            12 => mouth.ridges = value,
            13 => mouth.full = value,
            14 => mouth.tongue = value,
            15 => mouth.lean = value,
            16 => mouth.uneven = value,
            17 => mouth.cross = value,
            18 => mouth.stop = value,
            19 => mouth.cheeks = value,
            20 => mouth.throat = value,
            21 => mouth.round_corners = value,
            22 => mouth.hinge.x = value,
            23 => mouth.gullet = value,
            24 => mouth.folds = value,
            _ => mouth.sockets = value,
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

        // A drag at the corner makes it wider and lifts it.
        studio.set_mouth_dial(0, 0.0);
        studio.jaw_release();
        let mouth = mouths(&studio)[0].unwrap();
        let shut = text(&studio);
        let on_lips = |along: f32, up: f32| {
            let q = Vec3::Z * along;
            let q = q + Vec3::Y * (up - mouth.from_lips(q)[1]);
            let [x, y] = camera.locate(place.origin + place.turn * q * place.length);
            camera.ray(x, y)
        };
        let corner = on_lips(mouth.corner, 0.0);
        assert!(studio.is_on_mouth_corner(camera.eye(), corner));
        assert!(!studio.is_on_mouth_corner(camera.eye(), on_lips(0.95, 0.0)));
        assert!(studio.jaw_press(&camera, corner));
        studio.jaw_drag(camera.eye(), on_lips(mouth.corner - 0.1, 0.03));
        studio.jaw_release();
        let wider = mouths(&studio)[0].unwrap();
        assert!(
            (mouth.corner - wider.corner - 0.1).abs() < 0.02,
            "{wider:?}"
        );
        assert!((wider.lips[0] - mouth.lips[0] - 0.03).abs() < 0.012);
        assert_eq!(mouths(&studio)[1], Some(wider));
        studio.undo();
        assert_eq!(text(&studio), shut);
        studio.undo();
        assert_eq!(text(&studio), wide);

        // The dials change both, as one step.
        assert_eq!(studio.mouth_dials().len(), 25);
        for value in [3.0, 7.4, 12.2] {
            studio.set_mouth_dial(4, value);
        }
        studio.jaw_release();
        let teeth = |mouth: &Option<Mouth>| mouth.unwrap().teeth;
        assert!(mouths(&studio).iter().all(|mouth| teeth(mouth) == 12));
        assert_eq!(studio.flesh.heads()[0].teeth.len(), 24);

        // So does the color, and it comes back from the file.
        let plain = text(&studio);
        studio.set_mouth_colors([Vec3::Y, Vec3::X]);
        studio.jaw_release();
        assert_eq!(text(&studio).matches("mouth_color  = #00ff00").count(), 2);
        assert_eq!(text(&studio).matches("teeth_color  = #ff0000").count(), 2);
        studio.undo();
        assert_eq!(text(&studio), plain);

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

    /// Two arms without heads.
    const ARMS: &str = "creature worm {
  anatomy {
    bone chest {
      points = [(0, 0, 0), (0, 0.3, 0)]
      radius = [0.1, 0.08]
    }
    bone arm_left {
      parent = chest.points[1]
      points = [(0.05, 0, 0.05), (0.15, 0.05, 0.15), (0.15, 0.05, 0.5)]
      radius = [0.07, 0.08, 0.06]
    }
    bone arm_right {
      parent = chest.points[1]
      points = [(-0.05, 0, 0.05), (-0.15, 0.05, 0.15), (-0.15, 0.05, 0.5)]
      radius = [0.07, 0.08, 0.06]
    }
  }
}
";

    #[test]
    fn teeth_come_back_with_their_number() {
        let folder = std::env::temp_dir().join(format!("flesh-teeth-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("beast.flesh");
        let teeth = "neck_left.points[1]
      mouth_corner = 0.3
      teeth_count = 7
      teeth_upper = [0.6, 1.75, 0.8, 0.66, 1.25, 0.6, 0.74]
      teeth_lower = [1.5, 0.65, 0.72, 0.6, 0.78, 1.05, 0.5]
    }";
        std::fs::write(&path, BEAST.replace("neck_left.points[1] }", teeth)).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        std::fs::remove_dir_all(folder).unwrap();
        let mouth = |studio: &Studio| studio.tuned_mouth().unwrap().1;
        let before = mouth(&studio);
        assert_eq!(before.teeth, 7);
        // In one drag, and in one after the other.
        for ends in [false, true] {
            for count in [6, 3, 0, 12, 7] {
                studio.set_mouth_dial(4, count as f32);
                assert_eq!(mouth(&studio).teeth, count);
                if ends {
                    studio.jaw_release();
                }
            }
            studio.jaw_release();
            assert_eq!(mouth(&studio), before);
        }
        // A tooth that is shaped in between stays as it is.
        studio.set_mouth_dial(4, 5.0);
        let mut shaped = mouth(&studio);
        shaped.longer[0][2] = 1.9;
        assert!(studio.set_mouth("head_left", shaped));
        studio.set_mouth_dial(4, 5.0);
        assert_eq!(mouth(&studio).longer[0][2], 1.9);
    }

    #[test]
    fn any_limb_can_bite() {
        let folder = std::env::temp_dir().join(format!("flesh-bites-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("worm.flesh");
        std::fs::write(&path, ARMS).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        studio.set_mirror(true);
        let text = |studio: &Studio| studio.document.as_ref().unwrap().text();
        let bare = (text(&studio), studio.flesh.clone());
        let mut camera = OrbitCamera::framing(studio.flesh.bounding_sphere());
        (camera.yaw, camera.pitch) = (std::f32::consts::FRAC_PI_2, 0.0);
        let ray = |p: Vec3| {
            let [x, y] = camera.locate(p);
            camera.ray(x, y)
        };

        // The bone in the middle cannot have a mouth, but the last one can. It keeps the
        // shape that it has.
        assert!(!studio.jaw_press(&camera, ray(Vec3::new(0.0, 0.05, 0.0))));
        assert!(studio.jaw_press(&camera, ray(Vec3::new(0.2, 0.35, 0.4))));
        studio.jaw_release();
        assert_eq!(studio.armature.heads().len(), 2);
        assert_eq!(studio.flesh.heads()[0].teeth.len(), 18);
        for i in 0..200 {
            let spread = |step: f32| (i as f32 * step).fract() - 0.5;
            let p = Vec3::new(
                spread(0.754),
                0.7 * spread(0.569) + 0.3,
                spread(0.438) + 0.3,
            );
            let [before, now] = [&bare.1, &studio.flesh.with_mouths_open(0.0)].map(|flesh| {
                let filled = flesh.without_openings();
                filled.distance(p).value
            });
            if before.abs() < 0.03 {
                assert!((before - now).abs() < 0.012, "{p} {before} {now}");
            }
        }
        let shut = text(&studio);

        // A drag where the lips meet bends them, on both sides.
        let mouth = |studio: &Studio| studio.armature.heads()[0].mouth.unwrap();
        let place = studio.flesh.heads()[0].posed;
        let at = |ahead: f32, up: f32| {
            let mouth = mouth(&studio);
            let along = mouth.corner + ahead * (1.0 - mouth.corner);
            let q = Vec3::Z * along;
            let q = q + Vec3::Y * (up - mouth.from_lips(q)[1]);
            ray(place.origin + place.turn * q * place.length)
        };
        let [lip, higher] = [at(0.5, 0.0), at(0.5, 0.03)];
        let was_shut = mouth(&studio);
        assert!(studio.jaw_press(&camera, lip));
        studio.jaw_drag(camera.eye(), higher);
        studio.jaw_release();
        let bent = mouth(&studio);
        assert_eq!(bent.open, 0.0);
        assert!(bent.lips.iter().any(|lip| *lip > 0.015));
        assert_eq!(studio.armature.heads()[1].mouth, Some(bent));
        studio.undo();
        assert_eq!(mouth(&studio), was_shut);

        // With the mouth open, a drag on a tooth makes it longer.
        studio.set_mouth_dial(0, 0.6);
        studio.jaw_release();
        let head = &studio.flesh.heads()[0];
        let tooth = *head.teeth.iter().find(|tooth| tooth.index == 5).unwrap();
        let [tip, further] = [0.6, 1.6].map(|t: f32| {
            let p = tooth.root + (tooth.tip - tooth.root) * t;
            ray(head.posed.outside(p))
        });
        assert!(studio.jaw_press(&camera, tip));
        studio.jaw_drag(camera.eye(), further);
        studio.jaw_release();
        let longer = mouth(&studio).longer;
        assert!(longer[0][5] > 1.7, "{:?}", longer[0]);
        assert_eq!(longer[0][4], 1.0);
        assert_eq!(longer[1], [1.0; Mouth::MOST_TEETH]);

        // Shape can pull a brow out of it now, and all of it is in the file.
        studio.shape_spot(true);
        let before = studio.armature.heads()[0].map.clone();
        assert!(studio.press_shape(&camera, ray(Vec3::new(0.2, 0.4, 0.3)), None));
        assert!(studio.pull_shape(camera.eye(), ray(Vec3::new(0.2, 0.44, 0.3))));
        studio.release_shape();
        assert_ne!(studio.armature.heads()[0].map, before);
        studio.save().unwrap();
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert_eq!(again.armature.heads(), studio.armature.heads());
        while text(&studio) != shut {
            studio.undo();
        }
        studio.undo();
        assert_eq!(text(&studio), bare.0);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
