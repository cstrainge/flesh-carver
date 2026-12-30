//! The sliders that come with a creature, and making new ones by reshaping it.

use std::hash::{BuildHasher, RandomState};
use std::sync::Arc;

use flesh_creature::{Document, EditLayer, MaskLabel};
use flesh_kernel::{Armature, Move, Pose, Scar};

use super::{Body, Change, Studio, own_points, sheets::UNNAMED};

/// A slider of the creature.
#[derive(Clone, Debug, PartialEq)]
pub struct OwnSlider {
    /// What the file calls it.
    pub name: String,
    pub label: String,
    /// The title that it goes under, if it has one.
    pub group: Option<String>,
    pub value: f32,
    pub range: [f32; 2],
    /// Whether it can get another shape or name, or be taken out. Those of a creature that
    /// this one starts from cannot.
    pub is_own: bool,
    /// Whether it does nothing at 0.
    pub reshapes: bool,
    /// If it is an edit layer, how that is set.
    pub layer: Option<EditLayer>,
    /// Whether it does nothing yet, because nothing was put into it.
    pub is_empty: bool,
}

/// Everything as it was before the creature was reshaped to make a slider.
pub(super) struct Mark {
    /// How many steps there were to undo. Undo stops there.
    steps: usize,
    /// How many strokes there were.
    strokes: usize,
    before: Whole,
    /// The slider that strokes belong to until then.
    pub(super) sheet: Arc<str>,
}

/// All that can change while a slider is made.
pub(crate) struct Whole {
    body: Body,
    pose: Pose,
    moves: Arc<[Move]>,
    pub(super) strokes: Vec<Vec<Scar>>,
    masks: Vec<MaskLabel>,
}

impl Studio {
    /// The creature that all [variants](flesh_mesh::Model::variant) of this one come from, if
    /// it has sliders.
    pub fn original(&self) -> Option<Armature> {
        self.document.as_ref()?.original()
    }

    pub fn sliders(&self) -> Vec<OwnSlider> {
        let Some(document) = &self.document else {
            return Vec::new();
        };
        let sliders = document.slider_settings().into_iter();
        sliders
            .map(|slider| OwnSlider {
                is_empty: slider.is_empty && !self.is_sculpted_on(&slider.name),
                is_own: document.is_own_slider(&slider.name),
                name: slider.name,
                label: slider.label,
                group: slider.group,
                value: slider.value as f32,
                range: slider.range.map(|end| end as f32),
                reshapes: slider.reshapes,
                layer: slider.layer,
            })
            .collect()
    }

    /// Moves one of the creature's sliders, for as long as it is held. Finish with
    /// [`drop_joint`](Self::drop_joint), which makes it one step to undo.
    pub fn set_slider(&mut self, name: &str, value: f32) {
        self.tune_sliders(&[(name.to_owned(), f64::from(value))]);
    }

    /// Puts all sliders that reshape the creature back to the middle, in one step to undo.
    pub fn reset_sliders(&mut self) {
        self.place_sliders(|_| 0.0);
    }

    /// Puts all sliders that reshape the creature somewhere, in one step to undo.
    pub fn shuffle_sliders(&mut self) {
        self.place_sliders(|[low, high]| {
            let x = RandomState::new().hash_one(0) as f64 / u64::MAX as f64;
            // Most of them near the middle, because extremes add up.
            let far = (2.0 * x - 1.0).powi(3) * 0.6 + (2.0 * x - 1.0) * 0.3;
            if far < 0.0 { -low * far } else { high * far }
        });
    }

    fn place_sliders(&mut self, place: impl Fn([f64; 2]) -> f64) {
        self.drop_joint();
        let sliders = self.sliders().into_iter();
        // Layers are the artist's own work, not another look of the creature.
        let sliders = sliders.filter(|slider| slider.reshapes && slider.layer.is_none());
        let sliders: Vec<_> = sliders
            .map(|slider| (slider.name, place(slider.range.map(f64::from))))
            .collect();
        if !sliders.is_empty() {
            self.tune_sliders(&sliders);
            self.drop_joint();
        }
    }

    fn tune_sliders(&mut self, sliders: &[(String, f64)]) {
        if self.is_shaping() {
            return;
        }
        self.edit_sliders(|document| document.tune_sliders(sliders));
    }

    /// Changes something about the sliders in the file, and the body with it. Returns whether
    /// that was possible.
    pub(crate) fn edit_sliders(&mut self, edit: impl FnOnce(&mut Document) -> bool) -> bool {
        self.stop_playing();
        self.hold_all();
        let Some(document) = &mut self.document else {
            return false;
        };
        if !edit(document) {
            return false;
        }
        let built = document.build();
        let points = own_points(&built);
        if let (Some(armature), Some(grab)) = (built.armature, &self.grab) {
            self.pose = grab.pose.carried(&grab.before.armature, &armature);
            self.set_body(Body { armature, points });
        }
        self.reshaped();
        true
    }

    /// Calls a slider something else and puts it under a title, or under none.
    pub fn label_slider(&mut self, name: &str, label: &str, group: &str) -> bool {
        self.drop_joint();
        let is_done =
            self.edit_sliders(|document| document.label_slider(name, Some(label), Some(group)));
        self.drop_joint();
        is_done
    }

    /// Takes a slider out, and what it does to the creature with it.
    pub fn delete_slider(&mut self, name: &str) -> bool {
        self.drop_joint();
        let document = self.document.as_ref();
        let has_parts = document.is_some_and(|d| !d.parts_on_layer(name).is_empty());
        let before = (has_parts || self.is_sculpted_on(name)).then(|| self.whole());
        let steps = self.undo.steps();
        let is_done = self.edit_sliders(|document| document.delete_slider(name));
        self.drop_joint();
        if let Some(before) = before.filter(|_| is_done) {
            // Their places stay, because others are known by their number.
            for stroke in &mut self.strokes {
                stroke.retain(|scar| scar.slider().is_none_or(|slider| **slider != *name));
                for scar in stroke {
                    scar.prune(&self.flesh);
                }
            }
            let change = Change::Slider(Box::new(before));
            self.undo.squash(steps, change);
            self.repose();
        }
        is_done
    }

    /// Whether everything that is changed goes into a slider now.
    pub fn is_shaping(&self) -> bool {
        self.mark.is_some()
    }

    /// The slider that gets another shape, if it is not a new one.
    pub fn shaped_slider(&self) -> Option<OwnSlider> {
        let name = self.document.as_ref()?.shaped_slider()?;
        Some(OwnSlider {
            label: name.label,
            group: name.group,
            name: name.name,
            value: 1.0,
            range: name.range.map(|end| end as f32),
            is_own: true,
            reshapes: true,
            layer: name.layer,
            is_empty: false,
        })
    }

    /// From now on, all that is changed goes into a slider. With the name of one, that gets
    /// another shape, and the creature shows what it does all the way up. Returns false if
    /// the creature has no file, or that slider is not in it.
    pub fn start_slider(&mut self, slider: Option<&str>) -> bool {
        self.finish_expression();
        self.stop_playing();
        self.drop_joint();
        let mark = Mark {
            steps: self.undo.steps(),
            strokes: self.strokes.len(),
            before: self.whole(),
            sheet: slider.unwrap_or(UNNAMED).into(),
        };
        let Some(document) = &mut self.document else {
            return false;
        };
        if !document.start_shaping(slider) {
            return false;
        }
        self.mark = Some(mark);
        self.undo.forget_undone();
        self.forget_steps();
        self.rebuild();
        true
    }

    /// Makes a slider of all that was reshaped, in one step to undo. Returns what a slider
    /// cannot change and now stays the same wherever it stands.
    ///
    /// # Errors
    ///
    /// With what is in the way. Then nothing has changed, and the artist can go on.
    pub fn finish_slider(&mut self, label: &str, group: &str) -> Result<Vec<String>, String> {
        self.stop_playing();
        self.drop_joint();
        let old = self.shaped_slider();
        let had_strokes = old.is_some_and(|slider| self.is_sculpted_on(&slider.name));
        let (Some(mark), Some(document)) = (&self.mark, &mut self.document) else {
            return Ok(Vec::new());
        };
        let new = self.strokes.get(mark.strokes..).unwrap_or_default();
        let is_sculpted = had_strokes || new.iter().any(|stroke| !stroke.is_empty());
        let shaped = document.finish_shaping(label, group, is_sculpted);
        let shaped = shaped.map_err(|why| why.to_string())?;
        if let Some(mark) = self.mark.take() {
            let name: Arc<str> = shaped.name.into();
            self.name_sheet(&name);
            for scar in self.strokes.iter_mut().skip(mark.strokes).flatten() {
                *scar = scar.on_slider(Some(name.clone()));
            }
            let change = Change::Slider(Box::new(mark.before));
            self.undo.squash(mark.steps, change);
        }
        self.undo.forget_undone();
        self.forget_steps();
        self.rebuild();
        Ok(shaped.left_out)
    }

    /// Puts everything back to how it was before [`start_slider`](Self::start_slider).
    pub fn cancel_slider(&mut self) {
        self.stop_playing();
        self.drop_joint();
        let Some(mark) = self.mark.take() else {
            return;
        };
        if let Some(document) = &mut self.document {
            document.cancel_shaping();
        }
        self.undo.forget_after(mark.steps);
        self.forget_steps();
        self.swap_whole(mark.before);
        self.repose();
    }

    /// What was made last can only be tuned while nothing else has happened.
    pub(super) fn forget_steps(&mut self) {
        self.row = None;
        self.split = None;
        self.fan_found.take();
    }

    /// How many steps cannot be undone for now.
    pub(super) fn floor(&self) -> usize {
        self.mark.as_ref().map_or(0, |mark| mark.steps)
    }

    pub(super) fn whole(&self) -> Whole {
        Whole {
            body: self.body(),
            pose: self.pose.clone(),
            moves: self.moves.clone(),
            strokes: self.strokes.clone(),
            masks: self.masks.labels.clone(),
        }
    }

    pub(super) fn swap_whole(&mut self, to: Whole) -> Whole {
        let old = self.whole();
        self.set_body(to.body);
        self.pose = to.pose;
        self.moves = to.moves;
        self.strokes = to.strokes;
        self.swap_labels(to.masks);
        old
    }
}

#[cfg(test)]
mod tests {
    use flesh_kernel::{Follow, Vec3};

    use super::*;
    use crate::{OrbitCamera, Tool};

    const BEAST: &str = "creature beast {
  sliders {
    bulky {
      label = \"Bulky\"
      value = 0
      arm_left.radius *= 1.5
      arm_right.radius *= 1.5
    }
  }
  anatomy {
    bone body {
      points = [(0, 0, 0), (0, 0.4, 0), (0, 0.8, 0)]
      radius = [0.2, 0.18, 0.1]
    }
    bone arm_left {
      parent = body.points[1]
      points = [(0.15, 0, 0), (0.5, 0, 0), (0.8, 0, 0)]
      radius = [0.07, 0.06, 0.04]
    }
    bone arm_right {
      parent = body.points[1]
      points = [(-0.15, 0, 0), (-0.5, 0, 0), (-0.8, 0, 0)]
      radius = [0.07, 0.06, 0.04]
    }
  }
}
";

    fn beast(name: &str) -> (Studio, OrbitCamera) {
        let folder = std::env::temp_dir().join(format!("sliders-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("beast.flesh");
        std::fs::write(&path, BEAST).unwrap();
        let studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        std::fs::remove_dir_all(folder).unwrap();
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (studio, camera)
    }

    fn joint(studio: &Studio, name: &str) -> (Vec3, f32) {
        let handle = studio.handle_named(name).unwrap();
        (studio.handles()[handle].position, studio.thickness(handle))
    }

    fn haul(studio: &mut Studio, camera: &OrbitCamera, name: &str, by: [f32; 2]) {
        let handle = studio.handle_named(name).unwrap();
        let [x, y] = camera.locate(studio.handles()[handle].position);
        studio.grab(handle, camera, camera.ray(x, y), Tool::Stretch);
        studio.pull(camera.eye(), camera.ray(x + by[0], y + by[1]), Follow::Limb);
        studio.drop_joint();
    }

    #[test]
    fn moving_a_slider_is_one_step_to_undo() {
        let (mut studio, _) = beast("undo");
        let first = studio.contents();
        for value in [0.2, 0.7, 1.0] {
            studio.set_slider("bulky", value);
        }
        studio.drop_joint();
        assert!((joint(&studio, "arm_left.1").1 - 0.09).abs() < 1e-5);
        assert!(studio.is_unsaved());
        studio.undo();
        assert_eq!(studio.contents(), first);
        assert!((joint(&studio, "arm_left.1").1 - 0.06).abs() < 1e-5);
        assert!(!studio.can_undo() && !studio.is_unsaved());
        studio.redo();
        assert_eq!(studio.sliders()[0].value, 1.0);
        assert!((joint(&studio, "arm_left.1").1 - 0.09).abs() < 1e-5);
        studio.reset_sliders();
        assert_eq!(studio.contents(), first);
        studio.undo();
        assert_eq!(studio.sliders()[0].value, 1.0);
        // Where it was already is no step.
        studio.set_slider("bulky", 1.0);
        studio.drop_joint();
        studio.undo();
        assert!(!studio.can_undo());
        studio.shuffle_sliders();
        assert!(studio.can_undo());
    }

    #[test]
    fn a_slider_made_with_the_mirror_on_works_on_both_sides() {
        let (mut studio, camera) = beast("mirror");
        studio.set_mirror(true);
        let first = studio.contents();
        assert!(studio.start_slider(None));
        assert!(!studio.can_undo());
        assert!(studio.finish_slider("Long", "").is_err());
        haul(&mut studio, &camera, "arm_left.2", [0.1, 0.05]);
        haul(&mut studio, &camera, "arm_left.1", [0.0, 0.05]);
        // Sculpting goes with it.
        let [x, y] = camera.locate(joint(&studio, "body.1").0);
        assert!(studio.sculpt_press(&camera, camera.ray(x, y), false, false));
        studio.sculpt_drag(camera.eye(), camera.ray(x + 0.05, y));
        studio.sculpt_release();
        // Undo goes no further back than where the slider began.
        while studio.can_undo() {
            studio.undo();
        }
        assert!(studio.is_shaping());
        while studio.can_redo() {
            studio.redo();
        }
        let long = joint(&studio, "arm_left.2").0;
        assert_eq!(studio.finish_slider("Long", "Arms"), Ok(Vec::new()));
        assert!(!studio.is_shaping());
        let slider = studio.sliders().pop().unwrap();
        assert_eq!(
            (&*slider.name, slider.group.as_deref(), slider.value),
            ("long", Some("Arms"), 1.0)
        );
        assert!(joint(&studio, "arm_left.2").0.distance(long) < 2e-3);
        assert!(studio.is_sculpted_on("long"));
        for value in [1.0, 0.4, -1.0] {
            studio.set_slider("long", value);
            studio.drop_joint();
            let [left, right] = ["arm_left.2", "arm_right.2"].map(|name| joint(&studio, name).0);
            let across = left * Vec3::new(-1.0, 1.0, 1.0);
            assert!(across.distance(right) < 2e-3, "{left} {right}");
        }
        assert_eq!(studio.strokes().len(), 1);
        // It is one step, whatever was done for it.
        studio.undo();
        studio.undo();
        studio.undo();
        assert_eq!(studio.contents(), first);
        assert!(!studio.can_undo());
        studio.redo();
        assert_eq!(studio.strokes().len(), 1);
        assert!(joint(&studio, "arm_left.2").0.distance(long) < 2e-3);
    }

    #[test]
    fn a_slider_can_be_changed_renamed_and_taken_out() {
        let (mut studio, camera) = beast("change");
        let first = studio.contents();
        assert!(studio.start_slider(Some("bulky")));
        assert_eq!(studio.shaped_slider().unwrap().label, "Bulky");
        assert!((joint(&studio, "arm_left.1").1 - 0.09).abs() < 1e-4);
        haul(&mut studio, &camera, "arm_left.2", [0.1, 0.05]);
        studio.cancel_slider();
        assert_eq!(studio.contents(), first);
        assert!((joint(&studio, "arm_left.1").1 - 0.06).abs() < 1e-5);
        assert!(!studio.can_undo());

        assert!(studio.label_slider("bulky", "Beefy", "Arms"));
        let slider = &studio.sliders()[0];
        assert_eq!(
            (&*slider.label, slider.group.as_deref()),
            ("Beefy", Some("Arms"))
        );
        assert!(studio.label_slider("bulky", "Beefy", ""));
        assert_eq!(studio.sliders()[0].group, None);
        studio.set_slider("bulky", 1.0);
        studio.drop_joint();
        assert!(studio.delete_slider("bulky"));
        assert!(studio.sliders().is_empty());
        assert!((joint(&studio, "arm_left.1").1 - 0.06).abs() < 1e-5);
        for _ in 0..4 {
            studio.undo();
        }
        assert_eq!(studio.contents(), first);
    }
}
