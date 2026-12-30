//! Locks of hair that the artist pulls out of the skin.

use std::{
    collections::HashMap,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use flesh_kernel::{Feather, Field, HairLook, Quat, Scar, Vec2, Vec3};
use rayon::prelude::*;

use super::{
    Change, Studio,
    combing::Combing,
    feathers::{Plumage, Pulling},
    growing_hair::{Growing, HairBrush},
    hair_style::Styling,
    mirror::{is_same_run, shape_of},
};
use crate::{
    Anatomy, Dial, Lock, OrbitCamera,
    hair::{evenly, out_of, pushed_out, uphill},
};

/// How many places along a lock its shape goes by, and which of them have a dot.
pub(super) const PLACES: usize = 10;
pub(super) const KNOTS: [usize; 4] = [0, 3, 6, 9];
/// The thickest lock, relative to the size of the creature.
const THICKEST: f32 = 0.1;
/// How wide a comb can be, relative to the size of the creature.
const COMBS: [f32; 2] = [0.04, 1.5];
/// A drag shorter than this many times its thickness makes no lock, and what is cut off
/// closer to the skin than this share of its length leaves none.
const SHORTEST: f32 = 1.5;
const STUBBLE: f32 = 0.12;

/// More locks than this go along with a body that moves, and are laid on it when it has been
/// still for so long.
const AT_ONCE: usize = 300;
const STILL: Duration = Duration::from_millis(150);

/// One lock: the stroke it is, and which side of that.
pub(super) type Which = (usize, usize);

/// The hair of a creature, and the lock in hand.
pub(super) struct Hair {
    /// How thick the next lock is, relative to the size of the creature.
    width: f32,
    /// How much hair is in it.
    fill: f32,
    /// What the hairs in it are like.
    pub(super) look: HairLook,
    /// What a drag does.
    pub(super) way: HairWay,
    pub(super) brush: HairBrush,
    /// How wide the comb is, relative to the size of the creature.
    pub(super) comb: f32,
    picked: Option<Which>,
    pub(super) grab: Option<Grab>,
    /// The stroke in hand as it was.
    before: Option<Vec<Scar>>,
    /// Every lock where it is now. At the end are those that are being pulled out.
    pub(super) shown: Vec<Lock>,
    pub(super) which: Vec<Which>,
    /// How those were laid, if there are many.
    laid: Laid,
    pub(super) plumage: Plumage,
    /// Every feather, and the row that it is in, in the same way.
    pub(super) plumes: Vec<Lock>,
    pub(super) plume_of: Vec<Which>,
}

/// Much hair as it was last laid on the body. While that moves the hair only goes along with it,
/// and is laid again once the body keeps still.
#[derive(Default)]
struct Laid {
    /// Every lock, with what held it then.
    locks: Vec<(Which, Scar, Option<Seat>, Option<Lock>)>,
    /// When the body last moved on without them being laid again.
    behind: Option<Instant>,
    /// Those that are being laid on the side, for the body as it has been since then.
    next: Option<mpsc::Receiver<Vec<Option<Lock>>>>,
}

type Seat = (Vec3, Quat);

pub(super) enum Grab {
    /// A new lock, through all places that the pointer went.
    New {
        path: Vec<Vec3>,
        lock: Vec<Scar>,
    },
    /// A dot of the picked lock, and how the lock ran then.
    Knot {
        knot: usize,
        run: Vec<Vec3>,
    },
    Comb(Box<Combing>),
    Growing(Box<Growing>),
    Styling(Box<Styling>),
    Feathers(Box<Pulling>),
    /// The first or the last feather of the picked row, and how both were.
    Feather(usize, [Feather; 2]),
}

/// What a drag with the hair tool does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum HairWay {
    /// Pulls one lock out of the skin.
    #[default]
    Pull,
    /// Grows many where it goes.
    Paint,
    Comb,
    /// Gives hair its waves and colors.
    Style,
    /// Pulls a row of feathers out of a limb.
    Feathers,
}

/// What letting go of a lock did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pulled {
    Fine,
    /// The pointer hardly moved.
    TooShort,
    /// There is as much hair as there can be.
    Full,
}

impl Default for Hair {
    fn default() -> Self {
        Self {
            width: 0.03,
            fill: 0.7,
            look: HairLook::default(),
            way: HairWay::Pull,
            brush: HairBrush::default(),
            comb: 0.3,
            picked: None,
            grab: None,
            before: None,
            shown: Vec::new(),
            which: Vec::new(),
            laid: Laid::default(),
            plumage: Plumage::default(),
            plumes: Vec::new(),
            plume_of: Vec::new(),
        }
    }
}

impl Studio {
    /// All locks of hair, where they are in this pose.
    pub fn locks_of_hair(&self) -> &[Lock] {
        &self.hair.shown
    }

    /// Brings all hair up to date with the body and the strokes.
    pub(super) fn comb(&mut self) {
        if self.depth < Anatomy::Hair {
            self.hair.which.clear();
            self.hair.shown.clear();
            self.hair.laid = Laid::default();
            return;
        }
        let strokes = self.strokes.iter().enumerate();
        let all = strokes.flat_map(|(i, stroke)| (0..stroke.len()).map(move |side| (i, side)));
        let which: Vec<Which> = all
            .filter(|(i, side)| self.strokes[*i][*side].hair().is_some())
            .collect();
        let shown = self.carried(&which).unwrap_or_else(|| {
            let (flesh, strokes) = (self.flesh(), &self.strokes);
            let shown = which
                .par_iter()
                .map(|(i, side)| hung(flesh, &strokes[*i][*side], seed(*i, *side)));
            let shown: Vec<_> = shown.collect();
            self.note_laid(&which, &shown);
            shown
        });
        self.show_hair(which, shown);
    }

    /// The same if the body has not changed since, and only strokes that `is_new` tells have.
    pub(super) fn comb_only(&mut self, is_new: impl Fn(usize) -> bool + Sync) {
        if self.depth < Anatomy::Hair || self.is_hair_behind() {
            return self.comb();
        }
        let which = std::mem::take(&mut self.hair.which).into_iter();
        let known: HashMap<Which, Lock> = which.zip(self.hair.shown.drain(..)).collect();
        let strokes = self.strokes.iter().enumerate();
        let all = strokes.flat_map(|(i, stroke)| (0..stroke.len()).map(move |side| (i, side)));
        let which: Vec<Which> = all
            .filter(|(i, side)| self.strokes[*i][*side].hair().is_some())
            .collect();
        let (flesh, strokes) = (self.flesh(), &self.strokes);
        let shown = which.par_iter().map(|(i, side)| {
            let known = known.get(&(*i, *side)).filter(|_| !is_new(*i));
            let known = known.cloned();
            known.or_else(|| hung(flesh, &strokes[*i][*side], seed(*i, *side)))
        });
        let shown: Vec<_> = shown.collect();
        self.note_laid(&which, &shown);
        self.show_hair(which, shown);
    }

    fn show_hair(&mut self, which: Vec<Which>, shown: Vec<Option<Lock>>) {
        let there = which.into_iter().zip(shown);
        let there = there.filter_map(|(which, lock)| Some((which, lock?)));
        (self.hair.which, self.hair.shown) = there.unzip();
        self.hair.picked = self.hair.picked.filter(|(stroke, side)| {
            let scar = self.strokes.get(*stroke).and_then(|s| s.get(*side));
            scar.is_some_and(|scar| scar.hair().is_some() || scar.row().is_some())
        });
        self.preen();
    }

    /// Remembers how all hair is laid now, if there is much of it.
    fn note_laid(&mut self, which: &[Which], shown: &[Option<Lock>]) {
        self.hair.laid = Laid::default();
        if which.len() <= AT_ONCE {
            return;
        }
        let flesh = self.flesh();
        let locks = which.par_iter().zip(shown).map(|((i, side), lock)| {
            let scar = &self.strokes[*i][*side];
            ((*i, *side), scar.clone(), scar.seat(flesh), lock.clone())
        });
        self.hair.laid.locks = locks.collect();
    }

    /// All of these where the body has taken them since they were laid, or `None` if they have to
    /// be laid now.
    fn carried(&mut self, which: &[Which]) -> Option<Vec<Option<Lock>>> {
        let moves = self.grab.is_some() || self.resting.is_some() || self.stage.is_some();
        let laid = &self.hair.laid;
        let goes_along = (moves && self.in_background) || laid.behind.is_some();
        if !goes_along || laid.locks.len() != which.len() {
            return None;
        }
        let is_same = laid
            .locks
            .par_iter()
            .zip(which)
            .all(|((then, scar, ..), now)| then == now && *scar == self.strokes[now.0][now.1]);
        if !is_same || which.is_empty() {
            return None;
        }
        let flesh = self.flesh();
        let locks = laid.locks.par_iter().map(|(_, scar, seat, lock)| {
            let ((from, was), (to, is)) = ((*seat)?, scar.seat(flesh)?);
            Some(lock.as_ref()?.moved(from, is * was.inverse(), to))
        });
        let locks = locks.collect();
        self.hair.laid.next = None;
        self.hair.laid.behind = Some(Instant::now());
        Some(locks)
    }

    /// Before a joint turns: much hair only goes along with it, until [`Self::finish_hair`].
    pub(super) fn let_hair_go_along(&mut self) {
        if !self.hair.laid.locks.is_empty() {
            self.hair.laid.behind = Some(Instant::now());
        }
    }

    /// Whether much hair only goes along with the body, and has yet to be laid on it.
    pub fn is_hair_behind(&self) -> bool {
        self.hair.laid.behind.is_some()
    }

    /// Lays much hair on the body once that has kept still. Returns whether it did. Call it often
    /// while [`is_hair_behind`](Self::is_hair_behind).
    pub fn tend_hair(&mut self) -> bool {
        let laid = &mut self.hair.laid;
        let Some(behind) = laid.behind.filter(|_| self.hair.grab.is_none()) else {
            return false;
        };
        if let Some(next) = &laid.next {
            match next.try_recv() {
                Ok(shown) => {
                    let which: Vec<Which> = laid.locks.iter().map(|lock| lock.0).collect();
                    self.note_laid(&which, &shown);
                    let there = which.into_iter().zip(shown);
                    let there = there.filter_map(|(which, lock)| Some((which, lock?)));
                    (self.hair.which, self.hair.shown) = there.unzip();
                    return true;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => laid.next = None,
            }
        } else if behind.elapsed() >= STILL {
            let strokes = laid.locks.iter();
            let strokes = strokes.map(|((i, side), scar, ..)| (scar.clone(), seed(*i, *side)));
            let strokes: Vec<(Scar, u32)> = strokes.collect();
            let (done, next) = mpsc::channel();
            laid.next = Some(next);
            let flesh = self.flesh().clone();
            thread::spawn(move || {
                let locks = strokes.par_iter();
                let locks = locks.map(|(lock, seed)| hung(&flesh, lock, *seed));
                // Nobody waits for it anymore if the body has moved on.
                let _ = done.send(locks.collect());
            });
        }
        false
    }

    /// Lays all hair on the body now, however long that takes.
    pub fn finish_hair(&mut self) {
        if self.is_hair_behind() {
            self.hair.laid = Laid::default();
            self.comb();
        }
    }

    /// The same if only this stroke is different.
    fn comb_stroke(&mut self, stroke: usize) {
        let was_row = self.hair.plume_of.iter().any(|(i, _)| *i == stroke);
        if was_row || self.strokes[stroke].iter().any(|scar| scar.row().is_some()) {
            return self.preen();
        }
        let sides = self.strokes[stroke].len();
        let is_as_before = self.hair.shown.len() == self.hair.which.len()
            && self.hair.which.iter().filter(|(i, _)| *i == stroke).count() == sides;
        if !is_as_before {
            return self.comb();
        }
        for i in 0..self.hair.which.len() {
            if self.hair.which[i].0 == stroke
                && let (_, side) = self.hair.which[i]
                && let lock = &self.strokes[stroke][side]
                && let Some(lock) = hung(self.flesh(), lock, seed(stroke, side))
            {
                self.hair.shown[i] = lock;
            }
        }
    }

    /// Whether a lock is picked, to be changed.
    pub fn has_lock(&self) -> bool {
        self.hair.picked.is_some()
    }

    pub fn drop_lock(&mut self) {
        self.lock_release();
        self.hair.picked = None;
    }

    /// The lock that shows at a place of the image, and how far along it that is, from 0 at the
    /// root to 1 at the tip.
    pub fn lock_near(
        &self,
        camera: &OrbitCamera,
        at: [f32; 2],
        reach: f32,
    ) -> Option<([usize; 2], f32)> {
        let [right, _, forward] = camera.axes();
        let eye = camera.eye();
        let away = |p: Vec3| (p - eye).dot(forward);
        // What the body hides does not count.
        let skin = self.seen().raycast(eye, camera.ray(at[0], at[1]));
        let skin = skin.map_or(f32::INFINITY, away);
        let locks = self.hair.which.iter().zip(&self.hair.shown);
        let locks = locks.filter(|(which, _)| self.shows_lock(**which));
        let hits = locks.filter_map(|(which, lock)| {
            let points = lock.points();
            let links = points.windows(2).enumerate().filter_map(|(i, link)| {
                let [a, b] = [link[0].0, link[1].0].map(|p| Vec2::from(camera.locate(p)));
                let (from, way) = (Vec2::from(at) - a, b - a);
                let t = (from.dot(way) / way.length_squared().max(1e-12)).clamp(0.0, 1.0);
                let p = link[0].0.lerp(link[1].0, t);
                let thick = link[0].1 + (link[1].1 - link[0].1) * t;
                let edge =
                    Vec2::from(camera.locate(p + right * thick)) - Vec2::from(camera.locate(p));
                let gap = (from - way * t).length() - edge.length();
                let is_hit = gap < 0.5 * reach && away(p) > 0.0 && away(p) < skin + 2.0 * thick;
                is_hit.then_some((
                    gap.max(0.0),
                    away(p),
                    (i as f32 + t) / (points.len() - 1) as f32,
                ))
            });
            let near = links.min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)))?;
            Some((which, near))
        });
        // One right under the pointer comes before one beside it, and then the one in front.
        let (which, (_, _, along)) = hits.min_by(|(_, a), (_, b)| {
            let is_beside = |gap: f32| gap > 0.0;
            is_beside(a.0)
                .cmp(&is_beside(b.0))
                .then(a.1.total_cmp(&b.1))
        })?;
        Some(([which.0, which.1], along))
    }

    /// Picks the lock at a place of the image, or none. Returns whether there is one.
    pub fn pick_lock(&mut self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> bool {
        self.lock_release();
        self.finish_hair();
        if self.pulls_feathers() {
            self.hair.picked = self.feathers_near(camera, at, reach);
            return self.hair.picked.is_some();
        }
        let near = self.lock_near(camera, at, reach);
        self.hair.picked = near.map(|([stroke, side], _)| (stroke, side));
        self.hair.picked.is_some()
    }

    /// Where the picked lock runs, or the one at `which`, with its other side if that would
    /// change too.
    pub fn lock_lines(&self, which: Option<[usize; 2]>) -> Vec<Vec<Vec3>> {
        let which = which.map(|[stroke, side]| (stroke, side));
        let Some((stroke, side)) = which.or(self.hair.picked) else {
            return Vec::new();
        };
        let Some(scars) = self.strokes.get(stroke) else {
            return Vec::new();
        };
        let goes_along = self.mirror && self.is_even_hair(scars);
        if scars.get(side).is_some_and(|scar| scar.row().is_some()) {
            let sides = (0..scars.len()).filter(|k| *k == side || goes_along);
            return sides
                .flat_map(|k| self.feather_lines((stroke, k)))
                .collect();
        }
        let locks = self.hair.which.iter().zip(&self.hair.shown);
        locks
            .filter(|((i, k), _)| *i == stroke && (*k == side || goes_along))
            .map(|(_, lock)| lock.points().iter().map(|(p, _)| *p).collect())
            .collect()
    }

    /// The dots of the picked lock, from its root to its tip.
    pub fn lock_dots(&self) -> Vec<Vec3> {
        if self.picked_lock().is_some_and(|scar| scar.row().is_some()) {
            return self.feather_dots();
        }
        let picked = self
            .hair
            .which
            .iter()
            .position(|w| Some(*w) == self.hair.picked);
        let Some(lock) = picked.and_then(|i| self.hair.shown.get(i)) else {
            return Vec::new();
        };
        let points = lock.points();
        let dot = |knot: usize| {
            let along = knot as f32 / (PLACES - 1) as f32 * (points.len() - 1) as f32;
            let i = (along as usize).min(points.len() - 2);
            points[i].0.lerp(points[i + 1].0, along - i as f32)
        };
        KNOTS.map(dot).into()
    }

    /// Which of those is at a place of the image.
    pub fn lock_dot_near(&self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> Option<usize> {
        let dots = self.lock_dots();
        let is_row = self.pulls_feathers();
        let gaps = dots.iter().enumerate().map(|(i, dot)| {
            let gap = (Vec2::from(camera.locate(*dot)) - Vec2::from(at)).length();
            // The next lock often starts right beside this one.
            (i, if i == 0 && !is_row { 2.0 * gap } else { gap })
        });
        let near = gaps.filter(|(_, gap)| *gap < reach);
        near.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
    }

    /// Takes hold of a dot of the picked lock, or else starts to pull a new one out of the
    /// skin. Returns false if there is neither.
    pub fn lock_press(&mut self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> bool {
        self.lock_release();
        self.finish_hair();
        if self.pulls_feathers() {
            return self.feathers_press(camera, at, reach);
        }
        if let Some(dot) = self.lock_dot_near(camera, at, reach)
            && let Some((stroke, side)) = self.hair.picked
        {
            let run = self.strokes[stroke][side].run(self.flesh());
            self.hair.grab = Some(Grab::Knot {
                knot: KNOTS[dot],
                run: evenly(&run, PLACES),
            });
            return true;
        }
        let ray = camera.ray(at[0], at[1]);
        let Some(hit) = self.flesh().raycast(camera.eye(), ray) else {
            return false;
        };
        if self.flesh().is_hard_at(hit) && self.flesh().plate_at(hit).is_none() {
            return false;
        }
        self.hair.grab = Some(Grab::New {
            path: vec![hit],
            lock: Vec::new(),
        });
        true
    }

    /// Takes hold of a dot of the picked lock or row, and never makes a new one.
    pub fn lock_grab(&mut self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> bool {
        self.lock_dot_near(camera, at, reach).is_some() && self.lock_press(camera, at, reach)
    }

    /// Starts to pull a new lock or row out, also from under a dot of the picked one.
    pub fn lock_pull(&mut self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> bool {
        self.lock_release();
        let picked = self.hair.picked.take();
        let is_there = self.lock_press(camera, at, reach);
        self.hair.picked = picked;
        is_there
    }

    /// Whether a new lock is in hand, which goes through all places that the pointer goes.
    pub fn is_pulling_lock(&self) -> bool {
        matches!(self.hair.grab, Some(Grab::New { .. }))
    }

    /// Takes what is in hand to a place of the image.
    pub fn lock_drag(&mut self, camera: &OrbitCamera, at: [f32; 2]) {
        match self.hair.grab.take() {
            Some(Grab::New { mut path, lock }) => {
                let width = self.hair.width * self.size;
                let next = self.lay_hair(camera, at, &path, width);
                if let Some(next) = next
                    && next.distance(path[path.len() - 1]) > 0.25 * width
                {
                    path.push(next);
                    let lock = self.lock_along(&path, width);
                    self.show_new(&lock);
                    self.hair.grab = Some(Grab::New { path, lock });
                } else {
                    self.hair.grab = Some(Grab::New { path, lock });
                }
            }
            Some(Grab::Knot { knot, run }) => {
                self.bend_lock(camera, at, knot, &run);
                self.hair.grab = Some(Grab::Knot { knot, run });
            }
            Some(Grab::Comb(mut combing)) => {
                self.comb_on(&mut combing, camera, at);
                self.hair.grab = Some(Grab::Comb(combing));
            }
            Some(Grab::Growing(mut growing)) => {
                self.grow_on(&mut growing, camera, at);
                self.hair.grab = Some(Grab::Growing(growing));
            }
            Some(Grab::Styling(mut styling)) => {
                self.style_on(&mut styling, camera, at);
                self.hair.grab = Some(Grab::Styling(styling));
            }
            Some(Grab::Feathers(mut pulling)) => {
                self.pull_feathers(&mut pulling, camera, at);
                self.hair.grab = Some(Grab::Feathers(pulling));
            }
            Some(Grab::Feather(end, ends)) => {
                self.turn_feather(end, &ends, camera, at);
                self.hair.grab = Some(Grab::Feather(end, ends));
            }
            None => {}
        }
    }

    /// Where a lock that has come this far goes on. It follows the skin, and off that it
    /// stays as far from the camera as it is.
    fn lay_hair(
        &self,
        camera: &OrbitCamera,
        at: [f32; 2],
        path: &[Vec3],
        width: f32,
    ) -> Option<Vec3> {
        let last = *path.last()?;
        let (eye, ray) = (camera.eye(), camera.ray(at[0], at[1]));
        let [_, _, forward] = camera.axes();
        let away = |p: Vec3| (p - eye).dot(forward);
        let free = eye + ray * (away(last) / ray.dot(forward));
        let Some(hit) = self.flesh().raycast(eye, ray) else {
            return Some(free);
        };
        let lifted = pushed_out(self.flesh(), hit, 0.8 * width);
        let step = free.distance(last);
        let is_in_front = away(lifted) < away(free);
        let is_beside = away(lifted) - away(free) < 2.0 * step;
        Some(if is_in_front || is_beside {
            lifted
        } else {
            free
        })
    }

    /// A new lock along what was drawn, without the shake of the hand, and its twin.
    fn lock_along(&self, path: &[Vec3], width: f32) -> Vec<Scar> {
        let mut run = evenly(path, 4 * PLACES);
        for _ in 0..12 {
            let old = run.clone();
            for i in 1..run.len() - 1 {
                run[i] = 0.25 * (old[i - 1] + old[i + 1]) + 0.5 * old[i];
            }
        }
        let run = evenly(&run, PLACES);
        let mut stroke: Vec<_> = Scar::lock(width, self.hair.fill, self.flesh(), &run)
            .map(|lock| lock.with_look(self.hair.look))
            .into_iter()
            .collect();
        let twins = self.twin_scars(&stroke);
        stroke.extend(twins);
        stroke
    }

    fn show_new(&mut self, stroke: &[Scar]) {
        let locks = stroke.iter().enumerate();
        let stroke = self.strokes.len();
        let locks: Vec<_> = locks
            .filter_map(|(side, lock)| hung(self.flesh(), lock, seed(stroke, side)))
            .collect();
        self.hair.shown.truncate(self.hair.which.len());
        self.hair.shown.extend(locks);
    }

    fn bend_lock(&mut self, camera: &OrbitCamera, at: [f32; 2], knot: usize, run: &[Vec3]) {
        let Some((stroke, side)) = self.hair.picked else {
            return;
        };
        let (eye, ray) = (camera.eye(), camera.ray(at[0], at[1]));
        let run: Vec<Vec3> = if knot == 0 {
            // Along the skin, and turned with it.
            let Some(hit) = self.flesh().raycast(eye, ray) else {
                return;
            };
            if self.flesh().is_hard_at(hit) && self.flesh().plate_at(hit).is_none() {
                return;
            }
            let size = self.hair.width * self.size;
            let [from, to] = [run[0], hit].map(|p| out_of(self.flesh(), p, size));
            let turn = Quat::from_rotation_arc(from, to);
            run.iter().map(|p| hit + turn * (*p - run[0])).collect()
        } else {
            let [_, _, forward] = camera.axes();
            let to = eye + ray * ((run[knot] - eye).dot(forward) / ray.dot(forward));
            let by = to - run[knot];
            let bent = run.iter().enumerate().map(|(i, p)| {
                let t = (i as f32 / knot as f32).min(1.0);
                *p + by * (t * t * (3.0 - 2.0 * t))
            });
            bent.collect()
        };
        let lock = self.strokes[stroke][side].rerun(self.flesh(), &run);
        if let Some(lock) = lock {
            self.change_lock((stroke, side), Some(lock));
        }
    }

    /// Lets go of the hair brush. If it never moved, it grows hair where it is.
    pub fn hair_click(&mut self, camera: &OrbitCamera) -> Pulled {
        match self.hair.grab.take() {
            Some(Grab::Growing(growing)) => self.grow_lift(*growing, Some(camera)),
            grab => {
                self.hair.grab = grab;
                self.lock_release()
            }
        }
    }

    /// Lets go of a lock, which makes one step to undo of all that was done to it.
    pub fn lock_release(&mut self) -> Pulled {
        match self.hair.grab.take() {
            Some(Grab::New { path, lock }) => {
                self.hair.shown.truncate(self.hair.which.len());
                let long: f32 = path.windows(2).map(|p| p[0].distance(p[1])).sum();
                if lock.is_empty() || long < SHORTEST * self.hair.width * self.size {
                    return Pulled::TooShort;
                }
                self.keep_new(lock);
            }
            Some(Grab::Feathers(pulling)) => {
                self.hair.plumes.truncate(self.hair.plume_of.len());
                if pulling.row.is_empty() {
                    return Pulled::TooShort;
                }
                self.keep_new(pulling.row);
            }
            Some(Grab::Comb(combing)) => self.comb_lift(*combing),
            Some(Grab::Styling(styling)) => self.style_lift(*styling),
            Some(Grab::Growing(growing)) => return self.grow_lift(*growing, None),
            Some(Grab::Knot { .. } | Grab::Feather(..)) | None => self.keep_lock(),
        }
        Pulled::Fine
    }

    fn keep_new(&mut self, mut stroke: Vec<Scar>) {
        self.onto_layer(&mut stroke);
        self.strands.push(self.trace(&stroke));
        self.strokes.push(stroke);
        self.undo.did_strokes(self.strokes.len() - 1);
        self.courses.take();
        let last = self.strokes.len() - 1;
        self.hair.picked = Some((last, 0));
        self.comb_only(|stroke| stroke == last);
    }

    /// Puts something else in the place of the picked lock or row.
    pub(super) fn change_picked(&mut self, scar: Scar) {
        if let Some(picked) = self.hair.picked {
            self.change_lock(picked, Some(scar));
        }
    }

    fn keep_lock(&mut self) {
        let Some(before) = self.hair.before.take() else {
            return;
        };
        let Some((stroke, _)) = self.hair.picked else {
            return;
        };
        if before != self.strokes[stroke] {
            self.did(Change::Stroke(stroke, before));
        }
    }

    /// Puts something else in the place of the picked lock, or nothing. With the mirror on, the
    /// other side goes along if it was the same.
    fn change_lock(&mut self, (stroke, side): Which, lock: Option<Scar>) {
        let old = &self.strokes[stroke];
        let before = self.hair.before.get_or_insert_with(|| old.clone()).clone();
        let mut new: Vec<Scar> = lock.into_iter().collect();
        if self.mirror && self.is_even_hair(&before) {
            let twins = self.twin_scars(&new);
            new.extend(twins);
            if side > 0 && new.len() > 1 {
                new.reverse();
            }
        } else {
            let mut others = before;
            others.splice(side..=side, new);
            new = others;
        }
        // One in the middle has no other side.
        let side = side.min(new.len().saturating_sub(1));
        self.strands[stroke] = self.trace(&new);
        self.strokes[stroke] = new;
        self.courses.take();
        self.hair.picked = Some((stroke, side));
        self.comb_stroke(stroke);
    }

    /// Whether a lock is in the middle or has its mirror image on the other side.
    pub(super) fn is_even_hair(&self, stroke: &[Scar]) -> bool {
        let rest = self.armature.compile();
        rest.is_ok_and(|rest| self.is_even_hair_at(&rest, stroke))
    }

    /// The same if the body at rest is known.
    pub(super) fn is_even_hair_at(&self, rest: &Field, stroke: &[Scar]) -> bool {
        match stroke {
            [lock] => lock
                .twin(&self.armature)
                .is_some_and(|twin| is_same_run(self.flesh(), lock, &twin)),
            [lock, other] => lock.twin(&self.armature).is_some_and(|twin| {
                // Exact, because one that was moved a little on purpose is another one.
                let [a, b] = [&twin, other].map(|lock| shape_of(rest, lock));
                let gaps = a.iter().zip(&b).map(|(a, b)| a.distance(*b));
                a.len() == b.len() && gaps.fold(0.0, f32::max) < 0.1 * lock.width()
            }),
            _ => false,
        }
    }

    /// Takes the picked lock out. Returns false if there is none.
    pub fn lock_delete(&mut self) -> bool {
        self.lock_release();
        let Some(picked) = self.hair.picked else {
            return false;
        };
        // Its place stays, because others are known by their number.
        self.change_lock(picked, None);
        self.hair.picked = Some(picked);
        self.keep_lock();
        self.hair.picked = None;
        true
    }

    /// Cuts a lock off at a place along it, or takes it out if that is close to the skin.
    pub fn lock_cut(&mut self, [stroke, side]: [usize; 2], along: f32) {
        self.lock_release();
        let picked = self.hair.picked.replace((stroke, side));
        if along < STUBBLE {
            self.lock_delete();
        } else {
            let lock = &self.strokes[stroke][side];
            const FINE: usize = 65;
            let run = evenly(&lock.run(self.flesh()), FINE);
            let last = (along * (FINE - 1) as f32).ceil() as usize;
            let run = evenly(&run[..=last.clamp(1, FINE - 1)], PLACES);
            let lock = lock.rerun(self.flesh(), &run);
            self.change_lock((stroke, side), lock);
            self.keep_lock();
        }
        self.hair.picked = picked.filter(|picked| self.hair.which.contains(picked));
    }

    /// What can be set about the picked lock, or the next one.
    pub fn lock_dials(&self) -> Vec<Dial> {
        if self.hair.way == HairWay::Paint {
            return self.hair_brush_dials();
        }
        if self.pulls_feathers() {
            return self.feather_dials();
        }
        if self.combs() || self.styles_hair() {
            let mut dials = vec![Dial {
                label: if self.styles_hair() {
                    "Brush size"
                } else {
                    "Size"
                }
                .to_owned(),
                value: (self.hair.comb / COMBS[1]).sqrt(),
                range: COMBS.map(|width| (width / COMBS[1]).sqrt()),
            }];
            if self.styles_hair() {
                dials.extend(self.look_dials());
            }
            return dials;
        }
        let picked = self.picked_lock();
        let (width, fill) = picked
            .and_then(|lock| Some((lock.width() / self.size, lock.brush()?.1)))
            .unwrap_or((self.hair.width, self.hair.fill));
        // Broad locks and whiskers on the same slider.
        let thick = (width / THICKEST).sqrt();
        let dial = |label: &str, value, range| Dial {
            label: label.to_owned(),
            value,
            range,
        };
        let mut dials = vec![
            dial("Thickness", thick, [0.03, 1.0]),
            dial("Fill", fill, [0.0, 1.0]),
        ];
        if let Some(lock) = picked {
            let long = length(&lock.run(self.flesh())) / self.size;
            dials.push(dial("Length", long, [0.02, long.max(1.5)]));
            dials.extend(self.look_dials());
        }
        dials
    }

    pub(super) fn picked_lock(&self) -> Option<&Scar> {
        let (stroke, side) = self.hair.picked?;
        self.strokes.get(stroke)?.get(side)
    }

    /// Changes the picked lock. The next one will be as thick and as full.
    pub fn set_lock_dial(&mut self, index: usize, value: f32) {
        if self.hair.way == HairWay::Paint {
            return self.set_hair_brush_dial(index, value);
        }
        if self.pulls_feathers() {
            return self.set_feather_dial(index, value);
        }
        if self.styles_hair() && index > 0 {
            return self.set_look_dial(index - 1, value);
        }
        if self.combs() || self.styles_hair() {
            self.hair.comb = (COMBS[1] * value * value).clamp(COMBS[0], COMBS[1]);
            return;
        }
        if index > 2 {
            return self.set_look_dial(index - 3, value);
        }
        let lock = self.picked_lock().cloned();
        let tuned = match index {
            0 => {
                self.hair.width = THICKEST * value.clamp(0.03, 1.0).powi(2);
                lock.map(|lock| lock.with_width(self.hair.width * self.size))
            }
            1 => {
                self.hair.fill = value.clamp(0.0, 1.0);
                let brush = flesh_kernel::Brush::Hair;
                lock.map(|lock| lock.with_brush(brush, self.hair.fill))
            }
            _ => lock.and_then(|lock| {
                // From how it was when the slider was grabbed, so that it can come back, and with
                // the same root.
                let side = self.hair.picked?.1;
                let first = self
                    .hair
                    .before
                    .as_ref()
                    .and_then(|before| before.get(side));
                let run = first.unwrap_or(&lock).run(self.flesh());
                let by = value.max(0.02) * self.size / length(&run).max(1e-6);
                let root = *run.first()?;
                let run: Vec<_> = run.iter().map(|p| root + (*p - root) * by).collect();
                lock.bent(self.flesh(), &run)
            }),
        };
        if let (Some(picked), Some(tuned)) = (self.hair.picked, tuned) {
            self.change_lock(picked, Some(tuned));
        }
    }

    /// Changes the picked lock, if there is one.
    pub(super) fn tune_lock(&mut self, tune: impl FnOnce(&Scar) -> Scar) {
        let tuned = self.picked_lock().map(tune);
        if let (Some(picked), Some(tuned)) = (self.hair.picked, tuned) {
            self.change_lock(picked, Some(tuned));
        }
    }

    /// Makes the picked lock or the next one thicker or thinner, or the comb wider.
    pub fn thicken_lock(&mut self, factor: f32) {
        let thick = self.lock_dials()[0].value;
        let factor = if self.hair.way != HairWay::Pull {
            factor.sqrt()
        } else {
            factor
        };
        self.set_lock_dial(0, thick * factor);
        self.lock_release();
    }
}

#[cfg(test)]
impl Hair {
    pub(super) fn set_picked(&mut self, which: Which) {
        self.picked = Some(which);
    }
}

/// Every lock has strands of its own, and keeps them.
pub(super) fn seed(stroke: usize, side: usize) -> u32 {
    (2 * stroke + side) as u32
}

/// A lock in the pose of `flesh`. `None` if what it was on is gone.
pub(super) fn hung(flesh: &Field, lock: &Scar, seed: u32) -> Option<Lock> {
    laid(flesh, lock, seed).map(|laid| laid.lock)
}

/// The bone that a lock mostly goes with.
pub(crate) fn held_by(lock: &Scar) -> Option<&str> {
    let anchors = lock.points().first()?.iter();
    let most = anchors.max_by(|a, b| a.weight.total_cmp(&b.weight))?;
    Some(&most.bone)
}

/// A lock and the place where it grows.
pub(crate) struct Grown {
    pub lock: Lock,
    pub root: Vec3,
    /// Out of the skin there.
    pub out: Vec3,
    /// Whether it grows on a hard part of the body, and not on what lies over that.
    pub is_on_part: bool,
}

pub(crate) fn laid(flesh: &Field, scar: &Scar, seed: u32) -> Option<Grown> {
    let hair = scar.hair()?;
    let (_, fill) = scar.brush()?;
    // One that belongs to a slider gets thicker with it.
    let width = scar.dose() * scar.width();
    if width <= 0.0 {
        return None;
    }
    let around = scar.around(flesh, 2.0 * width)?;
    let (seat, turn) = scar.seat(flesh)?;
    let bone = held_by(scar)?;
    let plate = flesh.plates().iter().position(|plate| *plate.name == *bone);
    let own = |p: Vec3| plate.map_or(f32::INFINITY, |plate| flesh.plate_distance(plate, p));
    let depth = own(seat);
    let is_on_part = depth.abs() < width;
    if is_on_part && around.distance(seat) < depth - width {
        // Another part covers it, such as one side of a bent joint. Nobody sees it until that
        // moves away, so it must not come out there.
        let root = (0..3).fold(seat, |p, _| p - uphill(&own, p, width) * own(p));
        let along = hair.iter().map(|p| root + turn * *p);
        let run: Vec<_> = std::iter::once(root).chain(along).collect();
        return Some(Grown {
            lock: Lock::draped(&own, &run, width, fill, scar.look(), seed),
            root,
            out: uphill(&own, root, 12.0 * width),
            is_on_part,
        });
    }
    let run = scar.run_in(flesh, &around);
    let away = |p: Vec3| around.roughly(p);
    (run.len() > 1).then(|| Grown {
        lock: Lock::draped(&away, &run, width, fill, scar.look(), seed),
        root: run[0],
        out: out_of(flesh, run[0], 12.0 * width),
        is_on_part,
    })
}

fn length(run: &[Vec3]) -> f32 {
    run.windows(2).map(|p| p[0].distance(p[1])).sum()
}

#[cfg(test)]
mod tests {
    use flesh_creature::Document;
    use flesh_kernel::{Follow, mirrored};

    use super::*;
    use crate::{Tool, studio::sculpt::tests::beast};

    const REACH: f32 = 0.013;

    fn pull(studio: &mut Studio, camera: &OrbitCamera, from: Vec3, to: Vec3) {
        let [a, b] = [from, to].map(|p| Vec2::from(camera.locate(p)));
        assert!(studio.lock_press(camera, a.to_array(), REACH));
        for i in 1..=30 {
            studio.lock_drag(camera, a.lerp(b, i as f32 / 30.0).to_array());
        }
        assert_eq!(studio.lock_release(), Pulled::Fine);
    }

    fn tips(studio: &Studio) -> Vec<Vec3> {
        let locks = studio.locks_of_hair().iter();
        locks.map(|lock| lock.points()[15].0).collect()
    }

    fn assert_even(studio: &Studio) {
        let locks = studio.locks_of_hair();
        assert_eq!(locks.len(), 2);
        for ((a, _), (b, _)) in locks[0].points().iter().zip(locks[1].points()) {
            assert!(mirrored(*a).distance(*b) < 2e-3, "{a} and {b}");
        }
    }

    /// Some hard limbs that lie close together, with short hair all over them.
    fn hairy(name: &str) -> Studio {
        let folder = std::env::temp_dir().join(format!("flesh-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("hairy.flesh");
        let limb = |name: &str, x: f32| {
            format!(
                "bone {name} {{ parent = body.points[0]
                points = [({x}, 0.1, 0), ({x}, 0.1, 0.3), ({x}, 0.1, 0.6)]
                radius = 0.05
 solid = 1
 }}\n"
            )
        };
        let limbs = [limb("a", -0.12), limb("b", 0.0), limb("c", 0.12)].concat();
        let text = format!(
            "creature hairy {{ anatomy {{
            bone body {{ points = [(0, 0, 0), (0, 0, -0.2)]
 radius = 0.08
 }}
            {limbs} }} }}"
        );
        std::fs::write(&path, text).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        let flesh = studio.flesh().clone();
        for i in 0..AT_ONCE + 60 {
            let (t, around) = (i as f32 * 0.618 % 1.0, i as f32 * 2.4);
            let axis = Vec3::new(0.12 * ((i % 3) as f32 - 1.0), 0.1, 0.02 + 0.6 * t);
            let out = Vec3::new(around.cos(), around.sin(), 0.0);
            let Some(root) = flesh.raycast(axis + out * 0.055, -out) else {
                continue;
            };
            let run = [
                root,
                root + (out + Vec3::Z) * 0.02,
                root + (out + Vec3::Z * 3.0) * 0.03,
            ];
            let lock = Scar::lock(0.006, 0.3, &flesh, &run);
            studio.strokes.extend(lock.map(|lock| vec![lock]));
        }
        studio.repose();
        assert!(studio.locks_of_hair().len() > AT_ONCE);
        studio
    }

    fn pull_limb(studio: &mut Studio, camera: &OrbitCamera) {
        let handle = studio
            .handle_named("b.1")
            .or(studio.handle_named("b.points[1]"));
        let at = studio.handles()[handle.unwrap()].position;
        let ray = |p: Vec3| (p - camera.eye()).normalize();
        studio.grab(handle.unwrap(), camera, ray(at), Tool::Pose);
        for i in 1..=4 {
            let to = at + Vec3::new(0.02, 0.01, 0.0) * i as f32;
            studio.pull(camera.eye(), ray(to), Follow::Limb);
        }
    }

    #[test]
    fn a_lock_is_laid_the_same_whether_it_looks_near_or_everywhere() {
        let mut studio = hairy("near");
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        pull_limb(&mut studio, &camera);
        let flesh = studio.flesh();
        let away = |p: Vec3| flesh.distance(p).value;
        let mut covered = 0;
        for (i, stroke) in studio.strokes.iter().enumerate() {
            let lock = &stroke[0];
            let (run, width) = (lock.run(flesh), lock.width());
            let near = hung(flesh, lock, seed(i, 0)).unwrap();
            let (seat, _) = lock.seat(flesh).unwrap();
            if away(seat) < -width && near.points()[0].0.distance(seat) < width {
                // Bent into another part, where it stays.
                covered += 1;
                continue;
            }
            let whole = Lock::draped(&away, &run, width, 0.3, lock.look(), seed(i, 0));
            for ((a, _), (b, _)) in near.points().iter().zip(whole.points()) {
                assert!(a.distance(*b) < 1e-5, "lock {i}: {a} and {b}");
            }
        }
        assert!(4 * covered < studio.strokes.len(), "{covered} are covered");
    }

    #[test]
    fn much_hair_goes_along_and_is_laid_once_the_body_keeps_still() {
        let mut studio = hairy("behind");
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        studio.hurry();
        studio.repose();
        let before = studio.locks_of_hair().to_vec();
        pull_limb(&mut studio, &camera);
        assert!(studio.is_hair_behind());
        assert_eq!(studio.locks_of_hair().len(), before.len());
        assert_ne!(studio.locks_of_hair(), before);
        studio.drop_joint();
        let start = Instant::now();
        while !studio.tend_hair() {
            assert!(start.elapsed() < Duration::from_secs(60));
            thread::sleep(Duration::from_millis(5));
        }
        assert!(!studio.is_hair_behind());
        let laid = studio.locks_of_hair().to_vec();
        let mut waiting = hairy("behind");
        waiting.pose = studio.pose.clone();
        waiting.repose();
        assert_eq!(laid, waiting.locks_of_hair());

        // The next drag starts from there, and can be hurried along.
        pull_limb(&mut studio, &camera);
        assert!(studio.is_hair_behind());
        studio.finish_hair();
        waiting.pose = studio.pose.clone();
        waiting.repose();
        assert_eq!(studio.locks_of_hair(), waiting.locks_of_hair());
    }

    #[test]
    fn turning_joints_lays_much_hair_only_when_asked_to() {
        let mut studio = hairy("turned");
        let name = |studio: &Studio| {
            let names = ["b.0", "b.points[0]"].into_iter();
            let mut names = names.filter(|name| studio.armature.find(name).is_some());
            names.next().unwrap()
        };
        let before = studio.locks_of_hair().to_vec();
        let joint = name(&studio);
        studio
            .turn_joint(joint, Quat::from_rotation_x(0.3))
            .unwrap();
        assert!(studio.is_hair_behind());
        assert_ne!(studio.locks_of_hair(), before);
        studio.finish_hair();
        let mut waiting = hairy("turned");
        waiting.pose = studio.pose.clone();
        waiting.repose();
        assert!(!waiting.is_hair_behind());
        assert_eq!(studio.locks_of_hair(), waiting.locks_of_hair());
    }

    #[test]
    fn a_lock_is_pulled_out_bent_and_deleted_on_both_sides() {
        let (mut studio, camera, _) = beast("locks");
        let root = Vec3::new(0.05, 0.03, 0.1);
        pull(&mut studio, &camera, root, Vec3::new(0.12, 0.3, 0.1));
        assert_even(&studio);
        assert!(studio.has_lock());
        let made = tips(&studio);
        assert!(made[0].y > 0.2, "{}", made[0]);
        // Hair leaves the body alone.
        assert!(studio.flesh().coat().is_none());
        assert!(studio.scars().chunks().is_empty());

        let dots = studio.lock_dots();
        let from = camera.locate(dots[3]);
        assert!(studio.lock_press(&camera, from, REACH));
        assert!(!studio.is_pulling_lock());
        for i in 1..=5 {
            studio.lock_drag(&camera, [from[0] + 0.02 * i as f32, from[1]]);
        }
        studio.lock_release();
        assert_even(&studio);
        let bent = tips(&studio);
        assert!(bent[0].x > made[0].x + 0.02, "{} {}", bent[0], made[0]);
        assert!(studio.locks_of_hair()[0].points()[0].0.distance(dots[0]) < 1e-3);

        studio.undo();
        assert!(tips(&studio)[0].distance(made[0]) < 1e-4);
        studio.redo();
        assert!(tips(&studio)[0].distance(bent[0]) < 1e-4);

        // One side alone, and from then on they are not the same.
        studio.set_mirror(false);
        let at = camera.locate(tips(&studio)[0].lerp(studio.lock_dots()[2], 0.5));
        assert!(studio.pick_lock(&camera, at, REACH));
        studio.set_lock_dial(2, 0.3);
        studio.lock_release();
        assert!(tips(&studio)[1].distance(bent[1]) < 1e-4);
        assert!(tips(&studio)[0].distance(bent[0]) > 0.01);
        assert!(studio.lock_delete());
        assert_eq!(studio.locks_of_hair().len(), 1);
        for _ in 0..4 {
            studio.undo();
        }
        assert!(studio.locks_of_hair().is_empty() && !studio.has_lock());
    }

    /// Its dials go to and fro in many small steps, and the file is closed in between.
    #[test]
    fn a_lock_that_gets_longer_and_shorter_stays_as_it_is() {
        let (mut studio, camera, path) = beast("lock-steady");
        let root = Vec3::new(0.05, 0.03, 0.1);
        pull(&mut studio, &camera, root, Vec3::new(0.12, 0.3, 0.1));
        let which = studio.hair.picked.unwrap();
        // How long a lock is goes by the size of the creature when it was opened.
        studio.save_as(&path).unwrap();
        let open = || Studio::open(Document::open(&path).unwrap()).unwrap();
        studio = open();
        let dials = [[0.31, 0.77], [0.37, 0.83], [0.913, 0.05]];
        let mut first: Option<String> = None;
        for round in 0..25 {
            studio.hair.picked = Some(which);
            for step in 0..=20 {
                let t = 1.0 - (step as f32 / 10.0 - 1.0).abs();
                for (index, [home, away]) in dials.into_iter().enumerate() {
                    studio.set_lock_dial(index, home + (away - home) * t);
                }
            }
            studio.lock_release();
            studio.save_as(&path).unwrap();
            studio = open();
            studio.hair.picked = Some(which);
            for (dial, [home, _]) in studio.lock_dials().iter().zip(dials) {
                let far = (dial.value - home).abs();
                assert!(far < 1e-3, "{round}: {} is {}", dial.label, dial.value);
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let before = first.get_or_insert_with(|| text.clone());
            assert_eq!(*before, text, "{round}");
        }
    }

    #[test]
    fn a_click_picks_and_cutting_leaves_the_rest() {
        let (mut studio, camera, _) = beast("lock-cut");
        let root = Vec3::new(0.05, 0.03, 0.1);
        pull(&mut studio, &camera, root, Vec3::new(0.12, 0.3, 0.1));
        let middle = camera.locate(studio.locks_of_hair()[0].points()[8].0);
        studio.drop_lock();
        assert!(studio.lock_press(&camera, camera.locate(root), REACH));
        assert_eq!(studio.lock_release(), Pulled::TooShort);
        assert!(studio.pick_lock(&camera, middle, REACH));
        let long = studio.lock_dials()[2].value;
        let (which, along) = studio.lock_near(&camera, middle, REACH).unwrap();
        assert!((along - 0.53).abs() < 0.05, "{along}");
        studio.lock_cut(which, along);
        assert_even(&studio);
        let left = studio.lock_dials()[2].value / long;
        assert!((left - along).abs() < 0.08, "{left} of it is left");
        studio.lock_cut(which, 0.02);
        assert!(studio.locks_of_hair().is_empty());
        studio.undo();
        studio.undo();
        assert!(
            (studio.locks_of_hair()[0].points()[8].0.distance(
                studio
                    .flesh()
                    .raycast(camera.eye(), camera.ray(0.0, 0.0))
                    .unwrap()
            ))
            .is_finite()
        );
        assert_eq!(studio.locks_of_hair().len(), 2);
    }

    #[test]
    fn hair_goes_along_when_the_body_is_posed_and_saved() {
        let (mut studio, camera, path) = beast("lock-save");
        studio.set_mirror(false);
        let arm = studio
            .handles()
            .iter()
            .map(|handle| handle.position)
            .max_by(|a, b| a.x.total_cmp(&b.x))
            .unwrap();
        let root = arm * 0.8;
        pull(&mut studio, &camera, root, root + Vec3::Y * 0.2);
        let before = tips(&studio)[0];
        let handle = studio.handles().iter().position(|h| h.position == arm);
        let at = camera.locate(arm);
        studio.grab(
            handle.unwrap(),
            &camera,
            camera.ray(at[0], at[1]),
            crate::Tool::Stretch,
        );
        for i in 1..=5 {
            let ray = camera.ray(at[0], at[1] - 0.02 * i as f32);
            studio.pull(camera.eye(), ray, Follow::Limb);
        }
        studio.drop_joint();
        let after = tips(&studio)[0];
        assert!(before.distance(after) > 0.02, "{before} {after}");
        studio.save().unwrap();
        let opened = flesh_creature::Document::open(&path).unwrap();
        let opened = Studio::open(opened).unwrap();
        assert!(tips(&opened)[0].distance(after) < 2e-3);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_lock_comes_and_goes_with_its_slider() {
        let (mut studio, camera, _) = beast("hair-slider");
        pull(&mut studio, &camera, Vec3::ZERO, Vec3::new(0.1, -0.15, 0.0));
        let thick = studio.locks_of_hair()[0].points()[4].1;
        for lock in studio.strokes.iter_mut().flatten() {
            *lock = lock.on_slider(Some("mane".into()));
            lock.set_dose(0.5);
        }
        studio.comb();
        assert!((studio.locks_of_hair()[0].points()[4].1 - 0.5 * thick).abs() < 1e-4);
        for lock in studio.strokes.iter_mut().flatten() {
            lock.set_dose(0.0);
        }
        studio.comb();
        assert!(studio.locks_of_hair().is_empty());
    }

    #[test]
    fn hair_hides_with_the_limb_it_grows_on() {
        let (mut studio, camera, _) = beast("hidden-hair");
        studio.set_mirror(false);
        let part = &studio.flesh.part("limb_left.1").unwrap().posed;
        let root = part.start().lerp(part.end(), 0.5);
        pull(&mut studio, &camera, root, root + Vec3::Y * 0.3);
        let end = studio.locks_of_hair()[0].points().last().unwrap().0;
        let near = |studio: &Studio| studio.lock_near(&camera, camera.locate(end), REACH);
        assert!(near(&studio).is_some());
        let limb = |name: &str| studio.armature.find(name).unwrap();
        let [arm, other] = ["limb_left.0", "limb_right.0"].map(limb);
        assert!(studio.isolate(&[other]));
        assert!(studio.seen_hair().is_empty() && near(&studio).is_none());
        assert!(studio.isolate(&[arm]));
        assert!(studio.seen_hair().len() == 1 && near(&studio).is_some());
        studio.show_all();
        assert_eq!(studio.seen_hair().len(), 1);
    }
}
