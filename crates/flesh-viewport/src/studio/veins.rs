//! Veins that grow over the creature at the push of a button, and are strokes like any other
//! after that.

use std::{collections::HashSet, ops::Range, sync::Arc};

use flesh_creature::MaskLabel;
use flesh_kernel::{Brush, Clay, Finish, Ground, JointId, Scar, Side, Vec3, Veins};

use rayon::prelude::*;

use super::{Change, Studio, hide::limb_of};
use crate::OrbitCamera;

/// How far a pull at a vein reaches, relative to how wide it is, and to how far it goes.
const REACH: [f32; 2] = [12.0, 2.0];
/// What skin over a vein looks like: bluer than the rest, and smoother.
const BLOOD: Finish = Finish {
    color: [0x4c, 0x4f, 0x78],
    shine: 50,
    pores: 60,
    ..Finish::SCAR
};
/// How near another vein begins for it to come out of this one, relative to its width.
const NEAR: f32 = 1.3;

/// What the Vein tool is set to.
pub(super) struct VeinHand {
    look: Veins,
    /// The limb that they grow on, with all beyond it. The whole creature if there is none.
    limb: Option<Arc<str>>,
    /// Whether only veins can be picked, and no other strokes.
    pub is_open: bool,
    /// What there was before the change that is being made.
    before: Option<(Vec<MaskLabel>, Vec<Vec<Scar>>)>,
    /// The skin that they grew on last, and whether that was only one side of it.
    ground: Option<(bool, Ground)>,
    /// Whether they have to grow anew once the hand lets go. It takes too long for each step of
    /// a drag.
    is_due: bool,
    /// Whether their points are as far apart as they were before they got thicker or thinner.
    is_rough: bool,
}

impl Default for VeinHand {
    fn default() -> Self {
        Self {
            look: Veins {
                seed: 1,
                count: 240,
                width: 0.0032,
                height: 0.5,
            },
            limb: None,
            is_open: false,
            before: None,
            ground: None,
            is_due: false,
            is_rough: false,
        }
    }
}

/// Whether this is a vein, or was one on both sides.
pub(super) fn is_vein(stroke: &[Scar]) -> bool {
    let is_vein = |scar: &Scar| scar.is_vein_on(Scar::VEINS);
    !stroke.is_empty() && stroke.iter().all(is_vein)
}

impl Studio {
    /// How many tips a network can have, how thick veins can be and how far they stand out.
    pub const VEIN_COUNTS: [f32; 2] = [20.0, 800.0];
    pub const VEIN_WIDTHS: [f32; 2] = [0.002, 0.012];
    pub const VEIN_SEEDS: [f32; 2] = [1.0, 999.0];

    /// What the next veins are like, and those that are there.
    pub fn vein_look(&self) -> Veins {
        self.veins.look
    }

    /// Lets only veins be picked, or all strokes again.
    pub fn show_veins(&mut self, shows: bool) {
        self.veins.is_open = shows;
    }

    /// Picks the limb under a ray for veins to grow on, or all of the creature again if there
    /// is nothing or it was picked before.
    pub fn vein_limb_press(&mut self, origin: Vec3, ray: Vec3) {
        let limb = self.flesh.raycast(origin, ray).and_then(|hit| {
            let weights = self.flesh.weights(hit, 0.0);
            let (part, _) = weights.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
            Some(Arc::from(limb_of(&part.name)))
        });
        let is_again = limb == self.veins.limb;
        self.veins.limb = limb.filter(|_| !is_again);
    }

    /// Lets them grow on all of the creature again.
    pub fn vein_everywhere(&mut self) {
        self.veins.limb = None;
    }

    /// The limb that they grow on, if it is not all of the creature.
    pub fn vein_limb(&self) -> Option<&str> {
        self.veins.limb.as_deref()
    }

    /// Whether there are any where they would grow.
    pub fn has_veins(&self) -> bool {
        let limbs = self.vein_limbs();
        let mut strokes = self.strokes.iter();
        !self.is_in_bones() && strokes.any(|stroke| self.is_own_vein(stroke, limbs.as_ref()))
    }

    /// Whether this is a vein on one of these limbs, and on the edit layer in hand. What is on
    /// others stays as it is.
    fn is_own_vein(&self, stroke: &[Scar], limbs: Option<&HashSet<Arc<str>>>) -> bool {
        is_vein(stroke)
            && stroke[0].slider() == self.layer_for_strokes().as_ref()
            && is_on(stroke, limbs)
    }

    /// The limb that was picked, the one on the other side, and all that come out of them.
    fn vein_limbs(&self) -> Option<HashSet<Arc<str>>> {
        let picked = self.veins.limb.as_ref()?;
        let limb = |joint: JointId| limb_of(self.armature.name(joint));
        let joints = self.armature.joints(&self.pose).into_iter();
        let joints: Vec<_> = joints.map(|(joint, _)| joint).collect();
        let own = joints.iter().find(|joint| limb(**joint) == &**picked);
        let twin = own.and_then(|joint| self.other(self.armature.name(*joint)));
        let twin = twin.as_deref().map(limb_of);
        let is_picked = |name: &str| name == &**picked || Some(name) == twin;
        let mut limbs: HashSet<Arc<str>> = [Some(&**picked), twin]
            .into_iter()
            .flatten()
            .map(Arc::from)
            .collect();
        for joint in joints {
            let mut above = std::iter::successors(Some(joint), |at| self.armature.parent_of(*at));
            if above.any(|at| is_picked(limb(at))) {
                limbs.insert(limb(joint).into());
            }
        }
        Some(limbs)
    }

    /// Grows a network of veins in the place of the ones that are there. Returns false if there
    /// is no skin for it.
    pub fn grow_veins(&mut self) -> bool {
        self.veins.is_due = false;
        self.veins_release();
        let has_grown = self.regrow();
        self.veins_release();
        has_grown
    }

    /// The same with another pattern.
    pub fn grow_other_veins(&mut self) -> bool {
        let last = Self::VEIN_SEEDS[1] as u32;
        self.veins.look.seed = self.veins.look.seed % last + 1;
        self.grow_veins()
    }

    /// Makes the veins that are there like this, and the next ones. Thickness and height leave
    /// them where they are. Anything else grows them anew,
    /// once the hand lets go. [`veins_release`](Self::veins_release) makes that one step to undo.
    pub fn tune_veins(&mut self, look: Veins) {
        let old = std::mem::replace(&mut self.veins.look, look);
        if !self.has_veins() {
            return;
        }
        if (old.seed, old.count) != (look.seed, look.count) {
            self.veins.is_due = true;
        }
        if (old.width, old.height) == (look.width, look.height) {
            return;
        }
        let limbs = self.vein_limbs();
        let mut strokes = self.strokes.clone();
        for stroke in &mut strokes {
            if !self.is_own_vein(stroke, limbs.as_ref()) {
                continue;
            }
            for scar in stroke.iter_mut() {
                let plate = self.plate_of(scar);
                let clay = self.ground(None, plate.as_deref());
                let wide = clay.fitted(scar).into_owned();
                let own = wide.brush().map_or(0.0, |(_, height)| height);
                // Those that lie deeper stay deeper.
                let height = match old.height {
                    0.0 => look.height,
                    height => (own * look.height / height).clamp(-1.0, 1.0),
                };
                let width = wide.width() * look.width / old.width;
                let wide = if look.width == old.width {
                    wide
                } else {
                    wide.with_width(width)
                };
                *scar = clay.measured(&wide.with_brush(Brush::Vein, height));
            }
        }
        self.veins.is_rough |= look.width != old.width;
        self.set_veins(strokes);
    }

    /// Spaces the points of the veins out as is right for how thick those are now.
    fn respace(&mut self) {
        let limbs = self.vein_limbs();
        let mut strokes = self.strokes.clone();
        let own = |stroke: &&mut Vec<Scar>| self.is_own_vein(stroke, limbs.as_ref());
        let own = strokes.iter_mut().filter(own).flatten().map(|scar| {
            let plate = self.plate_of(scar);
            (self.ground(None, plate.as_deref()), scar)
        });
        let own: Vec<(&Clay, &mut Scar)> = own.collect();
        own.into_par_iter().for_each(|(clay, scar)| {
            let wide = clay.fitted(scar);
            let spaced = clay.measured(&clay.resized(&wide, wide.width()));
            *scar = spaced;
        });
        self.set_veins(strokes);
    }

    /// Takes all of them off where they would grow. Returns false if there are none.
    pub fn clear_veins(&mut self) -> bool {
        if !self.has_veins() {
            return false;
        }
        self.veins_release();
        let limbs = self.vein_limbs();
        let mut strokes = self.strokes.clone();
        for stroke in &mut strokes {
            if self.is_own_vein(stroke, limbs.as_ref()) {
                stroke.clear();
            }
        }
        self.set_veins(strokes);
        self.veins_release();
        true
    }

    fn regrow(&mut self) -> bool {
        // They need skin.
        if self.is_in_bones() {
            return false;
        }
        let limbs = self.vein_limbs();
        let mut strokes = self.strokes.clone();
        for stroke in &mut strokes {
            if self.is_own_vein(stroke, limbs.as_ref()) {
                stroke.clear();
            }
        }
        // They go on clay that fits the body as it is now. What is being made already does.
        if self.remake.is_none() {
            self.ready_clay();
        }
        // Without the clay, or they would run differently each time because of the old ones.
        let body = self.armature.compile().expect("the armature is valid");
        let clay = Clay::new(body.clone());
        let body = body.with_shortcuts();
        let middle = self.armature.middle();
        let is_side = |part: &str, at: Vec3| {
            if !self.mirror {
                return true;
            }
            let bone = part.split('/').next().unwrap_or(part);
            match (Side::of(bone), self.armature.twin(bone)) {
                (Some(Side::Right), Some(_)) => false,
                (None, Some(_)) => at.x >= middle,
                _ => true,
            }
        };
        let is_wanted = |part: &str, _: Vec3| {
            let limbs = limbs.as_ref();
            limbs.is_none_or(|limbs| limbs.contains(limb_of(part)))
        };
        // Fat hides them.
        let fat = self.armature.fat();
        let look = Veins {
            height: self.veins.look.height * (1.0 - 0.7 * fat.max(0.0)),
            ..self.veins.look
        };
        let known = self.veins.ground.take();
        let known = known.filter(|(half, ground)| *half == self.mirror && ground.fits(&body));
        let known = known.unwrap_or_else(|| (self.mirror, Ground::cover(&body, is_side)));
        let grown = look.grow(&body, &known.1, &clay, is_wanted);
        self.veins.ground = Some(known);
        if grown.is_empty() {
            return false;
        }
        // The places of the old ones are free. No other may change, because undo goes by the
        // number of strokes.
        let mut free: Vec<usize> = (0..strokes.len())
            .filter(|i| strokes[*i].is_empty())
            .collect();
        free.reverse();
        for mut stroke in grown {
            let twins = self.twin_scars(&stroke);
            stroke.extend(twins);
            self.onto_layer(&mut stroke);
            match free.pop() {
                Some(i) => strokes[i] = stroke,
                None => strokes.push(stroke),
            }
        }
        self.set_veins(strokes);
        true
    }

    /// Puts these in the place of all strokes, and remembers what there was.
    fn set_veins(&mut self, strokes: Vec<Vec<Scar>>) {
        // Whoever took the mask off wants veins without a color.
        let labels = match self.strokes.iter().any(|stroke| is_vein(stroke)) {
            true => self.masks().to_vec(),
            false => self.vein_labels(),
        };
        let old = self.swap_labels(labels);
        let old = (old, std::mem::replace(&mut self.strokes, strokes));
        self.dose_strokes();
        self.veins.before.get_or_insert(old);
        self.repose();
    }

    /// The masks with the one for veins, which other programs color them by.
    pub(super) fn vein_labels(&self) -> Vec<MaskLabel> {
        let mut labels = self.masks().to_vec();
        if !labels.iter().any(|label| *label.name == *Scar::VEINS) {
            labels.push(MaskLabel {
                finish: Some(BLOOD),
                strength: 45,
                ..MaskLabel::new(Scar::VEINS)
            });
        }
        labels
    }

    /// Ends a change to veins, which is one step to undo.
    pub fn veins_release(&mut self) {
        if std::mem::take(&mut self.veins.is_due) {
            self.veins.is_rough = false;
            self.regrow();
        } else if std::mem::take(&mut self.veins.is_rough) {
            self.respace();
        }
        let Some((labels, strokes)) = self.veins.before.take() else {
            return;
        };
        if strokes != self.strokes {
            let change = Change::Masks(labels, strokes);
            self.changes.push((self.strokes.len(), change));
            self.undone.clear();
        }
    }

    /// Starts to draw a vein by hand. Go on as with [sculpting](Self::sculpt_drag). Returns
    /// false if the ray misses.
    pub fn vein_press(&mut self, camera: &OrbitCamera, ray: Vec3) -> bool {
        self.drop_stroke();
        let look = self.veins.look;
        // As thick as one that a few others have joined.
        let width = 1.5 * look.width * self.size;
        self.sculpt_with(
            Scar::sculpting(Brush::Vein, width, look.height),
            camera,
            ray,
        )
    }

    /// Bends the veins around a place on the mold of some clay to another one. All that are
    /// near come along, and so what comes out of a vein stays on it.
    pub(super) fn bend_veins(&mut self, clay: &Clay, picked: &Scar, from: Vec3, to: Vec3) {
        let width = clay.fitted(picked).width();
        let old = match &self.veins.before {
            Some((_, strokes)) => strokes.clone(),
            None => self.strokes.clone(),
        };
        let way = to - from;
        let reach = (REACH[0] * width).max(REACH[1] * way.length());
        let mut strokes = old.clone();
        for stroke in strokes
            .iter_mut()
            .filter(|stroke| is_vein(stroke) && stroke[0].slider() == picked.slider())
        {
            let away = |scars: &[Scar]| {
                let points = scars.iter().flat_map(|scar| clay.course(scar));
                points
                    .map(|q| q.distance(from))
                    .fold(f32::INFINITY, f32::min)
            };
            let halves = self.halves(stroke);
            let nearest = halves
                .into_iter()
                .map(|half| (away(&stroke[half.clone()]), half));
            let Some((away, half)) = nearest.min_by(|a, b| a.0.total_cmp(&b.0)) else {
                continue;
            };
            if away >= reach || stroke.iter().any(|scar| self.plate_of(scar).is_some()) {
                continue;
            }
            let bent = stroke[half.clone()].iter().map(|scar| {
                let fitted = clay.fitted(scar).into_owned();
                let mut last: Option<Vec3> = None;
                let mut widest = 0.0f32;
                let points = clay.course(&fitted).into_iter().map(|q| {
                    let far = (q.distance(from) / reach).min(1.0);
                    let share = (1.0 - far * far).powi(2);
                    let q = if share > 0.0 {
                        clay.surface(q + way * share, width).0
                    } else {
                        q
                    };
                    widest = widest.max(last.map_or(0.0, |last| last.distance(q)));
                    last = Some(q);
                    clay.bind(q)
                });
                let points = points.collect();
                let bent = fitted.with_points(points);
                // Where it was pulled apart it needs more points.
                let is_apart = widest > fitted.width();
                let bent = match is_apart {
                    true => clay.resized(&bent, fitted.width()),
                    false => bent,
                };
                clay.measured(&bent)
            });
            let bent: Vec<_> = bent.collect();
            let is_both = half.len() < stroke.len();
            if is_both && self.mirror {
                let twins = self.twin_scars(&bent);
                *stroke = if half.start == 0 {
                    bent.into_iter().chain(twins).collect()
                } else {
                    twins.into_iter().chain(bent).collect()
                };
            } else {
                stroke.splice(half, bent);
            }
        }
        self.set_veins(strokes);
    }

    /// Takes a vein off, with those that come out of it. With the mirror off, those on the other
    /// side stay.
    pub(super) fn delete_vein(&mut self, index: usize, side: Range<usize>) {
        self.veins_release();
        let layer = self.strokes[index][0].slider().cloned();
        let mut gone = vec![(index, side)];
        let mut done = 0;
        while let Some((index, side)) = gone.get(done).cloned() {
            done += 1;
            let scars = &self.strokes[index][side];
            let Some(first) = scars.first() else {
                continue;
            };
            let width = first.width();
            let points = scars.iter().flat_map(|scar| self.clay.course(scar));
            // What begins where this one does comes out of the same one.
            let points: Vec<_> = points.skip(6).collect();
            for (i, stroke) in self.strokes.iter().enumerate() {
                if !is_vein(stroke) || stroke[0].slider() != layer.as_ref() {
                    continue;
                }
                for half in self.halves(stroke) {
                    if gone.contains(&(i, half.clone())) {
                        continue;
                    }
                    let begin = self.clay.course(&stroke[half.start]);
                    let Some(begin) = begin.first() else {
                        continue;
                    };
                    if points.iter().any(|q| q.distance(*begin) < NEAR * width) {
                        gone.push((i, half));
                    }
                }
            }
        }
        let mut strokes = self.strokes.clone();
        // From the back, so that the places before that stay.
        gone.sort_by_key(|(i, half)| (*i, std::cmp::Reverse(half.start)));
        for (i, half) in gone {
            if self.mirror {
                strokes[i].clear();
            } else {
                strokes[i].drain(half);
            }
        }
        self.set_veins(strokes);
        self.veins_release();
    }
}

/// Whether a stroke is on one of these limbs, or there are none to go by.
fn is_on(stroke: &[Scar], limbs: Option<&HashSet<Arc<str>>>) -> bool {
    let Some(limbs) = limbs else {
        return true;
    };
    let points = stroke.iter().flat_map(Scar::points);
    let holders = points.filter_map(|anchors| {
        let most = anchors
            .iter()
            .max_by(|a, b| a.weight.total_cmp(&b.weight))?;
        Some(limbs.contains(limb_of(&most.bone)))
    });
    let (here, all) = holders.fold((0, 0), |(here, all), is| (here + usize::from(is), all + 1));
    2 * here > all
}

#[cfg(test)]
mod tests {
    use flesh_creature::Document;

    use super::*;
    use crate::{
        clawed_arm,
        studio::sculpt::tests::{beast, gap},
    };

    /// Few, thick ones, which are quick to grow and easy to hit.
    const LOOK: Veins = Veins {
        seed: 1,
        count: 24,
        width: 0.01,
        height: 0.8,
    };

    fn veined(name: &str) -> (Studio, OrbitCamera, std::path::PathBuf) {
        let (mut studio, camera, path) = beast(name);
        studio.tune_veins(LOOK);
        assert!(!studio.has_veins());
        assert!(studio.grow_veins());
        assert!(studio.has_veins());
        (studio, camera, path)
    }

    fn count(studio: &Studio) -> usize {
        studio
            .strokes
            .iter()
            .filter(|stroke| is_vein(stroke))
            .count()
    }

    /// A vein that faces the camera near its middle, and that place on it.
    fn in_front(studio: &Studio, camera: &OrbitCamera) -> Vec<(usize, Vec3)> {
        let all = (0..studio.strokes.len()).filter(|i| is_vein(&studio.strokes[*i]));
        all.filter_map(|i| {
            let line = studio.stroke_lines(Some(i)).into_iter().next()?;
            let p = line[line.len() / 2];
            let [x, y] = camera.locate(p);
            let ray = camera.ray(x, y);
            (studio.strokes_under(camera, ray).first() == Some(&i)).then_some((i, ray))
        })
        .collect()
    }

    #[test]
    fn a_seed_always_grows_the_same_veins() {
        let (mut studio, _, path) = veined("vein-seeds");
        let first = studio.strokes.clone();
        assert!(studio.grow_veins());
        assert!(studio.strokes == first);
        assert!(studio.grow_other_veins());
        assert!(studio.strokes != first);
        assert_eq!(studio.vein_look().seed, 2);
        studio.tune_veins(LOOK);
        studio.veins_release();
        let now: Vec<_> = studio.strokes.iter().filter(|s| !s.is_empty()).collect();
        assert!(now == first.iter().collect::<Vec<_>>());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn they_stand_out_on_both_sides_and_come_undone_in_one_step() {
        let (mut studio, _, path) = beast("vein-undo");
        let bare = studio.flesh().clone();
        studio.tune_veins(LOOK);
        assert!(studio.grow_veins());
        let veined = studio.flesh().clone();
        for stroke in studio.strokes.iter().filter(|stroke| is_vein(stroke)) {
            assert_eq!(studio.halves(stroke).len(), 2);
        }
        let clay = veined.coat().unwrap().clay();
        assert!(
            clay.high() > 0.3 * LOOK.width * studio.size,
            "{}",
            clay.high()
        );
        assert!(studio.masks().iter().any(|mask| *mask.name == *Scar::VEINS));
        studio.undo();
        assert!(!studio.has_veins());
        assert!(studio.masks().is_empty());
        let off = gap(studio.flesh(), &bare);
        assert!(off < 1e-4, "{off}");
        studio.redo();
        assert!(studio.has_veins());
        let off = gap(studio.flesh(), &veined);
        assert!(off < 1e-4, "{off}");
        // The file has them too.
        studio.save().unwrap();
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert_eq!(count(&again), count(&studio));
        assert!(gap(again.flesh(), &veined) < 1e-3);
        // They are strokes like others, and go in one step as well.
        assert!(studio.clear_veins());
        assert!(!studio.clear_veins());
        let off = gap(studio.flesh(), &bare);
        assert!(off < 1e-4, "{off}");
        studio.undo();
        let off = gap(studio.flesh(), &veined);
        assert!(off < 1e-4, "{off}");
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn sliders_change_those_that_are_there() {
        let (mut studio, _, path) = veined("vein-sliders");
        let lines = |studio: &Studio| -> usize { studio.strokes.iter().map(Vec::len).sum() };
        let (old, pieces) = (studio.strokes.clone(), lines(&studio));
        let high = |studio: &Studio| studio.flesh().coat().unwrap().clay().high();
        let was = high(&studio);
        // A drag has many steps and is one to undo.
        for height in [0.7, 0.5, 0.4] {
            studio.tune_veins(Veins { height, ..LOOK });
        }
        studio.veins_release();
        assert_eq!(lines(&studio), pieces);
        assert!(high(&studio) < 0.7 * was);
        studio.undo();
        assert!(studio.strokes == old);
        // Down to nothing and back up.
        studio.tune_veins(Veins {
            height: 0.0,
            ..LOOK
        });
        studio.tune_veins(Veins {
            height: -0.8,
            ..LOOK
        });
        studio.veins_release();
        assert!(studio.flesh().coat().unwrap().clay().depth() > 0.0);
        assert!(high(&studio) < 0.1 * was);
        // More of them.
        let few = count(&studio);
        studio.tune_veins(Veins {
            count: 60,
            height: -0.8,
            ..LOOK
        });
        studio.veins_release();
        assert!(count(&studio) > few, "{} {few}", count(&studio));
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_vein_is_bent_deleted_and_drawn_by_hand() {
        let (mut studio, camera, path) = veined("vein-hand");
        studio.show_veins(true);
        let old = studio.strokes.clone();
        let (index, ray) = in_front(&studio, &camera)[0];
        assert!(studio.pick_stroke(&camera, ray));
        assert!(studio.stroke_press(&camera, ray));
        let hit = studio.flesh().raycast(camera.eye(), ray).unwrap();
        let [x, y] = camera.locate(hit - Vec3::Y * 0.02 * hit.y.signum());
        let to = camera.ray(x, y);
        studio.stroke_drag(&camera, to);
        studio.stroke_release();
        assert!(studio.strokes[index] != old[index]);
        let line = studio.stroke_lines(Some(index)).concat();
        let there = studio.flesh().raycast(camera.eye(), to).unwrap();
        let near = line
            .iter()
            .map(|p| p.distance(there))
            .fold(f32::INFINITY, f32::min);
        assert!(near < 0.01, "{near}");
        // Both sides went along.
        assert_eq!(studio.halves(&studio.strokes[index]).len(), 2);
        studio.undo();
        assert!(studio.strokes == old);

        studio.drop_stroke();
        assert!(studio.pick_stroke(&camera, ray));
        let many = count(&studio);
        assert!(studio.stroke_delete());
        assert!(count(&studio) < many);
        assert!(studio.strokes[index].is_empty());
        studio.undo();
        assert!(studio.strokes == old);

        let [a, b] = [Vec3::ZERO, Vec3::X * 0.08].map(|p| camera.locate(p));
        assert!(studio.vein_press(&camera, camera.ray(a[0], a[1])));
        for i in 1..=20 {
            let t = i as f32 / 20.0;
            let ray = camera.ray(a[0] + (b[0] - a[0]) * t, a[1]);
            studio.sculpt_drag(camera.eye(), ray);
        }
        studio.sculpt_release();
        assert_eq!(count(&studio), many + 1);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn they_grow_on_one_limb_and_never_on_claws() {
        let mut studio = Studio::new(clawed_arm());
        studio.veins.look.count = 60;
        assert!(studio.grow_veins());
        let on = |studio: &Studio, i: usize| -> Vec<String> {
            let points = studio.strokes[i].iter().flat_map(Scar::points);
            let most = points
                .filter_map(|anchors| anchors.iter().max_by(|a, b| a.weight.total_cmp(&b.weight)));
            most.map(|anchor| anchor.bone.to_string()).collect()
        };
        for i in 0..studio.strokes.len() {
            for bone in on(&studio, i) {
                assert!(!bone.contains("claw"), "{bone}");
            }
        }
        let all = count(&studio);
        // Those on the finger make way for others, and the rest stay.
        let part = studio
            .flesh()
            .parts()
            .iter()
            .find(|part| part.name.contains("index"));
        let limb: Arc<str> = limb_of(&part.expect("it has one").name).into();
        studio.veins.limb = Some(limb);
        let limbs = studio.vein_limbs().unwrap();
        let elsewhere = |studio: &Studio| -> Vec<Vec<Scar>> {
            let strokes = studio.strokes.iter().filter(|s| !s.is_empty());
            strokes
                .filter(|s| !is_on(s, Some(&limbs)))
                .cloned()
                .collect()
        };
        let old = elsewhere(&studio);
        assert!(!old.is_empty() && old.len() < all);
        assert!(studio.grow_other_veins());
        for stroke in old {
            assert!(studio.strokes.contains(&stroke));
        }
        assert!(studio.clear_veins());
        assert!(!studio.has_veins());
        studio.vein_everywhere();
        assert!(studio.has_veins());
    }

    #[test]
    fn those_on_an_edit_layer_leave_the_others_alone() {
        let (mut studio, _, path) = veined("vein-layers");
        assert_eq!(studio.masks()[0].finish, Some(BLOOD));
        let plain = studio.strokes.clone();
        assert!(studio.add_layer());
        assert!(!studio.has_veins());
        assert!(studio.grow_other_veins());
        assert!(studio.strokes.starts_with(&plain) && studio.strokes.len() > plain.len());
        assert!(studio.clear_veins());
        assert!(studio.strokes.starts_with(&plain));
        assert_eq!(count(&studio), plain.len());
        assert!(studio.pick_layer(None));
        assert!(studio.has_veins());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
