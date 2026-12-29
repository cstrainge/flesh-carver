//! Edit layers: whatever is done while one is in hand goes into it, and hides with it.
//!
//! A layer is a slider of the creature with a few settings more, so its sculpting has a
//! [sheet](super::sheets) as well, and hiding it does no stroke again.

use std::sync::Arc;

use flesh_creature::{Document, EditLayer};
use flesh_kernel::Scar;

use super::{Change, OwnSlider, Studio};

impl Studio {
    /// The edit layers, the lowest first.
    pub fn edit_layers(&self) -> Vec<OwnSlider> {
        let mut all = self.sliders();
        all.retain(|slider| slider.layer.is_some());
        all
    }

    /// The layer that everything goes into, if it is not the plain creature.
    pub fn layer_in_hand(&self) -> Option<OwnSlider> {
        let name = self.document.as_ref()?.layer_in_hand()?.name;
        self.edit_layers()
            .into_iter()
            .find(|layer| layer.name == name)
    }

    /// Why nothing can be done to the layer in hand, if so.
    pub fn why_not_on_layer(&self) -> Option<String> {
        if self.is_shaping() {
            return None;
        }
        Document::why_not_on(&self.document.as_ref()?.layer_in_hand()?)
    }

    /// Everything goes into this layer from now on, or into the plain creature.
    pub fn pick_layer(&mut self, name: Option<&str>) -> bool {
        self.drop_joint();
        let document = self.document.as_mut();
        document.is_some_and(|document| document.pick_layer(name))
    }

    /// What went on the plain creature instead of the layer in hand, and why. This tells of
    /// it once.
    pub fn take_astray(&mut self) -> Option<String> {
        self.document.as_mut()?.take_astray()
    }

    /// The name of the layer that strokes go into now.
    pub(super) fn layer_for_strokes(&self) -> Option<Arc<str>> {
        let layer = self.document.as_ref()?.layer_in_hand()?;
        let is_open = Document::why_not_on(&layer).is_none();
        is_open.then(|| layer.name.into())
    }

    /// Puts a stroke that was just made on the layer in hand.
    pub(super) fn onto_layer(&self, stroke: &mut [Scar]) {
        // Those of a slider that is being made get its name once it has one.
        let name = self.layer_for_strokes().filter(|_| !self.is_shaping());
        if let Some(name) = name {
            for scar in stroke {
                *scar = scar.on_slider(Some(name.clone()));
            }
        }
    }

    /// Adds an empty layer on top and takes it in hand.
    pub fn add_layer(&mut self) -> bool {
        if self.is_shaping() {
            return false;
        }
        self.drop_joint();
        let taken: Vec<_> = self.edit_layers().into_iter().map(|l| l.label).collect();
        let mut labels = (1..).map(|i| format!("Edits {i}"));
        let label = labels.find(|label| !taken.contains(label));
        let label = label.expect("there are more numbers than layers");
        let mut name = None;
        self.edit_sliders(|document| {
            name = document.add_layer(&label);
            name.is_some()
        });
        self.drop_joint();
        name.is_some_and(|name| self.pick_layer(Some(&name)))
    }

    /// Hides or shows a layer, or locks it or not.
    pub fn set_layer(&mut self, name: &str, state: EditLayer) -> bool {
        self.drop_joint();
        let is_done = self.edit_sliders(|document| document.set_layer(name, state));
        self.drop_joint();
        is_done
    }

    /// Makes a layer of a slider, or a slider of a layer.
    pub fn turn_layer(&mut self, name: &str, is_layer: bool) -> bool {
        self.drop_joint();
        let is_done = self.edit_sliders(|document| document.turn_layer(name, is_layer));
        self.drop_joint();
        if is_done && is_layer {
            self.pick_layer(Some(name));
        }
        is_done
    }

    /// Adds a layer that does the same as this one, and takes it in hand.
    pub fn copy_layer(&mut self, name: &str) -> bool {
        let document = self.document.as_ref();
        let parts = document.map_or(Vec::new(), |document| document.parts_on_layer(name));
        // A part is not there twice, so what was sculpted on it stays once too.
        let is_elsewhere = |scar: &Scar| {
            let mut anchors = scar.points().iter().flatten();
            let of = |bone: &str| bone.split('.').next().unwrap_or_default().to_owned();
            parts.is_empty() || !anchors.all(|anchor| parts.contains(&of(&anchor.bone)))
        };
        let new = self.with_strokes(
            |document| document.copy_layer(name),
            |strokes, new| {
                let copies = strokes.iter().filter_map(|stroke| {
                    let own = stroke.iter();
                    let own = own.filter(|scar| is_on(scar, name) && is_elsewhere(scar));
                    let own: Vec<_> = own
                        .map(|scar| scar.on_slider(Some(new.as_str().into())))
                        .collect();
                    (!own.is_empty()).then_some(own)
                });
                let copies: Vec<_> = copies.collect();
                strokes.extend(copies);
            },
        );
        new.is_some_and(|new| self.pick_layer(Some(&new)))
    }

    /// Puts all that a layer does into the one under it, which is in hand then.
    ///
    /// # Errors
    ///
    /// With what is in the way.
    pub fn merge_layer(&mut self, name: &str) -> Result<(), String> {
        let mut why = "There is nothing to merge.".to_owned();
        let under = self.with_strokes(
            |document| match document.merge_layer(name) {
                Ok(under) => Some(under.name),
                Err(error) => {
                    why = error;
                    None
                }
            },
            |strokes, under| {
                for scar in strokes.iter_mut().flatten() {
                    if is_on(scar, name) {
                        *scar = scar.on_slider(Some(under.as_str().into()));
                    }
                }
            },
        );
        match under {
            Some(under) => {
                self.pick_layer(Some(&under));
                Ok(())
            }
            None => Err(why),
        }
    }

    /// Replaces all that a layer does. It is emptied and in hand while `fill` makes ordinary
    /// edits, and all of it is one step to undo. If `fill` returns `None`, nothing has changed.
    ///
    /// The layers in `aside` are hidden meanwhile, so what they do comes on top of the new
    /// work: a limb's own touches stay when the copy under them is made again. Parts on the
    /// layer stay too, for `fill` to change or to delete.
    pub fn refill_layer<T>(
        &mut self,
        name: &str,
        aside: &[&str],
        fill: impl FnOnce(&mut Self) -> Option<T>,
    ) -> Option<T> {
        if self.is_shaping() {
            return None;
        }
        self.drop_joint();
        let before = self.whole();
        let steps = self.changes.len();
        let refill = self.document.as_mut()?.open_layer(name, aside, |_| true)?;
        let undone = std::mem::take(&mut self.undone);
        // Their places stay, because undo goes by the number of strokes.
        for stroke in &mut self.strokes {
            stroke.retain(|scar| !is_on(scar, name));
        }
        self.rebuild();
        let filled = fill(self);
        self.drop_joint();
        if let Some(document) = &mut self.document {
            document.close_layer(refill, filled.is_some());
        }
        self.changes.truncate(steps);
        if filled.is_some() {
            let change = Change::Slider(Box::new(before));
            self.changes.push((self.strokes.len(), change));
            self.undone.clear();
        } else {
            self.swap_whole(before);
            self.undone = undone;
        }
        self.rebuild();
        filled
    }

    /// Changes the sliders in the file and then the strokes, in one step to undo.
    fn with_strokes(
        &mut self,
        edit: impl FnOnce(&mut Document) -> Option<String>,
        change: impl FnOnce(&mut Vec<Vec<Scar>>, &String),
    ) -> Option<String> {
        if self.is_shaping() {
            return None;
        }
        self.drop_joint();
        let before = self.whole();
        let steps = self.changes.len();
        let mut name = None;
        self.edit_sliders(|document| {
            name = edit(document);
            name.is_some()
        });
        self.drop_joint();
        let name = name?;
        self.changes.truncate(steps);
        change(&mut self.strokes, &name);
        let change = Change::Slider(Box::new(before));
        self.changes.push((self.strokes.len(), change));
        self.repose();
        Some(name)
    }
}

fn is_on(scar: &Scar, slider: &str) -> bool {
    scar.slider().is_some_and(|name| **name == *slider)
}

#[cfg(test)]
mod tests {
    use flesh_kernel::{Brush, Follow, Pose, Vec3};

    use super::*;
    use crate::{OrbitCamera, Tool};

    const BEAST: &str = "creature beast {
  anatomy {
    bone body {
      points = [(0, 0, 0), (0, 0.4, 0), (0, 0.8, 0)]
      radius = [0.2, 0.18, 0.1]
    }
    bone arm {
      parent = body.points[1]
      points = [(0.15, 0, 0), (0.5, 0, 0), (0.8, 0, 0)]
      radius = [0.07, 0.06, 0.04]
    }
  }
}
";

    fn beast(name: &str) -> (Studio, OrbitCamera, std::path::PathBuf) {
        let folder = std::env::temp_dir().join(format!("edit-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("beast.flesh");
        std::fs::write(&path, BEAST).unwrap();
        let studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (studio, camera, path)
    }

    fn sculpt(studio: &mut Studio, camera: &OrbitCamera, at: Vec3) {
        let mut brushes = studio.brushes();
        brushes.picked = Brush::Clay;
        studio.set_brushes(brushes);
        let ray = |to: Vec3| (to - camera.eye()).normalize();
        assert!(studio.sculpt_press(camera, ray(at), false, false));
        for i in 1..=8 {
            studio.sculpt_drag(camera.eye(), ray(at - Vec3::Y * 0.01 * i as f32));
        }
        studio.sculpt_release();
    }

    fn scar(studio: &mut Studio, camera: &OrbitCamera, at: Vec3) {
        let ray = |to: Vec3| (to - camera.eye()).normalize();
        assert!(studio.press(camera.eye(), ray(at)));
        for i in 1..=20 {
            studio.drag(camera.eye(), ray(at + Vec3::Y * 0.01 * i as f32));
        }
        studio.release();
    }

    fn pull(studio: &mut Studio, camera: &OrbitCamera, joint: &str) {
        let handle = studio.handle_named(joint).unwrap();
        let [x, y] = camera.locate(studio.handles()[handle].position);
        studio.grab(handle, camera, camera.ray(x, y), Tool::Stretch);
        studio.pull(camera.eye(), camera.ray(x + 0.1, y + 0.1), Follow::Limb);
        studio.drop_joint();
    }

    /// How far things are all over the creature.
    fn look(studio: &Studio) -> Vec<f32> {
        let at = |i: usize, step: f32| (i as f32 * step).fract();
        let spots = (0..4000).map(|i| {
            let [x, y, z] = [0.618_034, 0.754_878, 0.569_84].map(|step| at(i, step));
            Vec3::new(1.2 * x - 0.2, 1.0 * y - 0.1, 0.6 * z - 0.3)
        });
        spots.map(|q| studio.flesh().distance(q).value).collect()
    }

    fn gap(a: &[f32], b: &[f32]) -> f32 {
        a.iter()
            .zip(b)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max)
    }

    #[test]
    fn a_layer_takes_all_kinds_of_work_and_hides_it() {
        let (mut studio, camera, path) = beast("kinds");
        let plain = look(&studio);
        assert!(studio.add_layer());
        let layer = studio.layer_in_hand().unwrap();
        assert_eq!(layer.label, "Edits 1");
        assert!(gap(&look(&studio), &plain) == 0.0);

        sculpt(&mut studio, &camera, Vec3::new(0.0, 0.5, 0.0));
        scar(&mut studio, &camera, Vec3::new(0.02, 0.1, 0.0));
        pull(&mut studio, &camera, "arm.2");
        assert!(studio.take_astray().is_none());
        let done = look(&studio);
        assert!(gap(&done, &plain) > 0.05);
        assert!(
            studio
                .strokes()
                .iter()
                .flatten()
                .all(|s| is_on(s, &layer.name))
        );

        let state = |is_hidden| EditLayer {
            is_hidden,
            is_locked: false,
        };
        assert!(studio.set_layer(&layer.name, state(true)));
        assert!(gap(&look(&studio), &plain) < 1e-4);
        assert!(studio.why_not_on_layer().is_some());
        assert!(studio.set_layer(&layer.name, state(false)));
        assert!(gap(&look(&studio), &done) < 1e-4);

        // The file says the same.
        studio.save().unwrap();
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert!(gap(&look(&again), &done) < 1e-4);
        assert!(again.layer_in_hand().is_none());

        // Everything can be undone, one by one, and comes back.
        for _ in 0..5 {
            studio.undo();
        }
        assert!(gap(&look(&studio), &plain) < 1e-4);
        assert!(studio.strokes().is_empty() && studio.edit_layers().len() == 1);
        for _ in 0..3 {
            studio.redo();
        }
        assert!(gap(&look(&studio), &done) < 1e-4);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    /// Grows a horn out of the end of the body and returns the name of its last joint.
    fn grow_horn(studio: &mut Studio, camera: &OrbitCamera) -> String {
        let names = |studio: &Studio| -> Vec<String> {
            let handles = 0..studio.handles().len();
            handles.map(|i| studio.handle_name(i).to_owned()).collect()
        };
        let before = names(studio);
        let root = studio.handle_named("body.1").unwrap();
        let [x, y] = camera.locate(studio.handles()[root].position);
        studio.grab(root, camera, camera.ray(x, y), Tool::Grow);
        for i in 1..=10 {
            let far = 0.035 * i as f32;
            let ray = camera.ray(x - far, y);
            studio.pull(camera.eye(), ray, Follow::Limb);
        }
        studio.drop_joint();
        let mut new = names(studio).into_iter().filter(|n| !before.contains(n));
        new.next_back().expect("a horn has grown")
    }

    #[test]
    fn a_hidden_part_keeps_its_sculpting_and_its_pose() {
        let (mut studio, camera, path) = beast("horn");
        let plain = look(&studio);
        let bones = studio.armature().joints(&Pose::default()).len();
        assert!(studio.add_layer());
        let horns = studio.layer_in_hand().unwrap().name;
        let tip = grow_horn(&mut studio, &camera);
        assert_eq!(studio.take_astray(), None);
        // What another layer does to it, and what is sculpted on the plain creature.
        assert!(studio.add_layer());
        let at = |studio: &Studio| {
            let handle = studio.handle_named(&tip).unwrap();
            studio.handles()[handle].position
        };
        let on = at(&studio);
        sculpt(&mut studio, &camera, on);
        assert!(studio.pick_layer(None));
        scar(&mut studio, &camera, on);
        let turned = studio.turn_joint(&tip, flesh_kernel::Quat::from_rotation_z(0.3));
        assert!(turned.is_some());
        let strokes = studio.strokes().len();
        let done = look(&studio);
        assert!(gap(&done, &plain) > 0.05);

        let state = |is_hidden| EditLayer {
            is_hidden,
            is_locked: false,
        };
        assert!(studio.set_layer(&horns, state(true)));
        assert!(
            gap(&look(&studio), &plain) < 0.02,
            "{}",
            gap(&look(&studio), &plain)
        );
        assert!(studio.handle_named(&tip).is_none());
        assert_eq!(
            studio.shown_armature().joints(&Pose::default()).len(),
            bones
        );
        let shipped = studio.resting_flesh();
        assert!(shipped.part(&tip).is_none());
        // Its bone is hidden too, and the skin has all of its clay while the bones show.
        studio.set_depth(crate::Anatomy::Bones);
        assert!(studio.flesh().is_bones() && studio.flesh().part(&tip).is_none());
        assert!(studio.resting_flesh().part(&tip).is_none());
        studio.set_depth(crate::Anatomy::Clothes);
        assert!(gap(&look(&studio), &plain) < 0.02);

        // Work on the rest and a trip to the disk take nothing off it.
        pull(&mut studio, &camera, "arm.2");
        assert!(studio.delete_from(studio.armature().find("arm.2").unwrap()));
        studio.save().unwrap();
        let mut again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert!(again.handle_named(&tip).is_none());
        assert_eq!(again.strokes().len(), strokes);
        for studio in [&mut studio, &mut again] {
            assert!(studio.set_layer(&horns, state(false)));
            assert!(studio.handle_named(&tip).is_some());
            assert_eq!(studio.strokes().len(), strokes);
            let points = studio.strokes().iter().flatten().map(|s| s.points().len());
            assert!(points.min().unwrap() > 1);
        }
        studio.undo();
        studio.undo();
        studio.undo();
        assert!(studio.set_layer(&horns, state(false)));
        assert!(
            gap(&look(&studio), &done) < 2e-3,
            "{}",
            gap(&look(&studio), &done)
        );

        // Without the layer they are gone for good, until that is undone.
        assert!(studio.delete_slider(&horns));
        assert!(studio.armature().find(&tip).is_none());
        studio.undo();
        assert!(gap(&look(&studio), &done) < 2e-3);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_plate_is_not_in_hand_while_it_is_hidden() {
        let (_, _, path) = beast("plate");
        let plate = "    plate shield {
      parent = body.points[1]
      outline = [(0.05, -0.05, 0.2), (-0.05, -0.05, 0.2), (0, 0.05, 0.2)]
      thickness = 0.01
      edit = edits_1
    }
";
        let layer = "  sliders {
    edits_1 {
      layer = true
      value = 1
      range = [0, 1]
    }
  }
";
        let text = BEAST.replace("  anatomy {\n", &format!("{layer}  anatomy {{\n{plate}"));
        std::fs::write(&path, text).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        studio.pick_plate("shield".into());
        assert!(studio.can_row(None));
        let state = |is_hidden| EditLayer {
            is_hidden,
            is_locked: false,
        };
        assert!(studio.set_layer("edits_1", state(true)));
        assert!(studio.picked().is_none() && !studio.can_row(None));
        assert!(studio.set_layer("edits_1", state(false)));
        assert_eq!(studio.picked().map(|name| &**name), Some("shield"));
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn the_plain_creature_can_be_worked_on_under_a_layer() {
        let (mut studio, camera, path) = beast("under");
        assert!(studio.add_layer());
        let name = studio.layer_in_hand().unwrap().name;
        sculpt(&mut studio, &camera, Vec3::new(0.0, 0.5, 0.0));
        assert!(studio.pick_layer(None));
        sculpt(&mut studio, &camera, Vec3::new(0.0, 0.2, 0.0));
        pull(&mut studio, &camera, "arm.2");
        assert!(
            studio.strokes()[1]
                .iter()
                .all(|scar| scar.slider().is_none())
        );
        let both = look(&studio);

        // Copied and merged again, it is twice as high.
        assert!(studio.copy_layer(&name));
        let copy = studio.layer_in_hand().unwrap().name;
        assert!(copy != name && gap(&look(&studio), &both) > 1e-3);
        let twice = look(&studio);
        assert_eq!(studio.merge_layer(&copy), Ok(()));
        assert_eq!(studio.edit_layers().len(), 1);
        assert_eq!(studio.layer_in_hand().unwrap().name, name);
        assert!(
            studio
                .strokes()
                .iter()
                .flatten()
                .all(|scar| !is_on(scar, &copy))
        );
        studio.undo();
        assert!(gap(&look(&studio), &twice) < 1e-4);
        studio.undo();
        assert!(gap(&look(&studio), &both) < 1e-4);

        assert!(studio.delete_slider(&name));
        assert_eq!(
            studio.strokes().iter().flatten().count(),
            studio.strokes()[1].len()
        );
        assert!(studio.edit_layers().is_empty() && studio.layer_in_hand().is_none());
        studio.undo();
        assert!(gap(&look(&studio), &both) < 1e-4);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    /// Two arms, the first of which is worked on and copied, and then again.
    #[test]
    fn own_touches_stay_when_the_copy_under_them_is_made_again() {
        let (_, camera, path) = beast("refill");
        let text = BEAST.replace(
            "    }\n  }\n}\n",
            "    }
    bone leg {
      parent = body.points[0]
      points = [(0.15, 0, 0), (0.5, 0, 0), (0.8, 0, 0)]
      radius = [0.07, 0.06, 0.04]
    }
  }
}
",
        );
        std::fs::write(&path, text).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        let thick = |studio: &Studio, joint: &str| {
            let points = &studio.document.as_ref().unwrap().body().points;
            points
                .iter()
                .find(|p| p.joint == joint)
                .unwrap()
                .muscle
                .unwrap()
        };
        let thicken = |studio: &mut Studio, joint: &str, size: f32| {
            let document = studio.document.as_mut().unwrap();
            assert!(document.set_muscle(joint, size));
            document.release();
            let before = studio.body();
            studio
                .changes
                .push((studio.strokes.len(), Change::Shape(before)));
            studio.rebuild();
        };
        let limbs = |studio: &Studio| ["arm.0", "leg.0"].map(|j| studio.armature.find(j).unwrap());
        let on = |studio: &Studio, layer: &str| {
            let scars = studio.strokes.iter().flatten();
            scars.filter(|scar| is_on(scar, layer)).count()
        };
        assert!(studio.add_layer());
        let copy = studio.layer_in_hand().unwrap().name;
        assert!(studio.add_layer());
        let own = studio.layer_in_hand().unwrap().name;

        // The first copy, and a touch of its own.
        studio.pick_layer(None);
        thicken(&mut studio, "arm.1", 0.5);
        sculpt(&mut studio, &camera, Vec3::new(0.5, 0.4, 0.09));
        studio.sculpt_release();
        let make = |studio: &mut Studio| {
            studio.refill_layer(&copy, &[&own], |studio| {
                let [arm, leg] = limbs(studio);
                studio.duplicate(arm, &[leg])
            })
        };
        assert_eq!(make(&mut studio), Some(1));
        assert!((thick(&studio, "leg.1") - 0.5).abs() < 1e-3);
        assert_eq!(on(&studio, &copy), 1);
        studio.pick_layer(Some(&own));
        thicken(&mut studio, "leg.1", 1.0);
        assert!(studio.take_astray().is_none());

        // The first arm gets better, and so does the copy. The touch still adds as much.
        studio.pick_layer(None);
        thicken(&mut studio, "arm.1", 0.4);
        let before = studio.contents();
        let steps = studio.changes.len();
        assert_eq!(make(&mut studio), Some(1));
        let leg = thick(&studio, "leg.1");
        assert!((leg - 0.9).abs() < 2e-3, "{leg}");
        assert!((thick(&studio, "arm.1") - 0.4).abs() < 1e-4);
        assert_eq!(
            on(&studio, &copy),
            1,
            "the copied stroke is not there twice"
        );
        assert_eq!(studio.changes.len(), steps + 1);
        assert!(
            studio
                .edit_layers()
                .iter()
                .all(|l| !l.layer.unwrap().is_hidden)
        );
        assert!(studio.layer_in_hand().is_none());

        let after = studio.contents();
        studio.undo();
        assert_eq!(studio.contents(), before);
        studio.redo();
        assert_eq!(studio.contents(), after);

        // Nothing happens if it can't be filled.
        let steps = studio.changes.len();
        assert_eq!(studio.refill_layer(&copy, &[&own], |_| None::<()>), None);
        assert_eq!(studio.contents(), after);
        assert_eq!(studio.changes.len(), steps);
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }
}
