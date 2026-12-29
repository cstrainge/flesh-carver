//! Veins that grow over the creature at the push of a button, and are strokes like any other
//! after that.

use std::{collections::HashSet, ops::Range, sync::Arc};

use flesh_creature::MaskLabel;
use flesh_kernel::{Brush, Clay, JointId, Scar, Side, Vec3, Veins};

use super::{Change, Studio, hide::limb_of};
use crate::OrbitCamera;

/// How far a pull at a vein reaches, relative to how wide it is, and to how far it goes.
const REACH: [f32; 2] = [12.0, 2.0];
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
        strokes.any(|stroke| is_vein(stroke) && is_on(stroke, limbs.as_ref()))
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
    /// them where they are. Anything else grows them anew.
    /// [`veins_release`](Self::veins_release) makes that one step to undo.
    pub fn tune_veins(&mut self, look: Veins) {
        let old = std::mem::replace(&mut self.veins.look, look);
        if !self.has_veins() {
            return;
        }
        if (old.seed, old.count) != (look.seed, look.count) {
            self.regrow();
            return;
        }
        let limbs = self.vein_limbs();
        let mut strokes = self.strokes.clone();
        let mine = strokes.iter_mut();
        for stroke in mine.filter(|s| is_vein(s) && is_on(s, limbs.as_ref())) {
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
                    clay.resized(&wide, width)
                };
                *scar = clay.measured(&wide.with_brush(Brush::Vein, height));
            }
        }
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
            if is_vein(stroke) && is_on(stroke, limbs.as_ref()) {
                stroke.clear();
            }
        }
        self.set_veins(strokes);
        self.veins_release();
        true
    }

    fn regrow(&mut self) -> bool {
        let limbs = self.vein_limbs();
        // They lie on what is sculpted, but not on the old ones.
        let mut strokes = self.strokes.clone();
        for stroke in &mut strokes {
            if is_vein(stroke) && is_on(stroke, limbs.as_ref()) {
                stroke.clear();
            }
        }
        let body = self.armature.compile().expect("the armature is valid");
        self.ready_clay();
        let mut body = body;
        body.set_clay(Some(self.clay.clone()));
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
        let grown = look.grow(&body, &self.clay, is_side, is_wanted);
        if grown.is_empty() {
            return false;
        }
        // The places of the old ones are free. No other may change, because undo goes by the
        // number of strokes.
        let mut free: Vec<usize> = (0..strokes.len()).filter(|i| strokes[*i].is_empty()).collect();
        free.reverse();
        for mut stroke in grown {
            let twins = self.twin_scars(&stroke);
            stroke.extend(twins);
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
        let labels = self.vein_labels();
        let old = self.swap_labels(labels);
        let old = (old, std::mem::replace(&mut self.strokes, strokes));
        self.veins.before.get_or_insert(old);
        self.repose();
    }

    /// The masks with the one for veins, which other programs color them by.
    pub(super) fn vein_labels(&self) -> Vec<MaskLabel> {
        let mut labels = self.masks().to_vec();
        if !labels.iter().any(|label| *label.name == *Scar::VEINS) {
            labels.push(MaskLabel {
                name: Scar::VEINS.into(),
                exports: true,
            });
        }
        labels
    }

    /// Ends a change to veins, which is one step to undo.
    pub fn veins_release(&mut self) {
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
        self.sculpt_with(Scar::sculpting(Brush::Vein, width, look.height), camera, ray)
    }

    /// Bends the veins around a place on the mold of some clay to another one. All that are
    /// near come along, and so what comes out of a vein stays on it.
    pub(super) fn bend_veins(&mut self, clay: &Clay, width: f32, from: Vec3, to: Vec3) {
        let old = match &self.veins.before {
            Some((_, strokes)) => strokes.clone(),
            None => self.strokes.clone(),
        };
        let way = to - from;
        let reach = (REACH[0] * width).max(REACH[1] * way.length());
        let mut strokes = old.clone();
        for stroke in strokes.iter_mut().filter(|stroke| is_vein(stroke)) {
            let away = |scars: &[Scar]| {
                let points = scars.iter().flat_map(|scar| clay.course(scar));
                points.map(|q| q.distance(from)).fold(f32::INFINITY, f32::min)
            };
            let halves = self.halves(stroke);
            let nearest = halves.into_iter().map(|half| (away(&stroke[half.clone()]), half));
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
                if !is_vein(stroke) {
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
        let most = anchors.iter().max_by(|a, b| a.weight.total_cmp(&b.weight))?;
        Some(limbs.contains(limb_of(&most.bone)))
    });
    let (here, all) = holders.fold((0, 0), |(here, all), is| (here + usize::from(is), all + 1));
    2 * here > all
}
