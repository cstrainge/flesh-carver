//! Clay that keeps its shape, which the artist paints on like a mask.

use std::sync::Arc;

use flesh_creature::MaskLabel;
use flesh_kernel::{Mask, Stiff};

use super::Studio;

/// What is known about the solid clay.
#[derive(Default)]
pub(super) struct Solid {
    mask: Option<Mask>,
    /// How high the clay could be when the patches were found.
    high: f32,
    stiff: Option<Arc<Stiff>>,
}

impl Studio {
    /// Whether a mask says which clay is solid.
    pub fn is_solid_mask(&self, mask: usize) -> bool {
        let label = self.masks().get(mask);
        label.is_some_and(MaskLabel::is_solid)
    }

    /// Finds out again which clay is solid if that has changed, and tells the flesh. The clay
    /// has to be put on after this.
    pub(super) fn follow_solid(&mut self) {
        if self.is_in_bones() {
            return;
        }
        if !self.masks().iter().any(MaskLabel::is_solid) {
            self.solid = Solid::default();
        } else if self.sculpting.is_none() {
            self.find_solid();
        }
        self.flesh.set_stiff(self.solid.stiff.clone());
    }

    fn find_solid(&mut self) {
        let solid = &mut self.solid;
        let high = self.clay.high();
        let is_over = |mask: &Mask| mask.is_over(&self.clay, &self.strokes);
        let is_known = solid.mask.as_ref().is_some_and(is_over);
        // Room to spare, or every stroke would change it.
        let is_enough = high <= solid.high;
        if is_known && is_enough {
            return;
        }
        if !is_known {
            let old = solid.mask.take();
            solid.mask = Mask::over(&self.clay, old, &MaskLabel::SOLID.into(), &self.strokes);
        }
        if !is_enough {
            solid.high = 1.5 * high;
        }
        let stiff = solid.mask.as_ref();
        let stiff = stiff.and_then(|mask| Stiff::new(mask, solid.high));
        // Who holds the old ones does not have to look at them again.
        if stiff.as_ref() != solid.stiff.as_deref() {
            solid.stiff = stiff.map(Arc::new);
        }
    }

    /// What of the clay is solid, for flesh in any pose.
    pub(super) fn stiff(&self) -> Option<Arc<Stiff>> {
        self.solid.stiff.clone()
    }
}

#[cfg(test)]
mod tests {
    use flesh_creature::Document;
    use flesh_kernel::{Brush, Follow, Vec3};

    use super::*;
    use crate::OrbitCamera;

    #[test]
    fn solid_clay_is_painted_on_both_sides_and_saved() {
        let folder = std::env::temp_dir().join(format!("flesh-solid-clay-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("beast.flesh");
        let mut studio = Studio::open(Document::create(&path).unwrap()).unwrap();
        studio.set_mirror(true);
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        camera.zoom(-1.0);
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        let [x, y] = camera.locate(Vec3::X * 0.1);
        assert!(studio.grab_flesh(&camera, camera.ray(x, y)));
        for i in 1..=10 {
            let ray = camera.ray(x + 0.02 * i as f32, y);
            studio.pull(camera.eye(), ray, Follow::Limb);
        }
        studio.drop_joint();
        let count = |studio: &Studio| studio.stiff().map_or(0, |stiff| stiff.patches().len());

        let mut brushes = studio.brushes();
        brushes.picked = Brush::Clay;
        studio.set_brushes(brushes);
        let ray = |t: f32| {
            let [x, y] = camera.locate(Vec3::new(0.04 + 0.03 * t, 0.0, 0.1));
            camera.ray(x, y)
        };
        assert!(studio.sculpt_press(&camera, ray(0.0), false, false));
        (1..=20).for_each(|i| studio.sculpt_drag(camera.eye(), ray(i as f32 / 20.0)));
        studio.sculpt_release();
        assert_eq!(count(&studio), 0);

        studio.pick_solid();
        studio.pick_solid();
        assert_eq!(studio.masks().len(), 1);
        assert!(studio.is_solid_mask(0) && !studio.masks()[0].exports);
        assert!(!studio.rename_mask(0, "soft"));
        let brush = studio.mask_brush();
        // However little the brush leaves on other masks.
        studio.set_mask_brush(crate::MaskBrush {
            width: 0.05,
            strength: 0.1,
        });
        assert!(studio.mask_press(&camera, ray(0.5), false));
        studio.sculpt_drag(camera.eye(), ray(0.6));
        studio.sculpt_release();
        studio.set_mask_brush(brush);
        assert_eq!(count(&studio), 2);
        let held = studio.flesh().stiff().cloned();
        assert!(held.is_some());

        // Nothing is made again for nothing.
        studio.repose();
        assert!(Arc::ptr_eq(&held.unwrap(), studio.flesh().stiff().unwrap()));
        studio.undo();
        assert_eq!(count(&studio), 0);
        assert!(studio.flesh().stiff().is_none());
        studio.redo();
        assert_eq!(count(&studio), 2);

        // Another mask cannot take its name.
        studio.add_mask();
        assert!(studio.rename_mask(1, "Solid"));
        assert!(!studio.is_solid_mask(1));
        studio.save().unwrap();
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert_eq!(count(&again), 2);
        assert!(again.resting_flesh().stiff().is_some());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
