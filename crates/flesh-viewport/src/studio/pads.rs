//! Fat that the artist paints on like a mask.

use std::sync::Arc;

use flesh_creature::MaskLabel;
use flesh_kernel::{FatKind, Mask, Pad, Smear};

use super::Studio;

/// The paint of every mask that is fat, as far as it is known.
#[derive(Default)]
pub(super) struct Pads {
    known: Vec<Known>,
}

struct Known {
    mask: Mask,
    /// Where there is some.
    smear: Option<Arc<Smear>>,
}

/// A kind of fat to start from: what to call it, what it is like, and its numbers.
pub type ReadyFat = (&'static str, &'static str, FatKind);

/// All of them. They can be changed once they are there.
pub const READY_FAT: [ReadyFat; 5] = {
    const fn kind([thick, loose, hang, lumps]: [f32; 4]) -> FatKind {
        FatKind {
            thick,
            loose,
            hang,
            lumps,
        }
    }
    [
        (
            "Firm",
            "Thick padding that stays put",
            kind([0.35, 0.05, 0.0, 0.0]),
        ),
        (
            "Soft",
            "Round and heavy, and it sways",
            kind([0.6, 0.6, 0.35, 0.0]),
        ),
        (
            "Hanging",
            "Sinks to the bottom and swings a long way",
            kind([0.55, 0.9, 1.0, 0.1]),
        ),
        ("Lumpy", "Uneven all over", kind([0.4, 0.5, 0.3, 0.8])),
        (
            "Full of air",
            "Blown up like a balloon",
            kind([0.9, 0.35, 0.0, 0.0]),
        ),
    ]
};

impl Studio {
    /// What kind of fat the mask in hand is, if it is any.
    pub fn picked_fat(&self) -> Option<FatKind> {
        self.masks()[self.picked_mask()?].fat
    }

    /// Makes a mask that is fat of a kind and takes it in hand.
    pub fn add_fat(&mut self, name: &str, kind: FatKind) {
        let name = MaskLabel::name_from(&name.to_lowercase());
        let name = self.free_name(name.as_deref().unwrap_or("fat"), None);
        self.add_label(MaskLabel {
            exports: false,
            fat: Some(kind.within()),
            ..MaskLabel::new(name)
        });
    }

    /// Changes what the fat on the mask in hand is like. It shows after
    /// [`finish_release`](Self::finish_release), and all until then is one step to undo.
    pub fn set_fat_kind(&mut self, kind: FatKind) {
        let Some(picked) = self.picked_mask() else {
            return;
        };
        if self.masks()[picked].fat.is_some() {
            self.tune_mask(picked, |label| label.fat = Some(kind.within()));
        }
    }

    pub(super) fn has_fat_masks(&self) -> bool {
        self.masks().iter().any(|label| label.fat.is_some())
    }

    /// Tells the armature what fat is on it, as far as that is known.
    pub(super) fn wear_pads(&mut self) {
        // Until the slider rests it stays as it was.
        if self.is_tuning_mask() {
            return;
        }
        let pads = self.masks().iter().filter_map(|label| {
            let kind = label.fat?;
            let mut known = self.pads.known.iter();
            let known = known.find(|known| *known.mask.name() == label.name)?;
            let smear = known.smear.clone()?;
            Some(Pad { smear, kind })
        });
        let pads = pads.collect();
        self.armature.set_pads(pads);
    }

    /// Finds out again where fat is painted, if that or the body has changed. Returns whether
    /// it is different now. Then the flesh has to be made once more.
    pub(super) fn follow_pads(&mut self) -> bool {
        if self.sculpting.is_some() {
            return false;
        }
        let mut old = std::mem::take(&mut self.pads.known);
        if !self.has_fat_masks() {
            return !old.is_empty();
        }
        let rest = self.armature.compile().expect("the armature is valid");
        let names = self.masks().iter().filter(|label| label.fat.is_some());
        let names: Vec<Arc<str>> = names.map(|label| label.name.clone()).collect();
        let mut has_changed = false;
        for name in names {
            let at = old.iter().position(|known| *known.mask.name() == name);
            let known = at.map(|at| old.swap_remove(at));
            // On bare skin nobody knows which body it was for, but there is nothing to see.
            let is_here = |known: &Known| match &known.smear {
                Some(smear) => smear.fits(&rest),
                None => known.mask.holds(&self.strokes),
            };
            let known = match known.filter(is_here) {
                Some(known) if known.mask.holds(&self.strokes) => known,
                known => {
                    let mask = known.map(|known| known.mask);
                    let mut mask = mask.unwrap_or_else(|| Mask::new(name, &rest));
                    mask.follow(&rest, &self.strokes);
                    let smear = Smear::new(&mask, &rest).map(Arc::new);
                    has_changed = true;
                    Known { mask, smear }
                }
            };
            self.pads.known.push(known);
        }
        has_changed || !old.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use flesh_creature::Document;
    use flesh_kernel::{Follow, Vec3};

    use super::*;
    use crate::OrbitCamera;

    /// How far the skin is in front of the middle at a place.
    fn front(studio: &Studio, x: f32) -> f32 {
        let from = Vec3::new(x, 0.0, 1.0);
        let at = studio.flesh().raycast(from, -Vec3::Z);
        at.expect("there is skin").z
    }

    #[test]
    fn painted_fat_shows_on_both_sides_and_is_saved() {
        let folder = std::env::temp_dir().join(format!("flesh-fat-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("beast.flesh");
        let mut studio = Studio::open(Document::create(&path).unwrap()).unwrap();
        studio.set_mirror(true);
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        let bare = [-0.05, 0.05].map(|x| front(&studio, x));

        let (name, _, kind) = READY_FAT[1];
        studio.add_fat(name, kind);
        assert_eq!(&*studio.masks()[0].name, "soft");
        assert!(!studio.masks()[0].exports && studio.picked_fat() == Some(kind));
        // Nothing is painted yet.
        studio.finish_clay();
        assert_eq!([-0.05, 0.05].map(|x| front(&studio, x)), bare);

        let brush = crate::MaskBrush {
            width: 0.15,
            strength: 1.0,
            tip: Default::default(),
        };
        studio.set_mask_brush(brush);
        let ray = |y: f32| {
            let [x, y] = camera.locate(Vec3::new(0.05, y, bare[1]));
            camera.ray(x, y)
        };
        assert!(studio.mask_press(&camera, ray(-0.02), false));
        (0..10).for_each(|i| studio.sculpt_drag(camera.eye(), ray(-0.02 + 0.004 * i as f32)));
        studio.sculpt_release();
        studio.finish_clay();
        let fat = [-0.05, 0.05].map(|x| front(&studio, x));
        for (fat, bare) in fat.iter().zip(bare) {
            assert!(fat - bare > 0.01, "{fat} {bare}");
        }
        assert!((fat[0] - fat[1]).abs() < 0.003, "{fat:?}");
        // It swings, though the creature is firm.
        assert_eq!(studio.jiggle(), 0.0);
        studio.slap();
        assert!(studio.wobble(1.0 / 60.0));
        studio.lay_flat();

        // Thinner, as one step to undo.
        for thick in [0.4, 0.3, 0.2] {
            studio.set_fat_kind(FatKind { thick, ..kind });
        }
        studio.finish_release();
        studio.finish_clay();
        assert!(front(&studio, 0.05) < fat[1] - 0.004);
        studio.undo();
        studio.finish_clay();
        let again = front(&studio, 0.05);
        assert!((again - fat[1]).abs() < 1e-4, "{again} {fat:?}");

        assert!(studio.save().is_ok());
        let text = std::fs::read_to_string(&path).unwrap();
        let line = "mask soft kept fat thick 0.6 loose 0.6 hang 0.35 lumps 0";
        assert!(text.contains(line), "{text}");
        let mut reopened = Studio::open(Document::open(&path).unwrap()).unwrap();
        // Whoever only opens it to export it does not wait for anything.
        let there = front(&reopened, 0.05);
        assert!((there - fat[1]).abs() < 1e-3, "{there} {fat:?}");
        reopened.finish_clay();
        let there = front(&reopened, 0.05);
        assert!((there - fat[1]).abs() < 1e-3, "{there} {fat:?}");

        studio.undo();
        studio.finish_clay();
        assert_eq!(front(&studio, 0.05), bare[1]);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn painted_fat_goes_along_when_the_body_changes() {
        let mut studio = Studio::new(crate::clawed_arm());
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        let [_, _, kind] = [READY_FAT[0].2; 3];
        studio.add_fat("firm", kind);
        let at = studio.handles()[1].position;
        let ray = (at - camera.eye()).normalize();
        assert!(studio.mask_press(&camera, ray, false));
        studio.sculpt_release();
        studio.finish_clay();
        let count = |studio: &Studio| studio.armature().pads().len();
        assert_eq!(count(&studio), 1);
        studio.grab(1, &camera, ray, crate::Tool::Stretch);
        let to = (at + Vec3::Y * 0.02 - camera.eye()).normalize();
        studio.pull(camera.eye(), to, Follow::Limb);
        studio.drop_joint();
        studio.finish_clay();
        assert_eq!(count(&studio), 1);
        assert!(!studio.follow_pads(), "it is up to date");
        // Nothing is made again for nothing.
        let known = Arc::as_ptr(studio.pads.known[0].smear.as_ref().unwrap());
        studio.repose();
        studio.finish_clay();
        let still = Arc::as_ptr(studio.pads.known[0].smear.as_ref().unwrap());
        assert_eq!(known, still);
    }
}
