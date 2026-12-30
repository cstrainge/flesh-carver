use std::{
    collections::HashMap,
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use flesh_kernel::{Brush, Clay, Coat, Field, Gash, Here, Scar, Vec3};
use rayon::prelude::*;

use super::mirror::{do_halves_meet, in_turns};
use super::{
    Studio, limbs::LimbGrab, links::Follower, muscle_groups::MusclesGrab, old_strokes::brush_of,
    straps::StrapGrab, surveys::fill_in, webs::WebGrab,
};
use crate::{Deed, OrbitCamera, larder::Shelf};

/// The puckered skin around a scar reaches this much further than the scar.
pub(super) const WOUND: f32 = 5.0;

/// The brushes, and how wide and how strong each of them is.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Brushes {
    pub picked: Brush,
    /// Relative to the size of the whole creature.
    widths: [f32; 11],
    strengths: [f32; 11],
    /// Whether a pen that presses less makes them narrower too.
    pub tapers: bool,
    /// Whether they cut the skin open, those that [can](Self::can_cut).
    pub cuts: bool,
    #[serde(default)]
    pub gash: Gash,
    /// Whether those cuts go through bones too, instead of ending there.
    #[serde(default)]
    pub breaks_bones: bool,
    /// The widths of those that came later, or older recordings could not be read.
    #[serde(default = "grips")]
    grips: [f32; 3],
}

fn grips() -> [f32; 3] {
    [0.12; 3]
}

impl Brushes {
    pub const ALL: [Brush; 14] = [
        Brush::Clay,
        Brush::Inflate,
        Brush::Flat,
        Brush::Pinch,
        Brush::Crease,
        Brush::Smooth,
        Brush::Move,
        Brush::Bone,
        Brush::Folds,
        Brush::Edge,
        Brush::Trim,
        Brush::Tug,
        Brush::Twist,
        Brush::Swell,
    ];
    /// The narrowest and the widest, relative to the size of the creature.
    pub const WIDTHS: [f32; 2] = [0.0015, 0.2];

    /// Whether a brush can cut the skin open, so that what is inside shows.
    pub fn can_cut(brush: Brush) -> bool {
        matches!(brush, Brush::Clay | Brush::Inflate | Brush::Crease)
    }

    /// The same with this brush in hand.
    pub fn with(mut self, brush: Brush, width: f32, strength: f32) -> Self {
        self.picked = brush;
        *self.width_mut() = width;
        self.strengths[Self::slot(brush)] = strength;
        self
    }

    /// Where its width and strength are kept. A cut has neither, and shares the place of the
    /// scar tool, which keeps its own elsewhere. So do the tool for veins and brushes of plugins. What grabs has no strength.
    fn slot(brush: Brush) -> usize {
        match brush {
            Brush::Trim | Brush::Vein | Brush::Own => Brush::Scar as usize,
            brush if brush.grabs() => Brush::Move as usize,
            _ => brush as usize,
        }
    }

    fn width_mut(&mut self) -> &mut f32 {
        match self.picked {
            Brush::Tug => &mut self.grips[0],
            Brush::Twist => &mut self.grips[1],
            Brush::Swell => &mut self.grips[2],
            picked => &mut self.widths[Self::slot(picked)],
        }
    }

    pub fn width(mut self) -> f32 {
        *self.width_mut()
    }

    pub fn set_width(&mut self, width: f32) {
        let [narrow, wide] = Self::WIDTHS;
        *self.width_mut() = width.clamp(narrow, wide);
    }

    pub fn strength(&self) -> f32 {
        self.strengths[Self::slot(self.picked)]
    }

    /// How strong a brush looks, from 0 to 1. What [grabs](Brush::grabs) goes as far as the
    /// hand does.
    pub fn shown(&self, brush: Brush) -> f32 {
        match brush {
            Brush::Trim => 0.0,
            brush if brush.grabs() => 0.0,
            _ => self.strengths[Self::slot(brush)].abs(),
        }
    }

    pub fn set_strength(&mut self, strength: f32) {
        self.strengths[Self::slot(self.picked)] = strength.clamp(-1.0, 1.0);
    }
}

impl Default for Brushes {
    fn default() -> Self {
        Self {
            picked: Brush::Clay,
            // Clay has to show at the first stroke.
            widths: [
                0.07, 0.03, 0.06, 0.08, 0.07, 0.05, 0.12, 0.08, 0.05, 0.07, 0.05,
            ],
            strengths: [0.8, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5, 0.7, 1.0, 0.5, 0.6],
            tapers: false,
            cuts: false,
            breaks_bones: false,
            gash: Gash::default(),
            grips: grips(),
        }
    }
}

/// The clay of a stroke may hold up a picture this long. What takes longer comes with the next.
const BITE: Duration = Duration::from_millis(30);

/// How many strokes are worth waiting for.
pub(super) const AT_ONCE: usize = 3;

/// Clay that another thread is making. Dropping this stops it.
pub(super) struct Remake {
    /// What it is made on and from.
    bare: Clay,
    /// Whether it is only made to know again what each stroke did.
    recalls: bool,
    strokes: Vec<Vec<Scar>>,
    result: mpsc::Receiver<Clay>,
    is_off: Arc<AtomicBool>,
}

impl Remake {
    /// Goes on from the clay in `from`, if there is any that goes with the body. If it is on the
    /// `shelf` already, that is quicker still. `is_saved` says that it should be there from
    /// now on.
    fn start(
        rest: Field,
        strokes: Vec<Vec<Scar>>,
        from: Option<Clay>,
        shelf: Option<Shelf>,
        is_saved: bool,
    ) -> Self {
        let (sender, result) = mpsc::channel();
        let is_off = Arc::new(AtomicBool::new(false));
        let bare = Clay::new(rest.clone());
        let clay = from.unwrap_or_else(|| bare.clone());
        let (work, stop) = (strokes.clone(), is_off.clone());
        thread::spawn(move || {
            let kept = shelf.as_ref().and_then(|shelf| shelf.take(&rest, &work));
            let is_kept = kept.is_some();
            let Some(clay) = kept.or_else(|| make(clay, &rest, &work, &stop)) else {
                return;
            };
            // Nobody may be waiting for it anymore.
            let _ = sender.send(clay.clone());
            if let Some(shelf) = shelf.filter(|_| is_saved && !is_kept) {
                // It is done, so nobody will want to stop this.
                shelf.put(&clay, &rest, &work, &AtomicBool::new(false));
            }
        });
        Self {
            bare,
            recalls: false,
            strokes,
            result,
            is_off,
        }
    }
}

/// Makes the clay hold these strokes, unless it is told to stop.
fn make(clay: Clay, rest: &Field, strokes: &[Vec<Scar>], is_off: &AtomicBool) -> Option<Clay> {
    clay.followed(rest, strokes, &|| is_off.load(Ordering::Relaxed))
}

/// Clay that another thread puts on a shelf. Dropping this stops it.
pub(super) struct Shelving {
    is_off: Arc<AtomicBool>,
}

impl Drop for Shelving {
    fn drop(&mut self) {
        self.is_off.store(true, Ordering::Relaxed);
    }
}

impl Drop for Remake {
    fn drop(&mut self) {
        self.is_off.store(true, Ordering::Relaxed);
    }
}

/// A brush on the skin or on a plate.
pub(super) struct Sculpting {
    /// The plate that it is on, and never leaves, or `None` for the skin.
    pub(super) plate: Option<Arc<str>>,
    /// The same on the other side.
    twin: Option<Arc<str>>,
    /// What it is doing, to start another stretch with.
    pub(super) blank: Scar,
    /// Where the pointer last touched the flesh, the smoothed tip behind it, and the last
    /// point of the stroke.
    touch: Option<[Vec3; 3]>,
    /// How hard the pen pressed at the last point of the stroke.
    press: f32,
    /// The first stretch that is not all in the clay, and how many of its points are.
    behind: usize,
    done: usize,
    /// The stretch that is all in there but for [`Clay::even_out`].
    unfinished: Option<usize>,
    /// Whether the last stretch gets no more points.
    is_over: bool,
    /// Whether all of it was done on the other side too.
    is_mirrored: bool,
    /// For brushes that [grab](Brush::grabs): where it took hold, there and on the mold, and the way the
    /// camera faced.
    hold: Option<[Vec3; 4]>,
    /// The same on each limb that is linked with this one.
    echoes: Vec<Follower>,
}

impl Studio {
    pub fn brushes(&self) -> Brushes {
        self.brushes
    }

    pub fn set_brushes(&mut self, brushes: Brushes) {
        self.brushes = brushes;
    }

    /// How wide the brush in hand is.
    pub fn sculpt_width(&self) -> f32 {
        self.brushes.width() * self.size
    }

    /// What a press does, and whether it cuts the skin open. See
    /// [`sculpt_press`](Self::sculpt_press).
    pub(crate) fn sculpts_with(&self, smooths: bool, digs: bool) -> (Deed, bool) {
        let own = self.brushes.strength();
        let picked = self.brushes.picked;
        let cuts = self.brushes.cuts && !smooths && Brushes::can_cut(picked);
        // A crease goes in by itself.
        let goes_in = picked != Brush::Crease;
        let deed = if smooths {
            Deed::new(Brush::Smooth, false)
        } else if cuts {
            Deed::new(picked, goes_in != digs)
        } else {
            Deed::new(picked, digs != (own < 0.0))
        };
        (deed, cuts)
    }

    /// How strong the brush for this is. Below zero it digs.
    pub(crate) fn strength_of(&self, deed: Deed) -> f32 {
        deed.signed(self.brushes.strengths[Brushes::slot(deed.brush)])
    }

    /// Puts the brush on the skin. `smooths` takes the smooth brush for this one stroke,
    /// and `digs` does the opposite of the one in hand. Returns false if the ray misses, or if it
    /// hits something that the brush does nothing to.
    pub fn sculpt_press(
        &mut self,
        camera: &OrbitCamera,
        ray: Vec3,
        smooths: bool,
        digs: bool,
    ) -> bool {
        // That takes a whole line, see `trim`.
        if self.brushes.picked == Brush::Trim && !smooths {
            return false;
        }
        let (deed, cuts) = self.sculpts_with(smooths, digs);
        let blank = Scar::sculpting(deed.brush, self.sculpt_width(), self.strength_of(deed))
            .with_taper(self.brushes.tapers)
            .with_cut(cuts && !digs)
            .with_gash(if cuts && !digs {
                self.brushes.gash
            } else {
                Gash::default()
            });
        if cuts && !digs && self.seen().raycast(camera.eye(), ray).is_some() {
            self.fill_inside();
        }
        self.sculpt_with(blank, camera, ray)
    }

    /// Starts a scar in the skin, or a fresh wound. Returns false if the ray misses, or if
    /// it hits a bare plate, which [`press`](Self::press) gouges.
    pub fn wound_press(&mut self, camera: &OrbitCamera, ray: Vec3, is_fresh: bool) -> bool {
        let strength = if is_fresh { -1.0 } else { 1.0 };
        let blank = Scar::sculpting(Brush::Scar, self.wound_width(), strength);
        self.sculpt_with(blank, camera, ray)
    }

    /// How far the Scar tool reaches in skin.
    pub fn wound_width(&self) -> f32 {
        WOUND * self.brush
    }

    pub(super) fn sculpt_with(&mut self, blank: Scar, camera: &OrbitCamera, ray: Vec3) -> bool {
        let Some(hit) = self.seen().raycast_evenly(camera.eye(), ray) else {
            return false;
        };
        let [right, _, facing] = camera.axes();
        if !self.open_stroke(blank, hit, [facing, right]) {
            return false;
        }
        if !self.is_moving_lump() {
            self.sculpt_land(hit);
        }
        true
    }

    /// Gets everything ready for a stroke that starts at a place on the skin or on a plate. Returns
    /// false if the brush does nothing to what is there.
    pub(crate) fn open_stroke(
        &mut self,
        blank: Scar,
        hit: Vec3,
        [facing, right]: [Vec3; 2],
    ) -> bool {
        let plate = self.sculpted_plate(hit);
        let brush = blank.brush().map(|(brush, _)| brush);
        let in_bone = self.is_in_bones() && plate.is_none();
        // These need skin.
        let needs_skin = matches!(brush, Some(Brush::Folds | Brush::Bone | Brush::Scar))
            || blank
                .recipe()
                .is_some_and(|own| own.looks_at(Here::Folds) || own.looks_at(Here::Bony));
        if in_bone && (needs_skin || blank.mask().is_some()) {
            return false;
        }
        let blank = blank.put_in_bone(in_bone);
        // What lies bare stays whole when more is done to the wound.
        let is_bare = || self.strokes.iter().flatten().any(Scar::stops);
        let breaks = self.brushes.cuts && self.brushes.breaks_bones;
        let can_stop = plate.is_none() && blank.mask().is_none() && blank.is_clay();
        let blank = blank.with_stop(can_stop && !breaks && (blank.cuts() || is_bare()));
        let is_hard = self.flesh().is_hard_at(hit);
        // An eye or a tooth, or a plate that is too hard to fold and gets gouges for scars.
        if is_hard && (plate.is_none() || needs_skin) {
            return false;
        }
        self.finish_plates();
        let twin = plate.as_deref().filter(|_| self.mirror);
        let twin = twin.and_then(|plate| self.armature.twin(plate));
        let mask = blank.mask().cloned();
        if mask.is_some() {
            self.prepare_mask([&plate, &twin]);
        } else if plate.is_some() {
            for name in [&plate, &twin].into_iter().flatten() {
                if !self.shells.iter().any(|clay| clay.plate() == Some(name))
                    && let Some(plate) = self.flesh().plate(name)
                {
                    self.shells.push(Arc::new(Clay::on_plate(plate)));
                }
            }
        } else {
            self.ready_clay();
        }
        // What is sculpted on the skin while a slider is made belongs to that from the start.
        let in_hand = self.sheet_in_hand();
        let blank = match &in_hand {
            Some(name) => blank.on_slider(Some(name.clone())),
            None => blank,
        };
        if let Some(name) = in_hand.filter(|_| mask.is_none() && plate.is_none()) {
            self.ready_sheet(&name, true);
        }
        let mut place = self.on_mold(mask.as_ref(), plate.as_deref(), hit);
        if place.is_none() && self.in_background && mask.is_none() {
            // On a limb that the old clay knows nothing of.
            self.finish_clay();
            place = self.on_mold(None, plate.as_deref(), hit);
        }
        let Some(q) = place else {
            return false;
        };
        let echoes = if mask.is_none() && plate.is_none() {
            self.copies_from(q)
        } else {
            Vec::new()
        };
        let is_move = brush.is_some_and(Brush::grabs);
        self.strokes.push(Vec::new());
        self.strands.push(Vec::new());
        let bones = blank.stops().then(|| self.resting_shape());
        self.shape_stroke(mask.as_ref(), &plate, &twin, |clay, strokes| {
            if let Some(rest) = &bones {
                clay.know_bones(rest, strokes);
            }
            clay.begin();
        });
        self.sculpting = Some(Sculpting {
            plate,
            twin,
            blank,
            touch: None,
            press: self.press,
            behind: 0,
            done: 0,
            unfinished: None,
            is_over: false,
            is_mirrored: self.mirror,
            hold: is_move.then_some([hit, q, facing, right]),
            echoes,
        });
        true
    }

    /// What the stroke in hand does.
    pub fn deed(&self) -> Option<Deed> {
        let blank = &self.sculpting.as_ref()?.blank;
        let (_, strength) = blank.brush()?;
        Some(Deed::new(brush_of(blank)?, strength < 0.0))
    }

    /// Whether something is being sculpted.
    pub fn is_sculpting(&self) -> bool {
        self.sculpting.is_some()
    }

    /// Whether what is being sculpted right now can't show, because another part covers this
    /// skin at rest.
    pub fn is_sculpting_in_vain(&self) -> bool {
        let sculpting = self.sculpting.as_ref().filter(|now| now.plate.is_none());
        let Some([at, ..]) = sculpting.and_then(|sculpting| sculpting.touch) else {
            return false;
        };
        let flesh = self.flesh();
        let at = flesh.untugged(at);
        let coat = flesh.coat();
        coat.is_some_and(|coat| coat.is_lost(at, flesh.bare_skin(at)))
    }

    /// Whether a lump is in hand, which only cares where the pointer is and not how it
    /// got there.
    pub fn is_moving_lump(&self) -> bool {
        let sculpting = self.sculpting.as_ref();
        sculpting.is_some_and(|sculpting| sculpting.hold.is_some())
    }

    /// Drags the brush to where a ray meets the skin. Call it every few pixels of pointer
    /// travel.
    pub fn sculpt_drag(&mut self, origin: Vec3, ray: Vec3) {
        self.sculpt_along(origin, &[(ray, self.press)]);
    }

    /// How hard the pen presses from now on, from 0 to 1. A mouse always does fully.
    pub fn set_press(&mut self, press: f32) {
        self.press = press;
    }

    /// Drags the brush along several rays, pressed this hard at each, and only then changes
    /// the clay.
    pub fn sculpt_along(&mut self, origin: Vec3, rays: &[(Vec3, f32)]) {
        for (ray, press) in rays {
            self.press = *press;
            self.sculpt_past(origin, *ray);
        }
        if !self.is_moving_lump() {
            self.spread_clay(false);
        }
    }

    /// Where rays meet what the brush in hand is on. The clay of its own stroke does not count.
    pub(crate) fn meet(&mut self, origin: Vec3, rays: &[Vec3]) -> Vec<Option<Vec3>> {
        let on = self.sculpting.as_ref();
        let on = on.map(|sculpting| (sculpting.plate.clone(), sculpting.blank.mask().is_none()));
        let is_clay = on.as_ref().is_some_and(|(_, is_clay)| *is_clay);
        self.look_back(is_clay);
        self.seen.take();
        let hits = rays.iter().map(|ray| {
            let hit = self.seen().raycast_evenly(origin, *ray)?;
            let is_there = match &on {
                Some((None, _)) => !self.flesh().is_hard_at(hit),
                Some((plate, _)) => self.sculpted_plate(hit) == *plate,
                None => true,
            };
            is_there.then_some(hit)
        });
        let hits = hits.collect();
        self.look_back(false);
        self.seen.take();
        hits
    }

    /// Adds dabs to a stroke with a [brush of its own](Scar::own), and puts them in the clay: where
    /// each is, how hard the pen presses there, and its numbers.
    pub(crate) fn own_dabs(&mut self, dabs: &[(Vec3, f32, Vec<f32>)]) {
        for (at, press, numbers) in dabs {
            let Some(sculpting) = &mut self.sculpting else {
                return;
            };
            if sculpting.touch.is_none() {
                sculpting.is_over = false;
                let blank = sculpting.blank.clone();
                if let Some(stroke) = self.strokes.last_mut() {
                    stroke.push(blank);
                }
                for copy in &mut sculpting.echoes {
                    copy.land();
                }
            }
            sculpting.touch = Some([*at; 3]);
            self.point_with(*at, *press, numbers);
        }
        self.spread_clay(false);
    }

    /// Ends the stretch of such a stroke. The next dab starts another one.
    pub(crate) fn own_lift(&mut self) {
        if self
            .sculpting
            .as_ref()
            .is_some_and(|sculpting| sculpting.touch.is_some())
        {
            self.spread_clay(true);
        }
        if let Some(sculpting) = &mut self.sculpting {
            sculpting.touch = None;
        }
    }

    fn sculpt_past(&mut self, origin: Vec3, ray: Vec3) {
        let Some(sculpting) = &self.sculpting else {
            return;
        };
        if let Some([from, q, facing, right]) = sculpting.hold {
            let twists = matches!(sculpting.blank.brush(), Some((Brush::Twist, _)));
            let t = (from - origin).dot(facing) / ray.dot(facing);
            if t.is_finite() && t > 0.0 {
                let way = origin + ray * t - from;
                // It turns like a knob that is seen from the front.
                let way = if twists {
                    let width = sculpting.blank.width();
                    facing * Clay::resisted_twist(way.dot(right), width)
                } else {
                    way
                };
                self.move_lump(q, way);
            }
            return;
        }
        let width = sculpting.blank.width();
        let touch = sculpting.touch;
        // The clay of this stroke would lift the brush, and that would lift the clay.
        let hit = self.meet(origin, &[ray])[0];
        match (hit, touch) {
            (None, _) => self.sculpt_lift(),
            // A leap means the brush slid past an edge onto something behind it.
            (Some(hit), Some([last, tip, end])) if last.distance(hit) < 3.0 * width => {
                // Trailing behind the pointer takes the shake out of the hand.
                let tip = tip.lerp(hit, 0.35);
                self.sculpt_to(hit, tip, end);
            }
            (Some(hit), _) => {
                self.sculpt_lift();
                self.sculpt_land(hit);
            }
        }
    }

    /// Takes the brush off the skin.
    pub fn sculpt_release(&mut self) {
        if self
            .sculpting
            .as_ref()
            .is_some_and(|it| it.blank.recipe().is_some())
        {
            // It has all of its dabs.
            self.own_lift();
        }
        self.sculpt_lift();
        self.lay_dabs(true);
        let Some(sculpting) = self.sculpting.take() else {
            return;
        };
        let mask = sculpting.blank.mask();
        let mut stroke = self.strokes.pop().unwrap_or_default();
        self.strands.pop();
        stroke.retain(Scar::is_visible);
        let all = sculpting.echoes.len();
        let are_whole = sculpting.echoes.iter().all(|echo| echo.is_whole);
        let echoes = sculpting.echoes.into_iter().map(Follower::into_stroke);
        let mut echoes: Vec<_> = echoes.filter(|echo| !echo.is_empty()).collect();
        if stroke.is_empty() {
            self.shape_stroke(mask, &sculpting.plate, &sculpting.twin, |clay, _| {
                clay.take_back();
            });
            return;
        }
        let count = stroke.len();
        let twins = self.laid_twins(&stroke);
        stroke.extend(twins);
        let twins = if sculpting.is_mirrored { count } else { 0 };
        // Flesh that was dragged is only a sketch so far.
        let is_sketch = stroke.iter().any(Scar::grabs);
        let is_as_shown = stroke.len() == count + twins && !is_sketch;
        // A copy that did not get to its limb leaves no stroke.
        let mut are_as_shown = are_whole && echoes.len() == all && sculpting.hold.is_none();
        for echo in &mut echoes {
            let count = echo.len();
            let twins = self.laid_twins(echo);
            echo.extend(twins);
            are_as_shown &= !self.mirror || echo.len() == 2 * count;
        }
        // In the file one side comes after the other. Where they meet, that is not quite the same
        // as a bit of each in turns.
        let meets = |stroke: &[Scar]| do_halves_meet(&self.flesh, stroke);
        let do_meet = twins > 0 && (meets(&stroke) || echoes.iter().any(|echo| meets(echo)));
        for scar in stroke.iter_mut().chain(echoes.iter_mut().flatten()) {
            // The other side can be on a plate of its own.
            let plate = self.plate_of(scar);
            *scar = self.ground(mask, plate.as_deref()).measured(scar);
        }
        let in_background = self.in_background;
        let mut is_in_one = false;
        self.shape_stroke(mask, &sculpting.plate, &sculpting.twin, |clay, _| {
            // It may not have come out on the other side.
            if !clay.is_under(&stroke) {
                clay.take_back();
                return;
            }
            // Each is a stroke of its own from now on.
            let strokes = [&stroke].into_iter().chain(&echoes);
            let strokes: Vec<_> = strokes.map(Vec::as_slice).collect();
            if do_meet && is_as_shown && in_background && echoes.is_empty() {
                // It can stay like that until it has been done in order on another thread.
                let turns = in_turns(&stroke);
                if turns != stroke {
                    clay.finish(&turns);
                    is_in_one = true;
                    return;
                }
            }
            if do_meet || !(is_as_shown && are_as_shown && clay.finish_all(&strokes)) {
                if in_background && !echoes.is_empty() {
                    // They share some clay. It can stay as it is until each has been done on its
                    // own on another thread.
                    clay.finish(&strokes.concat());
                    is_in_one = true;
                    return;
                }
                if do_meet || !is_as_shown || !echoes.is_empty() {
                    clay.redo(&stroke);
                }
                clay.finish(&stroke);
                for echo in &echoes {
                    clay.begin();
                    clay.redo(echo);
                    clay.finish(echo);
                }
            }
            if !in_background {
                fill_in(clay);
            }
        });
        let from = self.strokes.len();
        self.strokes.push(stroke);
        self.strokes.extend(echoes);
        if is_in_one {
            self.in_one.push(from..self.strokes.len());
        }
        self.undo.did_strokes(from);
        // Scars lie on top of it.
        self.repose();
    }

    /// What a stroke did on the other side. Along the middle that lies on top of it, but it was
    /// there while the hand drew it, so it stays: what comes out is what was seen, and it is even.
    fn laid_twins(&self, stroke: &[Scar]) -> Vec<Scar> {
        if !self.mirror || stroke.iter().any(Scar::grabs) {
            return self.twin_scars(stroke);
        }
        let twins = stroke.iter().filter_map(|scar| scar.twin(&self.armature));
        twins.collect()
    }

    /// Starts another stretch of the stroke.
    fn sculpt_land(&mut self, hit: Vec3) {
        let Some(sculpting) = &mut self.sculpting else {
            return;
        };
        sculpting.is_over = false;
        sculpting.touch = Some([hit; 3]);
        sculpting.press = self.press;
        let blank = sculpting.blank.clone();
        if let Some(stroke) = self.strokes.last_mut() {
            stroke.push(blank);
        }
        for copy in &mut sculpting.echoes {
            copy.land();
        }
        self.sculpt_point(hit, self.press);
    }

    /// Lets the tip catch up with the pointer and leaves the skin.
    fn sculpt_lift(&mut self) {
        let sculpting = self.sculpting.as_mut();
        let Some([hit, _, end]) = sculpting.and_then(|sculpting| sculpting.touch.take()) else {
            return;
        };
        self.sculpt_to(hit, hit, end);
        self.spread_clay(true);
        if let Some(sculpting) = &mut self.sculpting {
            sculpting.touch = None;
        }
    }

    /// Adds points up to the tip.
    fn sculpt_to(&mut self, hit: Vec3, tip: Vec3, mut end: Vec3) {
        let Some(sculpting) = &self.sculpting else {
            return;
        };
        let blank = &sculpting.blank;
        let mut press = sculpting.press;
        let mut spacing = Clay::spacing_for(blank, press);
        let blank = blank.clone();
        while end.distance(tip) >= spacing {
            // As even as the path, or it would come out in steps.
            press += (self.press - press) * (spacing / end.distance(tip));
            end += (tip - end).normalize() * spacing;
            self.sculpt_point(end, press);
            spacing = Clay::spacing_for(&blank, press);
        }
        if let Some(sculpting) = &mut self.sculpting {
            sculpting.touch = Some([hit, tip, end]);
            sculpting.press = press;
        }
    }

    fn sculpt_point(&mut self, p: Vec3, press: f32) {
        self.point_with(p, press, &[]);
    }

    fn point_with(&mut self, p: Vec3, press: f32, numbers: &[f32]) {
        let Some(sculpting) = &self.sculpting else {
            return;
        };
        let plate = &sculpting.plate;
        if let Some(q) = self.on_mold(sculpting.blank.mask(), plate.as_deref(), p) {
            let anchors = self
                .ground(sculpting.blank.mask(), plate.as_deref())
                .bind(q);
            if let Some(scar) = self.strokes.last_mut().and_then(|stroke| stroke.last_mut()) {
                scar.extend_with(anchors, press, numbers);
            }
        }
    }

    /// Puts the points that are new in the clay. The last one waits until it is known
    /// where the brush goes from there, or that the stretch is over.
    fn spread_clay(&mut self, is_over: bool) {
        if let Some(sculpting) = &mut self.sculpting {
            sculpting.is_over = is_over;
        }
        self.lay_dabs(false);
    }

    /// The next stretch with points to put in the clay, and which those are.
    fn next_dabs(&self) -> Option<(usize, Range<usize>)> {
        // What is dragged is always as far as the hand.
        let sculpting = self.sculpting.as_ref().filter(|now| now.hold.is_none())?;
        let stroke = self.strokes.last()?;
        let mut done = sculpting.done;
        for i in sculpting.behind..stroke.len() {
            let count = stroke[i].points().len();
            let is_over = sculpting.is_over || i + 1 < stroke.len();
            let ready = done..if is_over { count } else { count.max(1) - 1 };
            if !ready.is_empty() {
                return Some((i, ready));
            }
            done = 0;
        }
        None
    }

    /// Puts points in the clay that are not in there yet, until there are none left or, unless
    /// it has to be `all` of them, it holds up the picture.
    fn lay_dabs(&mut self, all: bool) {
        let start = Instant::now();
        let mut laid = 0;
        loop {
            if self.finish_stretch() {
                laid += 1;
                if !all && start.elapsed() * (laid + 1) / laid > BITE {
                    return;
                }
            }
            let Some((i, mut new)) = self.next_dabs() else {
                return;
            };
            let scar = self.strokes.last().map(|stroke| stroke[i].clone());
            let (Some(sculpting), Some(scar)) = (&mut self.sculpting, scar) else {
                return;
            };
            let is_end = new.end == scar.points().len();
            // Copies on other limbs keep count on their own.
            let in_bites = !all && self.in_background && sculpting.echoes.is_empty();
            let twin = scar.twin(&self.armature).filter(|_| self.mirror);
            // Without all of its points, the other side has to wait for the end.
            let twin = twin.filter(|twin| twin.points().len() == scar.points().len());
            sculpting.is_mirrored &= twin.is_some();
            let on = [sculpting.plate.clone(), sculpting.twin.clone()];
            let mirror = self.mirror.then_some(&self.armature);
            let echoes = sculpting.echoes.iter_mut();
            let echoes = echoes.map(|copy| copy.follow(&self.clay, &scar, is_end, mirror));
            let echoes: Vec<_> = echoes.collect();
            if in_bites {
                if self.has_to_wait(&scar, twin.as_ref(), new.start) {
                    return;
                }
                new.end = new.start + 1;
            }
            self.shape_stroke(scar.mask(), &on[0], &on[1], |clay, _| {
                for scar in [Some(&scar), twin.as_ref()].into_iter().flatten() {
                    match in_bites {
                        true => clay.sculpt_roughly(scar, new.clone()),
                        false => clay.sculpt(scar, new.clone()),
                    }
                }
                for (i, echo) in echoes.iter().enumerate() {
                    for (scar, new) in echo {
                        clay.along(i, scar, new.clone());
                    }
                }
            });
            if let Some(sculpting) = &mut self.sculpting {
                (sculpting.behind, sculpting.done) = (i, new.end);
                let is_end = new.end == scar.points().len();
                sculpting.unfinished = (in_bites && is_end).then_some(i);
            }
            // The next one will take about as long as these did.
            laid += 1;
            if in_bites && start.elapsed() * (laid + 1) / laid > BITE {
                return;
            }
        }
    }

    /// Does what is left to do for a stretch that is all in the clay. Returns whether there was
    /// anything.
    fn finish_stretch(&mut self) -> bool {
        let Some(sculpting) = &mut self.sculpting else {
            return false;
        };
        let Some(i) = sculpting.unfinished.take() else {
            return false;
        };
        let on = [sculpting.plate.clone(), sculpting.twin.clone()];
        let scar = self.strokes.last().map(|stroke| stroke[i].clone());
        if let Some(scar) = scar {
            // The other side goes along with it.
            self.shape_stroke(scar.mask(), &on[0], &on[1], |clay, _| clay.even_out(&scar));
        }
        true
    }

    /// Whether the stroke in hand has points that are not in the clay yet, because that would
    /// have held up the picture.
    pub fn is_stroke_behind(&self) -> bool {
        self.next_dabs().is_some() || self.is_unfinished()
    }

    fn is_unfinished(&self) -> bool {
        let sculpting = self.sculpting.as_ref();
        sculpting.is_some_and(|sculpting| sculpting.unfinished.is_some())
    }

    /// Puts some more of them in the clay. Returns whether it did.
    pub fn follow_stroke(&mut self) -> bool {
        let next = (self.next_dabs(), self.is_unfinished());
        if !self.is_stroke_behind() {
            return false;
        }
        self.lay_dabs(false);
        (self.next_dabs(), self.is_unfinished()) != next
    }

    /// Pulls what is in hand this far from where it was.
    fn move_lump(&mut self, q: Vec3, way: Vec3) {
        let Some(sculpting) = &self.sculpting else {
            return;
        };
        let on = [sculpting.plate.clone(), sculpting.twin.clone()];
        let way = match on[0].as_ref().map(|plate| self.flesh().plate(plate)) {
            None => Coat::new(self.clay_on(), self.flesh()).turn_to_mold(q, way),
            Some(plate) => plate.map_or(way, |plate| plate.turn.inverse() * way),
        };
        let mut scar = sculpting.blank.clone();
        let clay = self.ground(None, on[0].as_deref());
        scar.extend(clay.bind(q));
        scar.extend(clay.bind(q + way));
        let (Some(sculpting), Some(stroke)) = (&mut self.sculpting, self.strokes.last_mut()) else {
            return;
        };
        *stroke = vec![scar.clone()];
        let twin = scar.twin(&self.armature).filter(|_| self.mirror);
        sculpting.is_mirrored = twin.is_some();
        let mirror = self.mirror.then_some(&self.armature);
        let echoes = sculpting.echoes.iter_mut();
        let echoes = echoes.flat_map(|copy| copy.pull(&self.clay, &scar, mirror));
        let echoes: Vec<_> = echoes.collect();
        let all = [Some(scar), twin].into_iter().flatten().chain(echoes);
        let both: Vec<_> = all.collect();
        self.shape_stroke(None, &on[0], &on[1], |clay, _| clay.sketch(&both));
    }

    /// The plate that shows at a point of the surface.
    pub(super) fn sculpted_plate(&self, p: Vec3) -> Option<Arc<str>> {
        self.flesh().plate_at(p).map(|plate| plate.name.clone())
    }

    /// The clay of a plate, or that on the skin, or the paint of a mask there.
    pub(super) fn ground(&self, mask: Option<&Arc<str>>, plate: Option<&str>) -> &Clay {
        if mask.is_some()
            && let Some(clay) = self.shown_mask().and_then(|mask| mask.clay(plate))
        {
            return clay;
        }
        let on_it = |clay: &&Arc<Clay>| clay.plate().map(|name| &**name) == plate;
        let shell = self.shells.iter().find(on_it);
        shell.unwrap_or(&self.clay)
    }

    /// Where a point near the skin is on the body that the clay was put on, or in the
    /// frame of a plate.
    pub(super) fn on_mold(
        &self,
        mask: Option<&Arc<str>>,
        plate: Option<&str>,
        p: Vec3,
    ) -> Option<Vec3> {
        if let Some(plate) = plate {
            return Some(self.flesh().plate(plate)?.inside(p));
        }
        let paint = mask.and(self.shown_mask());
        let clay = paint.and_then(|mask| mask.clay(None));
        let coat = match clay {
            Some(clay) => Coat::new(clay.clone(), self.flesh()),
            None => Coat::new(self.clay_on(), self.flesh()),
        };
        coat.bring_to_mold(self.flesh().untugged(p), self.flesh().bare_skin(p))
    }

    /// Changes the clay that a stroke made now goes into: on a plate and on the one on the
    /// other side, the paint of a mask, or on the skin that of the slider that is being made.
    pub(super) fn shape_stroke(
        &mut self,
        mask: Option<&Arc<str>>,
        plate: &Option<Arc<str>>,
        twin: &Option<Arc<str>>,
        work: impl FnMut(&mut Clay, &[Vec<Scar>]),
    ) {
        if mask.is_none() && plate.is_none() {
            self.shape_skin(work);
        } else {
            self.shape_clay(mask, plate, twin, work);
        }
    }

    /// Changes the clay on a plate and on the one on the other side, or that on the skin
    /// which is always there. With a mask it is the paint there.
    pub(super) fn shape_clay(
        &mut self,
        mask: Option<&Arc<str>>,
        plate: &Option<Arc<str>>,
        twin: &Option<Arc<str>>,
        mut work: impl FnMut(&mut Clay, &[Vec<Scar>]),
    ) {
        if mask.is_some() {
            if let Some(mask) = &mut self.masks.shown {
                let twin = twin.as_ref().filter(|twin| Some(*twin) != plate.as_ref());
                let places = [Some(plate.as_deref()), twin.map(|twin| Some(&**twin))];
                for place in places.into_iter().flatten() {
                    if let Some(clay) = mask.clay_mut(place) {
                        work(clay, &self.strokes);
                    }
                }
            }
            return;
        }
        // Nobody else may hold it, or all of it would be copied. What shows alone holds it too.
        self.seen.take();
        if plate.is_none() {
            self.put_on_clay(None);
            work(Arc::make_mut(&mut self.clay), &self.strokes);
            let worn = self.worn_clay();
            self.put_on_clay(Some(worn));
            return;
        }
        self.put_on_shells(&[]);
        for clay in &mut self.shells {
            if clay.plate() == plate.as_ref() || clay.plate() == twin.as_ref() {
                work(Arc::make_mut(clay), &self.strokes);
            }
        }
        self.put_on_shells(&self.shells.clone());
    }

    /// Puts the clay on flesh that has just been made, after bringing it up to date with
    /// the strokes.
    pub(super) fn wear_clay(&mut self) {
        self.surveys.is_clay_ready = false;
        if self.sculpting.is_none() && !self.wear_in_one() {
            let is_creased = self.clay.is_creased_like(&self.flesh, &self.strokes);
            if !self.clay.holds_all_of(&self.flesh, &self.strokes) || !is_creased {
                let rest = self.resting_shape();
                let behind = self.clay.is_behind(&rest, &self.strokes);
                // Creases take long enough to hold up a slider.
                let last = self.strokes.last().and_then(|stroke| stroke.first());
                let is_cut =
                    last.is_some_and(|scar| matches!(scar.brush(), Some((Brush::Trim, _))));
                // And so does a cut through something thick.
                let is_quick =
                    is_creased && !is_cut && behind.is_some_and(|behind| behind <= AT_ONCE);
                if !self.in_background || is_quick {
                    self.shape_clay(None, &None, &None, |clay, strokes| {
                        clay.follow(&rest, strokes)
                    });
                }
            }
        }
        if self.sculpting.is_none() {
            self.is_clay_due = true;
            self.follow_plates();
            self.follow_mask();
            self.follow_sheets(false);
        }
        self.follow_solid();
        // Nobody else may hold it, or all of it would be copied.
        self.put_on_clay(None);
        self.seen.take();
        let clay = self.worn_clay();
        self.put_on_clay(Some(clay));
        self.put_on_shells(&self.shells.clone());
        self.wear_hide();
    }

    /// Goes on with strokes that are still one in the clay, until they come apart in the
    /// background. Returns false if there are none, or if that would hold things up.
    fn wear_in_one(&mut self) -> bool {
        let count = self.strokes.len();
        self.in_one.retain(|range| range.end <= count);
        if self.in_one.is_empty() || !self.clay.is_creased_like(&self.flesh, &self.strokes) {
            return false;
        }
        let is_in = |i: usize| self.in_one.iter().any(|one| one.start < i && i < one.end);
        let mut strokes: Vec<Vec<Scar>> = Vec::new();
        for (i, stroke) in self.strokes.iter().enumerate() {
            match strokes.last_mut().filter(|_| is_in(i)) {
                Some(last) => last.extend_from_slice(stroke),
                None if self.in_one.contains(&(i..i + 1)) => strokes.push(in_turns(stroke)),
                None => strokes.push(stroke.clone()),
            }
        }
        if self.clay.holds_all_of(&self.flesh, &strokes) {
            return true;
        }
        let rest = self.resting_shape();
        let behind = self.clay.is_behind(&rest, &strokes);
        let is_quick = behind.is_some_and(|behind| behind <= AT_ONCE);
        if is_quick {
            self.shape_clay(None, &None, &None, |clay, _| clay.follow(&rest, &strokes));
        }
        is_quick
    }

    /// Whether sculpting is still being brought up to date.
    pub fn is_remaking(&self) -> bool {
        self.remake.is_some() || self.plates_remake.is_some() || self.has_sheets_due()
    }

    /// Whether there is sculpting that does not show yet.
    pub fn is_unveiling(&self) -> bool {
        self.remake.is_some() && self.clay.is_bare()
    }

    /// Makes new clay in the background where the old one does not go with the creature
    /// anymore, and puts it on when it is done. Returns whether anything changed. Call it
    /// often, and at least every now and then while [`is_remaking`](Self::is_remaking).
    pub fn tend_clay(&mut self) -> bool {
        if self.sculpting.is_none() && self.tend_sheets() {
            self.repose();
            return true;
        }
        let has_plates = self.tend_plates();
        self.tend_skin() || has_plates
    }

    fn tend_skin(&mut self) -> bool {
        let is_held = self.grab.is_some()
            || self.in_hand.has::<LimbGrab>()
            || self.in_hand.has::<WebGrab>()
            || self.in_hand.has::<StrapGrab>()
            || self.in_hand.has::<MusclesGrab>()
            || self.is_pulling_web();
        if !self.in_background || self.sculpting.is_some() || is_held {
            return false;
        }
        if self.is_clay_due && self.resting.is_none() && self.follow_pads() {
            self.repose();
        }
        let done = self.remake.as_ref().map(|remake| remake.result.try_recv());
        let clay = match done {
            Some(Err(mpsc::TryRecvError::Empty)) => None,
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.remake = None;
                None
            }
            Some(Ok(clay)) => {
                self.remake = None;
                self.is_clay_due = true;
                Some(clay)
            }
            None => None,
        };
        // While it plays, the body stays the same.
        if !self.is_clay_due || self.resting.is_some() {
            return clay.is_some_and(|clay| self.put_on(clay));
        }
        self.is_clay_due = false;
        let rest = self.resting_shape();
        let is_current = |clay: &Clay| {
            let behind = clay.is_behind(&rest, &self.strokes);
            behind.is_some_and(|behind| behind <= AT_ONCE)
        };
        let mut from = None;
        let has_come = match clay {
            Some(clay) if is_current(&clay) => self.put_on(clay),
            Some(clay) => {
                let is_known = clay.is_behind(&rest, &self.strokes).is_some();
                from = (is_known || clay.can_move_to(&rest)).then_some(clay);
                false
            }
            None => false,
        };
        let recalls = |remake: &&Remake| remake.recalls && remake.bare.fits(&rest);
        if self.remake.as_ref().is_some_and(|remake| recalls(&remake)) {
            // The rest goes on from there.
            return has_come;
        }
        let is_wanted = self.clay.is_wanted(&rest, &self.strokes) || !self.clay.is_bare();
        let behind = self.clay.is_behind(&rest, &self.strokes);
        if !is_wanted || behind == Some(0) {
            self.remake = None;
            return has_come;
        }
        let is_under_way = self.remake.as_ref().is_some_and(|remake| {
            let mut strokes = self.strokes.iter();
            remake.bare.fits(&rest) && remake.strokes.iter().all(|s| strokes.next() == Some(s))
        });
        if !is_under_way {
            let is_saved = self.undo.is_all_strokes();
            let strokes = self.strokes.clone();
            let is_known = behind.is_some() && !self.clay.is_bare();
            // Where only a finger changed, the rest of the arm can stay as it is.
            let is_known = is_known || self.clay.can_move_to(&rest);
            let from = from.or_else(|| is_known.then(|| Clay::clone(&self.clay)));
            // What changed was never kept.
            let shelf = self.shelf().filter(|_| from.is_none());
            self.remake = Some(Remake::start(rest, strokes, from, shelf, is_saved));
        }
        has_come
    }

    /// Finds out again what each stroke did, which clay that was kept does not know. Until
    /// then no stroke can be changed without doing all of them once more.
    pub(super) fn recall(&mut self) {
        if !self.in_background || self.remake.is_some() {
            return;
        }
        let rest = self.resting_shape();
        let strokes = self.strokes.clone();
        let mut remake = Remake::start(rest, strokes, None, None, false);
        remake.recalls = true;
        self.remake = Some(remake);
    }

    /// Whether a change to an old stroke is on its way and does not show yet.
    pub fn is_catching_up(&self) -> bool {
        let is_current = || {
            self.clay.holds_all_of(&self.flesh, &self.strokes)
                && self.clay.is_creased_like(&self.flesh, &self.strokes)
        };
        self.remake.is_some() && !is_current()
    }

    /// Waits until all sculpting is up to date.
    pub fn finish_clay(&mut self) {
        self.finish_plates();
        self.dose_strokes();
        if self.follow_pads() {
            self.repose();
        }
        self.remake = None;
        self.in_one.clear();
        let rest = self.resting_shape();
        let mut is_kept = false;
        if self.clay.is_bare() && self.clay.is_wanted(&rest, &self.strokes) {
            let shelf = self.shelf();
            let kept = shelf.and_then(|shelf| shelf.take(&rest, &self.strokes));
            is_kept = kept.is_some_and(|clay| self.put_on(clay));
        }
        if !is_kept {
            self.shape_clay(None, &None, &None, |clay, strokes| {
                clay.follow(&rest, strokes)
            });
            // It may be on another body now.
            self.follow_solid();
        }
        self.follow_sheets(true);
        self.put_on_clay(None);
        self.seen.take();
        let worn = self.worn_clay();
        self.put_on_clay(Some(worn));
        // The skin under the hair may have moved.
        self.comb();
    }

    /// Where the clay of this creature is kept, if it has a file.
    pub(super) fn shelf(&self) -> Option<Shelf> {
        // Only that on the skin is kept. The bones have little.
        let is_kept = self.in_background && !self.is_in_bones();
        let document = self.document.as_ref().filter(|_| is_kept)?;
        Some(Shelf::new(self.shelves.as_deref()?, document.path()))
    }

    /// Keeps the clay for the next time that the creature is opened. It has to be saved.
    pub(super) fn shelve_clay(&mut self) {
        // What is still under way is out of date.
        self.shelving = None;
        let is_sculpted = self.clay.is_wanted(&self.flesh, &self.strokes);
        let Some(shelf) = self.shelf().filter(|_| is_sculpted) else {
            return;
        };
        let rest = self.resting_shape();
        let (clay, strokes) = (self.clay.clone(), self.strokes.clone());
        let is_off = Arc::new(AtomicBool::new(false));
        self.shelving = Some(Shelving {
            is_off: is_off.clone(),
        });
        thread::spawn(move || {
            let mut clay = clay;
            if !clay.is_filled_in() {
                fill_in(Arc::make_mut(&mut clay));
            }
            // Bones can change a little under the same clay. When the creature is opened, it
            // is made on them as they are now.
            let is_same = clay.is_behind(&rest, &strokes) == Some(0) && clay.is_on(&rest);
            let clay = if is_same {
                clay
            } else {
                match make(Clay::new(rest.clone()), &rest, &strokes, &is_off) {
                    Some(clay) => Arc::new(clay),
                    None => return,
                }
            };
            shelf.put(&clay, &rest, &strokes, &is_off);
        });
    }

    fn put_on(&mut self, mut clay: Clay) -> bool {
        clay.succeed(&self.clay);
        self.in_one.clear();
        self.clay = Arc::new(clay);
        self.repose();
        true
    }

    /// Brings the clay of all plates up to date with the strokes.
    fn follow_plates(&mut self) {
        // Asking hundreds of plates about thousands of strokes each takes too long for every
        // step of a drag. So this goes over the strokes once.
        let plates = self.flesh.plates().iter();
        let mut on: HashMap<&str, (bool, Vec<&Vec<Scar>>)> = plates
            .map(|plate| (&*plate.name, Default::default()))
            .collect();
        if on.is_empty() {
            self.shells.clear();
            return;
        }
        for stroke in &self.strokes {
            for scar in stroke {
                if let Some(first) = scar.points().first().and_then(|point| point.first())
                    && scar.is_clay()
                    && let Some((is_sculpted, _)) = on.get_mut(&*first.bone)
                {
                    *is_sculpted = true;
                }
                let mut last = None;
                for anchor in scar.points().iter().flatten() {
                    // One after the other is mostly on the same.
                    if last.is_some_and(|last| Arc::ptr_eq(last, &anchor.bone)) {
                        continue;
                    }
                    last = Some(&anchor.bone);
                    if let Some((_, strokes)) = on.get_mut(&*anchor.bone)
                        && !strokes
                            .last()
                            .is_some_and(|last| std::ptr::eq(*last, stroke))
                    {
                        strokes.push(stroke);
                    }
                }
            }
        }
        let holds = |clay: &Clay| {
            let strokes = clay.plate().and_then(|name| on.get(&**name));
            clay.holds_these(
                strokes
                    .into_iter()
                    .flat_map(|(_, strokes)| strokes.iter().copied()),
            )
        };
        let sculpted = self.flesh.plates().iter().filter_map(|plate| {
            if !on[&*plate.name].0 {
                return None;
            }
            let shell = self.shells.iter();
            let mut shell = shell.filter(|clay| clay.plate() == Some(&plate.name));
            let shell = shell.next().cloned();
            Some(shell.unwrap_or_else(|| Arc::new(Clay::on_plate(plate))))
        });
        let mut shells: Vec<_> = sculpted.collect();
        self.shells.clear();
        // Doing all strokes again on another shape is too slow for every step of a drag.
        let in_background = self.in_background;
        let late = shells.par_iter_mut().map(|clay| {
            let (holds, fits) = (holds(clay), clay.fits(&self.flesh));
            if holds && !fits && in_background {
                return Some(clay.clone());
            }
            if !holds || !fits {
                Arc::make_mut(clay).follow(&self.flesh, &self.strokes);
            }
            None
        });
        let late: Vec<_> = late.flatten().collect();
        if !late.is_empty() && self.plates_remake.is_none() {
            let (sender, result) = mpsc::channel();
            let (flesh, strokes) = (self.flesh.clone(), self.strokes.clone());
            thread::spawn(move || {
                let mut late = late;
                late.par_iter_mut()
                    .for_each(|clay| Arc::make_mut(clay).follow(&flesh, &strokes));
                // Nobody may be waiting for it anymore.
                let _ = sender.send(late);
            });
            self.plates_remake = Some(result);
        }
        self.shells = shells;
    }

    /// Puts clay on plates that another thread made for the shape they have now, and has the
    /// next made if they went on changing. Returns whether anything changed.
    fn tend_plates(&mut self) -> bool {
        let Some(result) = &self.plates_remake else {
            return false;
        };
        let made = match result.try_recv() {
            Ok(made) => made,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => Vec::new(),
        };
        self.plates_remake = None;
        if self.sculpting.is_some() {
            return false;
        }
        for clay in made {
            // While a limb is dragged on, what was right a moment ago is better than what is
            // older still.
            let mut shells = self.shells.iter_mut();
            let shell = shells.find(|shell| shell.plate() == clay.plate());
            if let Some(shell) = shell.filter(|_| clay.holds(&self.strokes)) {
                *shell = clay;
            }
        }
        self.follow_plates();
        self.put_on_shells(&self.shells.clone());
        true
    }

    /// Waits until the clay on plates goes with their shape.
    pub(super) fn finish_plates(&mut self) {
        if self.plates_remake.take().is_none() {
            return;
        }
        let in_background = std::mem::take(&mut self.in_background);
        self.follow_plates();
        self.in_background = in_background;
        self.put_on_shells(&self.shells.clone());
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::path::PathBuf;

    use flesh_creature::Document;
    use flesh_kernel::{Follow, mirrored};

    use flesh_kernel::Recipe;

    use super::*;
    use crate::{Tool, clawed_arm};

    /// A ball of clay with an arm on either side, seen from the front.
    pub(crate) fn beast(name: &str) -> (Studio, OrbitCamera, PathBuf) {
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

    pub(crate) fn stroke(
        studio: &mut Studio,
        camera: &OrbitCamera,
        from: Vec3,
        to: Vec3,
        digs: bool,
    ) {
        let [a, b] = [from, to].map(|p| camera.locate(p));
        let ray = |t: f32| camera.ray(a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
        assert!(studio.sculpt_press(camera, ray(0.0), false, digs));
        for i in 1..=40 {
            studio.sculpt_drag(camera.eye(), ray(i as f32 / 40.0));
        }
        studio.sculpt_release();
    }

    /// Where the skin is, looking from the front.
    fn depths(flesh: &Field) -> Vec<Option<f32>> {
        let (center, radius) = flesh.bounding_sphere();
        let place = |i: i32| (i as f32 / 20.0 - 1.0) * 0.9 * radius;
        let places = (0..41 * 41).map(|i| center + Vec3::new(place(i % 41), place(i / 41), 0.0));
        let hits = places.map(|p| flesh.raycast(p + Vec3::Z * 2.0 * radius, -Vec3::Z));
        hits.map(|hit| Some(hit?.z)).collect()
    }

    /// The most that the skin of two bodies differs.
    pub(crate) fn gap(a: &Field, b: &Field) -> f32 {
        let places = a.parts().iter().flat_map(|part| {
            (0..400).filter_map(|i| {
                let turn = i as f32 * 2.4;
                let along = part.posed.start().lerp(part.posed.end(), i as f32 / 400.0);
                let out = Vec3::new(turn.cos(), turn.sin(), 0.5 * (turn * 1.7).sin()).normalize();
                a.raycast(along + out, -out)
            })
        });
        places
            .map(|p| b.distance(p).value.abs())
            .fold(0.0, f32::max)
    }

    #[test]
    fn a_stroke_is_the_same_however_few_images_there_are() {
        let strokes = [1, 7, 40].map(|at_once| {
            let (mut studio, camera, path) = beast(&format!("sculpt-pace-{at_once}"));
            let ray = |i: usize| camera.ray(0.02 + 0.002 * i as f32, 0.01 * (0.3 * i as f32).sin());
            assert!(studio.sculpt_press(&camera, ray(0), false, false));
            let rays = (1..=40).map(|i| (ray(i), 0.5 + 0.01 * i as f32));
            let rays: Vec<_> = rays.collect();
            for rays in rays.chunks(at_once) {
                studio.sculpt_along(camera.eye(), rays);
            }
            studio.sculpt_release();
            std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
            studio
        });
        let [often, sometimes, once] = &strokes;
        let count = |studio: &Studio| studio.strokes[0][0].points().len();
        for other in [sometimes, once] {
            assert_eq!(count(often), count(other));
            let gap = gap(often.flesh(), other.flesh());
            // The skin is found to within a bit, and that bit depends on the clay there.
            assert!(gap < 0.01 * often.sculpt_width(), "{gap}");
        }
    }

    #[test]
    fn a_stroke_that_waits_for_the_body_is_the_same() {
        let strokes = [false, true].map(|waits| {
            let (mut studio, camera, path) = beast(&format!("sculpt-waits-{waits}"));
            let mut brushes = studio.brushes();
            brushes.picked = Brush::Smooth;
            studio.set_brushes(brushes);
            studio.in_background = waits;
            let ray = |i: usize| camera.ray(0.02 + 0.004 * i as f32, 0.0);
            assert!(studio.sculpt_press(&camera, ray(0), false, false));
            for i in 1..=20 {
                studio.sculpt_drag(camera.eye(), ray(i));
            }
            // Nobody measured anything there yet.
            assert_eq!(studio.is_stroke_waiting(), waits);
            let start = Instant::now();
            while studio.is_stroke_behind() {
                assert!(start.elapsed().as_secs() < 60, "it never came");
                studio.tend_surveys();
                studio.follow_stroke();
                thread::sleep(Duration::from_millis(1));
            }
            studio.sculpt_release();
            studio.finish_clay();
            std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
            studio
        });
        let [at_once, bit_by_bit] = &strokes;
        assert_eq!(
            at_once.strokes[0][0].points().len(),
            bit_by_bit.strokes[0][0].points().len()
        );
        let gap = gap(at_once.flesh(), bit_by_bit.flesh());
        assert!(gap < 0.01 * at_once.sculpt_width(), "{gap}");
    }

    #[test]
    fn a_brush_of_a_plugin_waits_for_the_body_too() {
        for text in [
            "evens = 0.5 * fade(away)",
            "rise = 0.2 * (depth - max(depth, level))",
        ] {
            let recipe = Arc::new(Recipe::new("own", text, &[]).unwrap());
            let strokes = [false, true].map(|waits| {
                let (mut studio, camera, path) = beast(&format!("sculpt-own-{waits}"));
                studio.in_background = waits;
                let rays = (0..=10).map(|i| camera.ray(0.02 + 0.004 * i as f32, 0.0));
                let hits: Vec<_> = rays
                    .map(|ray| studio.seen().raycast(camera.eye(), ray).unwrap())
                    .collect();
                let blank = Scar::own(recipe.clone(), studio.sculpt_width(), 0.6);
                assert!(studio.open_stroke(blank, hits[0], [Vec3::Z, Vec3::X]));
                let dabs: Vec<_> = hits.iter().map(|at| (*at, 1.0, Vec::new())).collect();
                studio.own_dabs(&dabs);
                assert_eq!(studio.is_stroke_waiting(), waits, "{text}");
                let start = Instant::now();
                while studio.is_stroke_behind() {
                    assert!(start.elapsed().as_secs() < 60, "it never came");
                    studio.tend_surveys();
                    studio.follow_stroke();
                    thread::sleep(Duration::from_millis(1));
                }
                studio.sculpt_release();
                studio.finish_clay();
                std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
                studio
            });
            let gap = gap(strokes[0].flesh(), strokes[1].flesh());
            assert!(gap < 0.01 * strokes[0].sculpt_width(), "{text}: {gap}");
        }
    }

    #[test]
    fn a_stroke_along_the_middle_stays_as_it_was_drawn() {
        let (mut studio, camera, path) = beast("sculpt-middle");
        assert!(studio.is_mirrored());
        let mut camera = camera;
        camera.target.x = 0.0;
        camera.yaw = 0.0;
        let ray = |i: usize| camera.ray(0.004, 0.004 * i as f32);
        assert!(studio.sculpt_press(&camera, ray(0), false, false));
        for i in 1..=20 {
            studio.sculpt_drag(camera.eye(), ray(i));
        }
        let drawn = studio.flesh().clone();
        studio.sculpt_release();
        assert_eq!(studio.strokes[0].len(), 2);
        let gap = gap(&drawn, studio.flesh());
        // The very end of the stroke comes with letting go.
        assert!(gap < 0.25 * studio.sculpt_width(), "{gap}");
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn strokes_along_the_middle_open_as_they_were_drawn() {
        for (i, brush) in Brushes::ALL.into_iter().enumerate() {
            if brush == Brush::Trim {
                continue;
            }
            let (mut studio, camera, path) = beast(&format!("sculpt-middle-{i}"));
            let mut brushes = studio.brushes();
            brushes.picked = brush;
            studio.set_brushes(brushes);
            studio.in_background = i % 2 == 0;
            let width = studio.sculpt_width();
            let (from, to) = (
                Vec3::new(0.2 * width, 0.05, 0.0),
                Vec3::new(0.2 * width, -0.05, 0.0),
            );
            stroke(&mut studio, &camera, from, to, false);
            // In the background it takes a moment.
            let start = Instant::now();
            while studio.tend_clay() || studio.is_remaking() {
                assert!(start.elapsed().as_secs() < 60, "it never came");
                thread::sleep(Duration::from_millis(1));
            }
            let drawn = studio.flesh().clone();
            // Made anew from the strokes alone, as on opening.
            let mut anew = Clay::new(studio.armature.compile().unwrap());
            for stroke in &studio.strokes {
                anew.add(stroke);
            }
            let mut again = drawn.clone();
            again.set_clay(Some(Arc::new(anew)));
            let bare = studio.armature.compile().unwrap();
            let (mut off, mut did) = (0.0_f32, 0.0_f32);
            for (x, y) in (-30..=30).flat_map(|x| (-60..=60).map(move |y| (x, y))) {
                let at = Vec3::new(x as f32 * 0.05 * width, y as f32 * 0.001, 5.0);
                if let Some(hit) = drawn.raycast(at, -Vec3::Z) {
                    let [a, b, c] = [&drawn, &again, &bare].map(|f| f.distance(hit).value);
                    off = off.max((a - b).abs());
                    did = did.max((a - c).abs());
                }
            }
            assert!(off < 1e-5, "{brush:?} {off} of {did}");
            std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
        }
    }

    #[test]
    fn strokes_show_and_come_undone() {
        let (mut studio, camera, path) = beast("sculpt-undo");
        let bare = studio.flesh().clone();
        stroke(&mut studio, &camera, Vec3::X * 0.02, Vec3::X * 0.08, false);
        let raised = studio.flesh().clone();
        let lift = raised.coat().unwrap().clay().high();
        assert!(lift > 0.05 * studio.sculpt_width(), "{lift}");
        stroke(&mut studio, &camera, Vec3::Y * 0.05, Vec3::Y * -0.05, true);
        assert!(studio.flesh().coat().unwrap().clay().depth() > 0.0);
        let both = studio.flesh().clone();
        studio.undo();
        assert!(gap(studio.flesh(), &raised) < 1e-4);
        let front = |flesh: &Field| flesh.raycast(Vec3::Z * 5.0, -Vec3::Z).unwrap().z;
        assert!(front(studio.flesh()) > front(&both) + 0.05 * studio.sculpt_width());
        studio.redo();
        assert!(gap(studio.flesh(), &both) < 1e-4);
        studio.undo();
        studio.undo();
        assert!(gap(studio.flesh(), &bare) < 1e-4);
        assert!(studio.flesh().coat().is_none());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn both_sides_are_sculpted_and_saved() {
        let (mut studio, camera, path) = beast("sculpt-save");
        for brush in Brushes::ALL {
            let mut brushes = studio.brushes();
            brushes.picked = brush;
            studio.set_brushes(brushes);
            let from = Vec3::new(0.04, 0.02, 0.0);
            if brush == Brush::Trim {
                let ends =
                    [-0.5, 0.5].map(|y| (Vec3::new(0.12, y, 0.0) - camera.eye()).normalize());
                assert_eq!(
                    studio.trim(&camera, ends, false),
                    crate::studio::Trimmed::Fine
                );
                let out = studio.flesh().raycast(Vec3::new(0.14, 0.01, 5.0), -Vec3::Z);
                assert!(out.is_none(), "{out:?}");
                assert_eq!(studio.strokes.last().unwrap().len(), 2);
                continue;
            }
            stroke(
                &mut studio,
                &camera,
                from,
                Vec3::new(0.14, 0.01, 0.0),
                false,
            );
            // A narrow brush leaps over the lump that was moved, in two stretches.
            let stretches = studio.strokes.last().unwrap().len();
            assert!(matches!(stretches, 2 | 4), "{brush:?} {stretches}");
        }
        studio.set_brushes(Brushes::default());
        // One along the middle keeps both sides, as they were seen.
        stroke(&mut studio, &camera, Vec3::Y * 0.05, Vec3::Y * -0.05, false);
        assert_eq!(studio.strokes.last().unwrap().len(), 2);
        let flesh = studio.flesh();
        let front = |x: f32| flesh.raycast(Vec3::new(x, 0.015, 5.0), -Vec3::Z);
        for i in 1..40 {
            let x = i as f32 * 0.004;
            let (Some(a), Some(b)) = (front(x), front(-x)) else {
                continue;
            };
            assert!(a.distance(mirrored(b)) < 2e-3, "{a} {b}");
        }
        studio.save().unwrap();
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert_eq!(again.strokes.len(), Brushes::ALL.len() + 1);
        assert!(!again.is_unsaved());
        // Numbers in the file are rounded.
        let gap = gap(studio.flesh(), again.flesh());
        assert!(gap < 2e-3, "{gap}");
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn plates_are_sculpted_on_both_sides_and_saved() {
        let (mut studio, camera, path) = beast("sculpt-plates");
        let place = |i: usize| {
            let (sin, cos) = (i as f32 * 0.105).sin_cos();
            camera.locate(Vec3::new(0.07 + 0.035 * cos, 0.02 + 0.035 * sin, 0.12))
        };
        assert!(studio.plate_draw(&camera, place(0)));
        (1..60).for_each(|i| studio.plate_drag(&camera, place(i)));
        studio.plate_release();
        assert_eq!(studio.flesh().plates().len(), 2);
        let bare = studio.flesh().clone();
        let front = |flesh: &Field, x: f32| flesh.raycast(Vec3::new(x, 0.02, 5.0), -Vec3::Z);
        assert!(bare.plate_at(front(&bare, 0.07).unwrap()).is_some());

        let [from, to] = [0.05, 0.09].map(|x| Vec3::new(x, 0.02, 0.12));
        stroke(&mut studio, &camera, from, to, false);
        assert_eq!(studio.strokes.last().unwrap().len(), 2);
        // Only the plates have clay, and that is the same on both.
        let raised = studio.flesh().clone();
        assert!(raised.coat().is_none());
        assert_eq!(raised.shells().iter().flatten().count(), 2);
        let [left, right] = [0.07, -0.07].map(|x| front(&raised, x).unwrap());
        assert!(left.z > front(&bare, 0.07).unwrap().z + 0.05 * studio.sculpt_width());
        assert!(left.distance(mirrored(right)) < 1e-3, "{left} {right}");

        // It never slides off the plate.
        let far = Vec3::new(0.0, 0.02, 0.15);
        stroke(&mut studio, &camera, to, far, false);
        assert!(studio.flesh().coat().is_none());
        studio.undo();
        assert!((front(studio.flesh(), 0.07).unwrap().z - left.z).abs() < 1e-5);

        studio.save().unwrap();
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert!(!again.is_unsaved());
        for x in [0.055, 0.07, 0.085, -0.07] {
            let [a, b] = [studio.flesh(), again.flesh()].map(|flesh| front(flesh, x).unwrap());
            assert!(a.distance(b) < 1e-3, "{a} {b}");
        }
        studio.undo();
        assert!(studio.flesh().shells().iter().all(Option::is_none));

        // Bone does not wrinkle.
        let mut brushes = studio.brushes();
        brushes.picked = Brush::Folds;
        studio.set_brushes(brushes);
        let [x, y] = camera.locate(from);
        assert!(!studio.sculpt_press(&camera, camera.ray(x, y), false, false));
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_crooked_plate_across_the_middle_is_sculpted_evenly() {
        let (mut studio, camera, path) = beast("sculpt-down-the-middle");
        let place = |i: usize| {
            let (sin, cos) = (i as f32 * 0.105).sin_cos();
            let (x, y) = (0.06 * cos, 0.035 * sin);
            camera.locate(Vec3::new(0.004 + x - 0.3 * y, y + 0.3 * x, 0.13))
        };
        assert!(studio.plate_draw(&camera, place(0)));
        (1..60).for_each(|i| studio.plate_drag(&camera, place(i)));
        studio.plate_release();
        assert_eq!(studio.flesh().plates().len(), 1);
        let bare = studio.flesh().clone();
        let front = |flesh: &Field, x: f32| flesh.raycast(Vec3::new(x, 0.0, 5.0), -Vec3::Z);
        let [from, to] = [-0.02, 0.02].map(|y| Vec3::new(0.03, y, 0.13));
        stroke(&mut studio, &camera, from, to, false);
        for x in [0.029, 0.03, 0.031] {
            let raised = [x, -x].map(|x| {
                let [a, b] = [&bare, studio.flesh()].map(|flesh| front(flesh, x).unwrap().z);
                b - a
            });
            assert!(raised[0] > 0.1 * studio.sculpt_width(), "{raised:?}");
            assert!(
                (raised[0] - raised[1]).abs() < 0.3 * raised[0],
                "{raised:?}"
            );
        }
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn scars_in_skin_can_be_wiped_off() {
        let (mut studio, camera, path) = beast("sculpt-wound");
        let bare = studio.flesh().clone();
        let [a, b] = [Vec3::Y * 0.05, Vec3::Y * -0.05].map(|p| camera.locate(p));
        let ray = |t: f32| camera.ray(a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
        assert!(studio.wound_press(&camera, ray(0.0), false));
        for i in 1..=40 {
            studio.sculpt_drag(camera.eye(), ray(i as f32 / 40.0));
        }
        studio.sculpt_release();
        let scarred = studio.flesh().clone();
        assert!(scarred.coat().unwrap().clay().depth() > 0.1 * studio.brush());
        // It is in the clay and not drawn twice.
        assert!(studio.scars().chunks().is_empty());
        assert!(!studio.scar_at(camera.eye(), ray(0.5)).is_empty());
        assert!(studio.erase(camera.eye(), ray(0.5)));
        assert!(gap(studio.flesh(), &bare) < 1e-4);
        studio.undo();
        assert!(gap(studio.flesh(), &scarred) < 1e-4);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn clay_goes_along_with_the_flesh() {
        let armature = clawed_arm();
        let mut studio = Studio::new(armature);
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        let part = |studio: &Studio, name: &str| studio.flesh().part(name).unwrap().posed.clone();
        let elbow = part(&studio, "elbow").end();
        // Over the elbow, while it is shut.
        studio.set_flex(0.7);
        let made_at = part(&studio, "elbow").end();
        assert!(made_at.distance(elbow) < 1e-4);
        stroke(
            &mut studio,
            &camera,
            made_at - Vec3::X * 0.1 + Vec3::Y * 0.06,
            made_at,
            false,
        );
        let clay = studio.flesh().coat().unwrap().clay().clone();
        assert!(clay.high() > 0.003);
        let made = clay.made();
        for flex in [0.0, 0.3, 1.0] {
            studio.set_flex(flex);
            assert!(depths(studio.flesh()).iter().flatten().count() > 20);
        }
        // Posing and pulling on it a little never starts it over.
        let hand = studio.handle_named("wrist").unwrap();
        let [x, y] = camera.locate(studio.handles()[hand].position);
        studio.grab(hand, &camera, camera.ray(x, y), Tool::Stretch);
        studio.pull(camera.eye(), camera.ray(x + 0.01, y), Follow::Limb);
        studio.drop_joint();
        assert_eq!(studio.flesh().coat().unwrap().clay().made(), made);
    }

    #[test]
    fn clay_is_made_anew_without_waiting_for_it() {
        let (mut studio, camera, path) = beast("sculpt-background");
        for i in 0..6 {
            let y = 0.05 - 0.02 * i as f32;
            let [from, to] = [0.02, 0.06].map(|x| Vec3::new(x, y, 0.0));
            stroke(&mut studio, &camera, from, to, false);
        }
        studio.save().unwrap();
        let wait = |studio: &mut Studio| {
            while studio.tend_clay() || studio.is_remaking() {
                thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        let mut again = Studio::open_quickly(Document::open(&path).unwrap()).unwrap();
        assert!(again.clay.is_bare());
        wait(&mut again);
        let waited = Studio::open(Document::open(&path).unwrap()).unwrap();
        let gap = gap(again.flesh(), waited.flesh());
        assert!(
            gap < 1e-4,
            "{gap} {} {}",
            again.clay.high(),
            waited.clay.high()
        );

        // Much thicker, so the clay has to be made anew. Until it is, the old one stays on.
        let body = 0;
        again.set_thickness(body, 1.5 * again.thickness(body));
        again.drop_joint();
        assert!(!again.clay.is_bare());
        // A stroke meanwhile is not lost.
        stroke(&mut again, &camera, Vec3::Y * -0.08, Vec3::X * 0.05, true);
        wait(&mut again);
        let rest = again.armature.compile().unwrap();
        assert_eq!(again.clay.is_behind(&rest, &again.strokes), Some(0));
        let mut anew = Clay::new(rest);
        for stroke in &again.strokes {
            anew.add(stroke);
        }
        assert_eq!(anew.pages().len(), again.clay.pages().len());
        assert!((anew.high() - again.clay.high()).abs() < 1e-6);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn saved_clay_is_kept_for_the_next_time() {
        let (mut studio, camera, path) = beast("sculpt-shelf");
        let shelves = path.parent().unwrap().join("shelves");
        studio.in_background = true;
        studio.shelves = Some(shelves.clone());
        let kept = || std::fs::read_dir(&shelves).map_or(0, |files| files.count());
        for i in 0..3 {
            let y = 0.05 - 0.02 * i as f32;
            let [from, to] = [0.02, 0.06].map(|x| Vec3::new(x, y, 0.0));
            stroke(&mut studio, &camera, from, to, false);
        }
        assert_eq!(kept(), 0);
        studio.save().unwrap();
        let shelf = studio.shelf().unwrap();
        let rest = studio.armature.compile().unwrap();
        let take = |strokes: &[Vec<Scar>]| shelf.take(&rest, strokes);
        let start = std::time::Instant::now();
        while take(&studio.strokes).is_none() {
            assert!(start.elapsed().as_secs() < 60, "it never came");
            thread::sleep(std::time::Duration::from_millis(5));
        }

        let mut again = Studio::open_quickly(Document::open(&path).unwrap()).unwrap();
        again.shelves = Some(shelves.clone());
        again.finish_clay();
        assert!(gap(again.flesh(), studio.flesh()) < 1e-4);
        // It is good to go on with.
        again.set_brushes(studio.brushes());
        // A share of this is how wide a brush is, and it is only measured when a file is opened.
        again.size = studio.size;
        for studio in [&mut again, &mut studio] {
            stroke(studio, &camera, Vec3::Y * -0.08, Vec3::X * 0.05, true);
        }
        assert!(gap(again.flesh(), studio.flesh()) < 1e-4);
        again.undo();
        assert_eq!(again.strokes.len(), 3);

        // Other strokes or another body need other clay.
        assert!(take(&studio.strokes).is_none());
        studio.set_thickness(0, 1.05 * studio.thickness(0));
        let other = studio.armature.compile().unwrap();
        assert!(shelf.take(&other, &again.strokes).is_none());
        // Half a file is no use, and does no harm.
        let file = std::fs::read_dir(&shelves).unwrap().next().unwrap();
        let file = file.unwrap().path();
        let bytes = std::fs::read(&file).unwrap();
        std::fs::write(&file, &bytes[..bytes.len() / 2]).unwrap();
        assert!(take(&again.strokes).is_none());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
