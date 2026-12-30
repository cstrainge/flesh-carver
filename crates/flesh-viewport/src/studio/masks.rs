//! Masks that the artist paints on the creature, for other programs.

use std::sync::Arc;

use flesh_creature::MaskLabel;
use flesh_kernel::{Finish, Mask, PaintBlend, Scar, Stamp, Tip, Vec3, Within};

use super::{Change, Place, Studio};
use crate::OrbitCamera;

/// The masks of a creature, and the one in hand.
pub(super) struct Masks {
    pub labels: Vec<MaskLabel>,
    picked: usize,
    brush: MaskBrush,
    /// Whether the one in hand shows.
    is_open: bool,
    /// How many changes there were when its look began to change, until that is one change.
    tuned: Option<Place>,
    /// Its paint. It is only worked out while it shows.
    pub shown: Option<Mask>,
}

/// The layers that a creature has inside until the artist makes others, from the deepest: what
/// they are called, where they are relative to its size, their color and how they shine.
const INSIDE: [(&str, Within, [u8; 3], u8); 5] = [
    ("flesh", Within::Depth(0.03), [0x5c, 0x10, 0x10], 80),
    ("muscle", Within::Muscles, [0x96, 0x20, 0x1a], 75),
    ("fat", Within::Depth(0.007), [0xd2, 0xa8, 0x58], 65),
    ("bone", Within::Bones, [0xdc, 0xcf, 0xb0], 45),
    ("skin", Within::Depth(0.003), [0xb8, 0x62, 0x56], 55),
];

/// The brush for masks.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MaskBrush {
    /// Relative to the size of the whole creature.
    pub width: f32,
    /// How much paint one stroke leaves at most, up to 1.
    pub strength: f32,
    /// How it touches down. Each stroke gets a seed of its own.
    #[serde(default)]
    pub tip: Tip,
}

impl Default for Masks {
    fn default() -> Self {
        Self {
            labels: Vec::new(),
            picked: 0,
            brush: MaskBrush {
                width: 0.07,
                strength: 1.0,
                tip: Tip::default(),
            },
            is_open: false,
            tuned: None,
            shown: None,
        }
    }
}

impl Studio {
    /// All masks, in the order in which they were made.
    pub fn masks(&self) -> &[MaskLabel] {
        &self.masks.labels
    }

    /// The number of the mask in hand, if there are any.
    pub fn picked_mask(&self) -> Option<usize> {
        let last = self.masks.labels.len().checked_sub(1)?;
        Some(self.masks.picked.min(last))
    }

    pub fn pick_mask(&mut self, mask: usize) {
        self.masks.picked = mask;
        self.follow_mask();
    }

    /// Shows the mask in hand on the creature, or none.
    pub fn show_masks(&mut self, shows: bool) {
        self.masks.is_open = shows;
        self.follow_mask();
    }

    /// The mask that shows on the creature.
    pub fn shown_mask(&self) -> Option<&Mask> {
        self.masks.shown.as_ref()
    }

    pub fn mask_brush(&self) -> MaskBrush {
        self.masks.brush
    }

    pub fn set_mask_brush(&mut self, brush: MaskBrush) {
        let [narrow, wide] = super::Brushes::WIDTHS;
        self.masks.brush = MaskBrush {
            width: brush.width.clamp(narrow, wide),
            strength: brush.strength.clamp(0.05, 1.0),
            tip: brush.tip,
        };
    }

    /// How wide the brush for masks is.
    pub fn mask_width(&self) -> f32 {
        self.masks.brush.width * self.size
    }

    /// Gives the creature layers inside to start from, if it has none.
    pub fn fill_inside(&mut self) {
        if self.masks.labels.iter().any(|label| label.inside.is_some()) {
            return;
        }
        let layers = INSIDE.map(|(name, within, color, shine)| MaskLabel {
            exports: false,
            finish: Some(Finish {
                color,
                shine,
                pores: 0,
                ..Finish::SCAR
            }),
            inside: Some(self.sized(within)),
            ..MaskLabel::new(self.free_name(name, None))
        });
        let picked = self.masks.labels.get(self.masks.picked);
        let picked = picked.map(|label| label.name.clone());
        let labels = layers.into_iter().chain(self.masks.labels.iter().cloned());
        self.change_masks(labels.collect(), |scar| Some(scar.clone()));
        let mut labels = self.masks.labels.iter();
        if let Some(mask) = labels.position(|label| Some(&label.name) == picked.as_ref()) {
            self.masks.picked = mask;
        }
    }

    /// Puts another layer right under the surface and takes it in hand.
    pub fn add_inside(&mut self) {
        if !self.masks.labels.iter().any(|label| label.inside.is_some()) {
            self.fill_inside();
            return;
        }
        let label = MaskLabel {
            exports: false,
            finish: Some(Finish::SCAR),
            inside: Some(Within::Depth(0.003 * self.size)),
            ..MaskLabel::new(self.free_name("layer", None))
        };
        let mut labels = self.masks.labels.clone();
        let last = labels.iter().rposition(|label| label.inside.is_some());
        labels.insert(last.map_or(0, |last| last + 1), label);
        self.change_masks(labels, |scar| Some(scar.clone()));
    }

    /// Changes where a layer inside is, with its thickness relative to the size of the creature. It
    /// is one step to undo like [`set_mask_finish`](Self::set_mask_finish).
    pub fn set_inside(&mut self, mask: usize, within: Within) {
        let within = self.sized(within);
        self.tune_mask(mask, |label| {
            if let Some(inside) = &mut label.inside {
                *inside = within;
            }
        });
    }

    fn sized(&self, within: Within) -> Within {
        match within {
            Within::Depth(thick) => Within::Depth(thick.max(0.0) * self.size),
            shape => shape,
        }
    }

    /// Whether what is in hand is a layer inside, which takes no paint.
    pub fn is_mask_inside(&self) -> bool {
        let picked = self.picked_mask();
        picked.is_some_and(|picked| self.masks.labels[picked].inside.is_some())
    }

    /// How large the creature is, which the thickness of its layers goes by.
    pub fn girth(&self) -> f32 {
        self.size
    }

    /// Whether the mask in hand is locked.
    pub fn is_mask_locked(&self) -> bool {
        let picked = self.picked_mask();
        picked.is_some_and(|picked| self.masks.labels[picked].is_locked)
    }

    /// Starts to paint the mask in hand, or to wipe it off. The first stroke makes a mask if
    /// there is none. Go on as with [sculpting](Self::sculpt_drag). Returns false if the ray
    /// misses, if it hits an eye or a tooth, or if the mask is locked.
    pub fn mask_press(&mut self, camera: &OrbitCamera, ray: Vec3, wipes: bool) -> bool {
        if self.is_mask_locked() || self.is_mask_inside() {
            return false;
        }
        let Some(hit) = self.seen().raycast(camera.eye(), ray) else {
            return false;
        };
        if self.flesh().is_hard_at(hit) && self.flesh().plate_at(hit).is_none() {
            return false;
        }
        self.masks.is_open = true;
        if self.masks.labels.is_empty() {
            let old = self.swap_labels(vec![MaskLabel::new(self.free_name("mask", None))]);
            self.did(Change::FirstMask(old));
        }
        self.follow_mask();
        let Some(picked) = self.picked_mask() else {
            return false;
        };
        let name = self.masks.labels[picked].name.clone();
        // Clay is solid or it is not.
        let is_solid = self.is_solid_mask(picked);
        let strength = self.masks.brush.strength;
        let strength = if is_solid { 1.0 } else { strength };
        let strength = if wipes { -strength } else { strength };
        let mut tip = self.masks.brush.tip;
        if is_solid {
            tip = Tip::default();
        } else if tip.stamp != Stamp::Round || tip.varies() {
            let sum = hit.to_array().map(f32::to_bits).into_iter();
            let sum = sum.fold(self.strokes.len() as u32, |sum, bits| {
                (sum ^ bits).wrapping_mul(0x0100_0193)
            });
            tip.seed = (sum >> 16) as u16;
        }
        let blank = Scar::painting(name, self.mask_width(), strength).with_tip(tip);
        self.sculpt_with(blank, camera, ray)
    }

    /// Takes the mask of this name in hand for a plugin to paint, and makes it if there is none.
    /// `None` if it is locked or no paint goes on it.
    pub(crate) fn mask_for_plugin(&mut self, name: &str) -> Result<Option<Arc<str>>, String> {
        let name = MaskLabel::name_from(name).ok_or("A mask needs a name.")?;
        let place = self
            .masks
            .labels
            .iter()
            .position(|label| *label.name == *name);
        if place.is_none() {
            if *self.free_name(&name, None) != *name {
                return Err(format!("A mask called {name} means something else."));
            }
            let mut labels = self.masks.labels.clone();
            labels.push(MaskLabel::new(name));
            self.masks.picked = labels.len() - 1;
            self.change_masks(labels, |scar| Some(scar.clone()));
        }
        let picked = place.unwrap_or(self.masks.labels.len() - 1);
        // Those say what the clay is like, and are all or nothing.
        let is_special = self.is_solid_mask(picked) || self.is_hide_mask(picked);
        self.masks.picked = picked;
        if is_special || self.is_mask_locked() || self.is_mask_inside() {
            return Ok(None);
        }
        self.masks.is_open = true;
        self.follow_mask();
        Ok(Some(self.masks.labels[picked].name.clone()))
    }

    /// Makes another mask and takes it in hand.
    pub fn add_mask(&mut self) {
        self.add_label(MaskLabel::new(self.free_name("mask", None)));
    }

    pub(super) fn add_label(&mut self, label: MaskLabel) {
        let mut labels = self.masks.labels.clone();
        labels.push(label);
        self.masks.picked = labels.len() - 1;
        self.change_masks(labels, |scar| Some(scar.clone()));
    }

    /// Takes the mask in hand that says which clay is solid, and makes it if there is none. It
    /// is of no use to other programs unless the artist says so.
    pub fn pick_solid(&mut self) {
        if let Some(mask) = self.masks().iter().position(MaskLabel::is_solid) {
            self.pick_mask(mask);
            return;
        }
        let mut labels = self.masks.labels.clone();
        labels.push(MaskLabel {
            exports: false,
            ..MaskLabel::new(MaskLabel::SOLID)
        });
        self.masks.picked = labels.len() - 1;
        self.change_masks(labels, |scar| Some(scar.clone()));
    }

    /// Calls a mask something else, as close to `text` as the name of a file can be. Returns
    /// false if that leaves no name.
    pub fn rename_mask(&mut self, mask: usize, text: &str) -> bool {
        let Some(name) = MaskLabel::name_from(text) else {
            return false;
        };
        let Some(old) = self.masks.labels.get(mask).map(|label| label.name.clone()) else {
            return false;
        };
        if *old == *name {
            return true;
        }
        // Those mean something by their names.
        if self.is_solid_mask(mask) || self.is_hide_mask(mask) || *old == *Scar::VEINS {
            return false;
        }
        let name = self.free_name(&name, Some(mask));
        let mut labels = self.masks.labels.clone();
        labels[mask].name = name.clone();
        self.change_masks(labels, |scar| match scar.mask() {
            Some(mask) if *mask == old => Some(scar.on_mask(name.clone())),
            _ => Some(scar.clone()),
        });
        true
    }

    /// Whether a mask comes out as a texture.
    pub fn export_mask(&mut self, mask: usize, exports: bool) {
        let mut labels = self.masks.labels.clone();
        if let Some(label) = labels.get_mut(mask) {
            label.exports = exports;
            self.change_masks(labels, |scar| Some(scar.clone()));
        }
    }

    /// Changes what the creature looks like where the mask in hand is painted. All until
    /// [`finish_release`](Self::finish_release) is one step to undo.
    pub fn set_mask_finish(&mut self, finish: Option<Finish>) {
        let Some(picked) = self.picked_mask() else {
            return;
        };
        if !self.is_solid_mask(picked) {
            self.tune_mask(picked, |label| label.finish = finish);
        }
    }

    /// Changes how much of the look of a mask shows, from 0 to 1. It is one step to undo like
    /// [`set_mask_finish`](Self::set_mask_finish).
    pub fn set_mask_strength(&mut self, mask: usize, strength: f32) {
        let strength = (100.0 * strength.clamp(0.0, 1.0)).round() as u8;
        self.tune_mask(mask, |label| label.strength = strength);
    }

    pub(super) fn is_tuning_mask(&self) -> bool {
        self.masks.tuned.is_some()
    }

    pub(super) fn tune_mask(&mut self, mask: usize, tune: impl FnOnce(&mut MaskLabel)) {
        let old = self.masks.labels.clone();
        let Some(label) = self.masks.labels.get_mut(mask) else {
            return;
        };
        if label.is_locked {
            return;
        }
        tune(label);
        if self.masks.labels == old {
            return;
        }
        if self.masks.tuned != Some(self.place()) {
            let change = Change::Masks(old, self.strokes.clone());
            self.did(change);
            self.masks.tuned = Some(self.place());
        }
    }

    pub fn finish_release(&mut self) {
        if self.masks.tuned.take().is_some() && self.has_fat_masks() {
            self.repose();
        }
    }

    /// Changes how the color of the look of a mask mixes with what is below.
    pub fn set_mask_blend(&mut self, mask: usize, blend: PaintBlend) {
        let label = self.masks.labels.get(mask);
        if label.is_some_and(|label| !label.is_locked) {
            self.relabel(mask, |label| label.blend = blend);
        }
    }

    /// Shows the look of a mask only where the one below it is, or everywhere.
    pub fn cling_mask(&mut self, mask: usize, clings: bool) {
        let label = self.masks.labels.get(mask);
        if label.is_some_and(|label| !label.is_locked) {
            self.relabel(mask, |label| label.clings = clings);
        }
    }

    /// Leaves the look of a mask out, or brings it back.
    pub fn hide_mask(&mut self, mask: usize, is_hidden: bool) {
        self.relabel(mask, |label| label.is_hidden = is_hidden);
    }

    /// Makes a mask safe from brushes and other changes, or lets them at it again.
    pub fn lock_mask(&mut self, mask: usize, is_locked: bool) {
        self.relabel(mask, |label| label.is_locked = is_locked);
    }

    fn relabel(&mut self, mask: usize, change: impl FnOnce(&mut MaskLabel)) {
        let mut labels = self.masks.labels.clone();
        let Some(label) = labels.get_mut(mask) else {
            return;
        };
        change(label);
        if labels != self.masks.labels {
            self.change_masks(labels, |scar| Some(scar.clone()));
        }
    }

    /// Swaps a mask with the one above it, or below it. The look of the one above covers the
    /// other.
    pub fn move_mask(&mut self, mask: usize, is_up: bool) {
        let to = if is_up {
            Some(mask + 1)
        } else {
            mask.checked_sub(1)
        };
        let mut labels = self.masks.labels.clone();
        let Some(to) = to.filter(|to| labels.len() > mask.max(*to)) else {
            return;
        };
        labels.swap(mask, to);
        self.change_masks(labels, |scar| Some(scar.clone()));
    }

    /// Takes all paint off a mask.
    pub fn clear_mask(&mut self, mask: usize) {
        let label = self.masks.labels.get(mask).filter(|label| !label.is_locked);
        if let Some(MaskLabel { name, .. }) = label.cloned() {
            let labels = self.masks.labels.clone();
            self.change_masks(labels, |scar| {
                (scar.mask() != Some(&name)).then(|| scar.clone())
            });
        }
    }

    pub fn remove_mask(&mut self, mask: usize) {
        if self
            .masks
            .labels
            .get(mask)
            .is_none_or(|label| label.is_locked)
        {
            return;
        }
        let mut labels = self.masks.labels.clone();
        let gone = labels.remove(mask);
        self.change_masks(labels, |scar| {
            (scar.mask() != Some(&gone.name)).then(|| scar.clone())
        });
    }

    /// Makes one step to undo of new masks and of what `keep` leaves of every scar.
    fn change_masks(&mut self, labels: Vec<MaskLabel>, keep: impl Fn(&Scar) -> Option<Scar>) {
        // The place of a stroke stays, because others are known by their number.
        let strokes = self.strokes.iter();
        let strokes = strokes
            .map(|stroke| stroke.iter().filter_map(&keep).collect())
            .collect();
        let labels = self.swap_labels(labels);
        let change = Change::Masks(labels, std::mem::replace(&mut self.strokes, strokes));
        self.did(change);
        self.repose();
    }

    /// Returns the masks that there were.
    pub(super) fn swap_labels(&mut self, labels: Vec<MaskLabel>) -> Vec<MaskLabel> {
        // What is new or different is what the artist wants to see.
        let old = std::mem::replace(&mut self.masks.labels, labels);
        let mut labels = self.masks.labels.iter();
        let new = labels.clone().position(|label| !old.contains(label));
        // Otherwise the one in hand stays in hand, wherever it is now.
        let in_hand = old.get(self.masks.picked).map(|label| &label.name);
        let in_hand = in_hand.and_then(|name| labels.position(|label| label.name == *name));
        if let Some(picked) = new.or(in_hand) {
            self.masks.picked = picked;
        }
        old
    }

    /// Takes the mask in hand that a stroke is on, if it is on one.
    pub(super) fn pick_mask_of(&mut self, stroke: &[Scar]) {
        let mask = stroke.first().and_then(Scar::mask);
        let mut labels = self.masks.labels.iter();
        if let Some(mask) = labels.position(|label| Some(&label.name) == mask) {
            self.masks.picked = mask;
        }
    }

    /// A name that no other mask has, also for those who do not tell capitals apart.
    pub(super) fn free_name(&self, wanted: &str, own: Option<usize>) -> Arc<str> {
        let is_free = |name: &str| {
            let taken = [MaskLabel::SOLID, Scar::VEINS];
            if taken.iter().any(|taken| name.eq_ignore_ascii_case(taken)) {
                return false;
            }
            // Those that scales wait for come with their first stroke.
            let mut worn = self.armature.hides().iter().flat_map(|hide| &hide.painted);
            if worn.any(|mask| mask.eq_ignore_ascii_case(name)) {
                return false;
            }
            let mut others = self.masks.labels.iter().enumerate();
            others.all(|(i, label)| {
                Some(i) == own || label.name.to_lowercase() != name.to_lowercase()
            })
        };
        let numbered = (2..).map(|i| format!("{wanted}_{i}"));
        let mut names = std::iter::once(wanted.to_owned()).chain(numbered);
        names.find(|name| is_free(name)).unwrap_or_default().into()
    }

    /// Brings the paint of the mask in hand up to date with the strokes.
    pub(super) fn follow_mask(&mut self) {
        if self.sculpting.is_some() || self.is_in_bones() {
            return;
        }
        let picked = self.picked_mask().filter(|_| self.masks.is_open);
        let Some(name) = picked.map(|picked| self.masks.labels[picked].name.clone()) else {
            self.masks.shown = None;
            return;
        };
        let rest = self.armature.compile().expect("the armature is valid");
        let shown = self.masks.shown.take();
        let mut mask = shown
            .filter(|mask| *mask.name() == name)
            .unwrap_or_else(|| Mask::new(name, &rest));
        mask.follow(&rest, &self.strokes);
        self.masks.shown = Some(mask);
    }

    /// Gets the mask that shows ready for a stroke on the skin or on these plates.
    pub(super) fn prepare_mask(&mut self, plates: [&Option<Arc<str>>; 2]) {
        let rest = self.armature.compile().expect("the armature is valid");
        let plates = plates.into_iter().flatten();
        let plates: Vec<_> = plates.filter_map(|name| rest.plate(name)).collect();
        if let Some(mask) = &mut self.masks.shown {
            mask.prepare(&rest, &self.strokes, &plates);
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::path::PathBuf;

    use flesh_creature::Document;
    use flesh_kernel::{Follow, mirrored};

    use super::*;

    /// A ball of clay with an arm on either side, seen from the front.
    pub(in super::super) fn beast(name: &str) -> (Studio, OrbitCamera, PathBuf) {
        let folder = std::env::temp_dir().join(format!("flesh-{name}-{}", std::process::id()));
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
        (studio, camera, path)
    }

    pub(in super::super) fn stroke(
        studio: &mut Studio,
        camera: &OrbitCamera,
        from: Vec3,
        to: Vec3,
        wipes: bool,
    ) {
        let [a, b] = [from, to].map(|p| camera.locate(p));
        let ray = |t: f32| camera.ray(a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
        assert!(studio.mask_press(camera, ray(0.0), wipes));
        for i in 1..=40 {
            studio.sculpt_drag(camera.eye(), ray(i as f32 / 40.0));
        }
        studio.sculpt_release();
    }

    /// How much paint shows at a place, looking from the front.
    fn paint(studio: &Studio, x: f32, y: f32) -> f32 {
        let flesh = studio.flesh();
        let hit = flesh.raycast(Vec3::new(x, y, 5.0), -Vec3::Z).unwrap();
        let plate = flesh.plate_at(hit).map(|there| {
            let mut plates = flesh.plates().iter();
            plates.position(|plate| plate.name == there.name).unwrap()
        });
        studio.shown_mask().unwrap().on(flesh).at(hit, plate)
    }

    #[test]
    fn paint_shows_on_both_sides_and_changes_no_shape() {
        let (mut studio, camera, path) = beast("mask-paint");
        let bare = studio.flesh().clone();
        let [from, to] = [0.03, 0.09].map(|x| Vec3::X * x);
        stroke(&mut studio, &camera, from, to, false);
        assert_eq!(&*studio.masks()[0].name, "mask");
        for x in [0.06, -0.06] {
            assert!(paint(&studio, x, 0.0) > 0.95, "{}", paint(&studio, x, 0.0));
        }
        let back = bare.raycast(Vec3::new(0.06, 0.0, -5.0), Vec3::Z).unwrap();
        let mask = studio.shown_mask().unwrap().on(studio.flesh());
        assert_eq!(mask.at(back, None), 0.0);
        // The nearest place counts for points in the air.
        let hit = bare.raycast(Vec3::new(0.06, 0.0, 5.0), -Vec3::Z).unwrap();
        assert!(mask.at(hit + Vec3::Z * 0.05, None) > 0.9);
        assert!(studio.flesh().coat().is_none());
        assert!(studio.scars().chunks().is_empty());

        // Half as strong, twice over the same place in one go, is still half.
        let brush = studio.mask_brush();
        studio.set_mask_brush(MaskBrush {
            strength: 0.5,
            ..brush
        });
        stroke(&mut studio, &camera, from, to, true);
        let half = paint(&studio, 0.06, 0.0);
        assert!((half - 0.5).abs() < 0.03, "{half}");
        studio.undo();
        assert!(paint(&studio, 0.06, 0.0) > 0.95);
        studio.redo();
        assert_eq!(paint(&studio, 0.06, 0.0), half);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn an_even_patch_of_paint_is_there_all_over() {
        let (mut studio, camera, path) = beast("mask-even");
        let hard = Tip {
            hardness: 100,
            stamp: Stamp::Square,
            ..Tip::default()
        };
        let brush = studio.mask_brush();
        let hard = MaskBrush {
            width: 0.09,
            tip: hard,
            ..brush
        };
        studio.set_mask_brush(hard);
        for y in [-0.03, -0.015, 0.0, 0.015, 0.03] {
            let [from, to] = [0.03, 0.09].map(|x| Vec3::new(x, y, 0.0));
            stroke(&mut studio, &camera, from, to, false);
        }
        let mask = studio.shown_mask().unwrap();
        let (spots, reach) = mask.spots(None);
        for i in 0..40 {
            let x = 0.04 + 0.001 * i as f32;
            assert!(paint(&studio, x, 0.0) > 0.99);
            let hit = studio.flesh().raycast(Vec3::new(x, 0.0, 5.0), -Vec3::Z);
            let hit = hit.unwrap();
            assert!(
                spots.iter().any(|spot| spot.distance(hit) < reach),
                "nothing at {x}"
            );
        }
        studio.set_mask_brush(MaskBrush {
            width: 0.2,
            ..brush
        });
        stroke(&mut studio, &camera, Vec3::X * 0.03, Vec3::X * 0.09, true);
        for i in 0..40 {
            let left = paint(&studio, 0.04 + 0.001 * i as f32, 0.0);
            assert!(left < 0.01, "{i}: {left}");
        }
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn stamps_are_the_same_on_both_sides_and_after_saving() {
        let (mut studio, camera, path) = beast("mask-stamps");
        let look = |studio: &Studio, side: f32| -> Vec<f32> {
            let mask = studio.shown_mask().unwrap().on(studio.flesh());
            let at = |i: usize| {
                let [x, y] = [
                    0.02 + 0.001 * (i % 80) as f32,
                    0.001 * (i / 80) as f32 - 0.025,
                ];
                let from = Vec3::new(side * x, y, 5.0);
                let hit = studio.flesh().raycast(from, -Vec3::Z);
                hit.map_or(0.0, |hit| mask.at(hit, None))
            };
            (0..80 * 50).map(at).collect()
        };
        let apart = |a: &[f32], b: &[f32]| {
            let all = a.iter().zip(b).map(|(a, b)| (a - b).abs());
            all.sum::<f32>() / a.len() as f32
        };
        let [from, to] = [0.035, 0.085].map(|x| Vec3::X * x);
        let mut soft = Vec::new();
        for (name, _, tip) in Tip::presets() {
            let brush = studio.mask_brush();
            studio.set_mask_brush(MaskBrush {
                width: 0.05,
                tip,
                ..brush
            });
            stroke(&mut studio, &camera, from, to, false);
            let left = look(&studio, 1.0);
            let sum = left.iter().sum::<f32>() / left.len() as f32;
            assert!((0.01..0.9).contains(&sum), "{name} covers {sum}");
            let off = apart(&left, &look(&studio, -1.0));
            assert!(off < 0.02 * sum, "{name} is {off} off on the other side");
            if soft.is_empty() {
                soft.clone_from(&left);
            } else {
                assert!(apart(&left, &soft) > 0.01, "{name} is like a soft one");
            }
            studio.save().unwrap();
            let mut again = Studio::open(Document::open(&path).unwrap()).unwrap();
            again.show_masks(true);
            let off = apart(&left, &look(&again, 1.0));
            assert!(off < 0.03 * sum, "{name} is {off} off after saving");
            studio.undo();
            studio.redo();
            assert_eq!(left, look(&studio, 1.0), "{name}");
            studio.undo();
        }
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn wiping_with_a_broad_brush_takes_fine_paint_off_whole() {
        let (mut studio, camera, path) = beast("mask-wipe");
        for width in [0.01, 0.1] {
            let brush = studio.mask_brush();
            studio.set_mask_brush(MaskBrush { width, ..brush });
            stroke(&mut studio, &camera, Vec3::X * 0.03, Vec3::X * 0.09, false);
        }
        let brush = studio.mask_brush();
        let brush = MaskBrush {
            width: 0.2,
            ..brush
        };
        studio.set_mask_brush(brush);
        stroke(&mut studio, &camera, Vec3::X * 0.03, Vec3::X * 0.09, true);
        // The end of the stroke is soft.
        for i in 0..45 {
            let left = paint(&studio, 0.03 + 0.001 * i as f32, 0.0);
            assert!(left < 0.01, "{i}: {left}");
        }
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn masks_with_a_look_stack_like_layers() {
        let (mut studio, camera, path) = beast("mask-layers");
        for name in ["grime", "moss", "gold"] {
            studio.add_mask();
            let last = studio.masks().len() - 1;
            assert!(studio.rename_mask(last, name));
        }
        let names = |studio: &Studio| -> Vec<String> {
            let masks = studio.masks().iter();
            masks.map(|mask| mask.name.to_string()).collect()
        };
        studio.pick_mask(0);
        studio.move_mask(0, true);
        assert_eq!(names(&studio), ["moss", "grime", "gold"]);
        assert_eq!(studio.picked_mask(), Some(1));
        studio.undo();
        assert_eq!(names(&studio), ["grime", "moss", "gold"]);
        assert_eq!(studio.picked_mask(), Some(0));
        // There is nothing above the top or below the bottom.
        studio.move_mask(2, true);
        studio.move_mask(0, false);
        assert_eq!(names(&studio), ["grime", "moss", "gold"]);

        // A drag of the slider is one step to undo.
        for strength in [0.8, 0.6, 0.35] {
            studio.set_mask_strength(0, strength);
        }
        studio.finish_release();
        assert_eq!(studio.masks()[0].strength, 35);
        studio.undo();
        assert_eq!(studio.masks()[0].strength, 100);
        studio.redo();

        studio.hide_mask(1, true);
        studio.pick_mask(0);
        stroke(&mut studio, &camera, Vec3::X * 0.03, Vec3::X * 0.09, false);
        studio.lock_mask(0, true);
        let locked = studio.masks().to_vec();
        let [x, y] = camera.locate(Vec3::X * 0.06);
        assert!(!studio.mask_press(&camera, camera.ray(x, y), true));
        studio.set_mask_strength(0, 1.0);
        studio.set_mask_finish(Some(Finish::SCAR));
        studio.clear_mask(0);
        studio.remove_mask(0);
        assert_eq!(studio.masks(), locked);
        assert!(paint(&studio, 0.06, 0.0) > 0.95);
        studio.save().unwrap();
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert_eq!(again.masks(), locked);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn the_first_cut_brings_layers_inside() {
        let (mut studio, camera, path) = beast("mask-inside");
        studio.add_mask();
        assert!(studio.rename_mask(0, "moss"));
        let dig = |studio: &mut Studio, digs: bool| {
            let [x, y] = camera.locate(Vec3::X * 0.06);
            assert!(studio.sculpt_press(&camera, camera.ray(x, y), false, digs));
            studio.sculpt_drag(camera.eye(), camera.ray(x + 0.02, y));
            studio.sculpt_release();
            studio.strokes.last().unwrap()[0].clone()
        };
        assert!(!dig(&mut studio, true).cuts());
        assert_eq!(studio.masks().len(), 1);

        let mut brushes = studio.brushes();
        brushes.cuts = true;
        studio.set_brushes(brushes);
        // It digs without Alt, and fills with it.
        let cut = dig(&mut studio, false);
        assert!(cut.cuts() && cut.brush().unwrap().1 < 0.0);
        let fill = dig(&mut studio, true);
        assert!(!fill.cuts() && fill.brush().unwrap().1 > 0.0);
        // A cut ends at the bones, and so does all that is done to the wound, unless told not to.
        assert!(cut.stops() && fill.stops());
        let clay = &studio.clay;
        assert_eq!(
            clay.is_behind(&studio.resting_shape(), &studio.strokes),
            Some(0)
        );
        brushes.breaks_bones = true;
        studio.set_brushes(brushes);
        assert!(!dig(&mut studio, false).stops());
        studio.undo();
        let names = |studio: &Studio| -> Vec<String> {
            let masks = studio.masks().iter();
            masks.map(|mask| mask.name.to_string()).collect()
        };
        assert_eq!(
            names(&studio),
            ["flesh", "muscle", "fat", "bone", "skin", "moss"]
        );
        assert_eq!(studio.picked_mask(), Some(5));

        // Another one goes right under the surface, and takes no paint.
        studio.add_inside();
        assert_eq!(names(&studio)[4..], ["skin", "layer", "moss"]);
        assert!(studio.picked_mask() == Some(5) && studio.is_mask_inside());
        studio.set_inside(5, Within::Bones);
        studio.set_inside(5, Within::Depth(0.01));
        studio.finish_release();
        let thick = Within::Depth(0.01 * studio.girth());
        assert_eq!(studio.masks()[5].inside, Some(thick));
        let [x, y] = camera.locate(Vec3::X * 0.06);
        assert!(!studio.mask_press(&camera, camera.ray(x, y), false));
        studio.save().unwrap();
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert_eq!(names(&again), names(&studio));
        assert_eq!(
            again
                .strokes
                .iter()
                .flatten()
                .filter(|scar| scar.cuts())
                .count(),
            2
        );
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn masks_are_saved_and_stay_apart() {
        let (mut studio, camera, path) = beast("mask-save");
        studio.show_masks(true);
        studio.add_mask();
        assert!(studio.rename_mask(0, " Mist leak! "));
        assert!(!studio.rename_mask(0, "?!"));
        stroke(&mut studio, &camera, Vec3::X * 0.03, Vec3::X * 0.09, false);
        studio.add_mask();
        // Capitals make no other file.
        assert!(studio.rename_mask(1, "mist_LEAK"));
        studio.export_mask(1, false);
        let names = |studio: &Studio| -> Vec<(String, bool)> {
            let masks = studio.masks().iter();
            masks.map(|m| (m.name.to_string(), m.exports)).collect()
        };
        let expected = [
            ("Mist_leak".to_owned(), true),
            ("mist_LEAK_2".to_owned(), false),
        ];
        assert_eq!(names(&studio), expected);
        assert_eq!(paint(&studio, 0.06, 0.0), 0.0);
        let up = Vec3::Y * 0.05;
        stroke(&mut studio, &camera, up, up + Vec3::X * 0.03, false);
        studio.save().unwrap();

        let mut again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert!(!again.is_unsaved());
        assert_eq!(names(&again), expected);
        assert!(again.shown_mask().is_none());
        for (picked, x, y) in [(0, 0.06, 0.0), (1, 0.02, 0.05), (1, 0.06, 0.0)] {
            for studio in [&mut studio, &mut again] {
                studio.show_masks(true);
                studio.pick_mask(picked);
            }
            let [a, b] = [&studio, &again].map(|studio| paint(studio, x, y));
            assert!((a - b).abs() < 0.02, "{a} {b}");
        }

        // Undo brings a whole mask back, with its paint and its name.
        studio.remove_mask(0);
        assert_eq!(names(&studio), expected[1..]);
        studio.undo();
        assert_eq!(names(&studio), expected);
        assert_eq!(studio.picked_mask(), Some(0));
        assert!(paint(&studio, 0.06, 0.0) > 0.95);
        studio.clear_mask(0);
        assert_eq!(paint(&studio, 0.06, 0.0), 0.0);
        assert!(studio.shown_mask().unwrap().is_blank());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn paint_goes_along_when_the_body_is_reshaped() {
        let (mut studio, camera, path) = beast("mask-reshape");
        let tip = |studio: &Studio| {
            let handles = studio.handles().iter().map(|handle| handle.position);
            handles.max_by(|a, b| a.x.total_cmp(&b.x)).unwrap()
        };
        let end = tip(&studio);
        let brush = studio.mask_brush();
        studio.set_mask_brush(MaskBrush {
            width: 0.05,
            ..brush
        });
        let on_skin = |p: Vec3| {
            let flesh = studio.flesh();
            flesh.raycast(p.with_z(5.0), -Vec3::Z).unwrap()
        };
        let [from, to] = [on_skin(end * 0.9), on_skin(end * 1.05)];
        stroke(&mut studio, &camera, from, to, false);
        assert!(paint(&studio, end.x, end.y) > 0.9);
        let handle = studio.handles().iter().position(|h| h.position == end);
        let [x, y] = camera.locate(end);
        studio.grab(
            handle.unwrap(),
            &camera,
            camera.ray(x, y),
            crate::Tool::Stretch,
        );
        studio.pull(camera.eye(), camera.ray(x + 0.1, y + 0.05), Follow::Limb);
        studio.drop_joint();
        let there = tip(&studio);
        assert!(there.distance(end) > 0.04);
        assert!(paint(&studio, there.x, there.y) > 0.9);
        let other = mirrored(there);
        assert!(paint(&studio, other.x, other.y) > 0.9);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn plates_are_painted_apart_from_the_skin() {
        let (mut studio, camera, path) = beast("mask-plates");
        let place = |i: usize| {
            let (sin, cos) = (i as f32 * 0.105).sin_cos();
            camera.locate(Vec3::new(0.07 + 0.035 * cos, 0.02 + 0.035 * sin, 0.12))
        };
        assert!(studio.plate_draw(&camera, place(0)));
        (1..60).for_each(|i| studio.plate_drag(&camera, place(i)));
        studio.plate_release();
        let [from, to] = [0.05, 0.09].map(|x| Vec3::new(x, 0.02, 0.12));
        stroke(&mut studio, &camera, from, to, false);
        for x in [0.07, -0.07] {
            assert!(paint(&studio, x, 0.02) > 0.9, "{}", paint(&studio, x, 0.02));
        }
        let mask = studio.shown_mask().unwrap().on(studio.flesh());
        assert!(mask.skin().is_none());
        assert_eq!(mask.plates().count(), 2);
        assert!(studio.flesh().shells().iter().all(Option::is_none));
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_mask_keeps_its_look_and_one_drag_is_one_step_to_undo() {
        let (mut studio, _, path) = beast("finish");
        studio.add_mask();
        let looks = |studio: &Studio| studio.masks()[0].finish;
        for shine in [10, 40, 70] {
            let look = Finish {
                shine,
                ..Finish::SCAR
            };
            studio.set_mask_finish(Some(look));
        }
        studio.finish_release();
        let pale = Finish::SCAR.with_light(Vec3::new(0.5, 0.3, 0.2));
        studio.set_mask_finish(Some(pale));
        studio.finish_release();
        assert_eq!(pale.with_light(pale.light()), pale);
        studio.save().unwrap();
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert_eq!(looks(&again), Some(pale));
        studio.undo();
        assert_eq!(looks(&studio).map(|look| look.shine), Some(70));
        studio.undo();
        assert_eq!(looks(&studio), None);
        studio.redo();
        assert_eq!(looks(&studio).map(|look| look.shine), Some(70));
        // What makes clay solid is no color.
        studio.pick_solid();
        studio.set_mask_finish(Some(pale));
        assert!(studio.masks().iter().all(|mask| mask.finish != Some(pale)));
    }
}
