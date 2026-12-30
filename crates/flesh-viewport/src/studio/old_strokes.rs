//! Picking strokes of sculpting that were made before, to move, change or delete them.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use flesh_kernel::{Brush, Clay, Scar, Vec3};

use super::{Brushes, Change, Studio, sculpt::AT_ONCE, veins::is_vein};
use crate::{Deed, OrbitCamera};

/// How far from the middle of a stroke it can be picked, relative to its width.
const NEAR: f32 = 0.7;
/// How far above or below the surface it can be, because of what came on top of it later.
const BURIED: f32 = 4.0;
/// If the clay takes longer than this to follow, it does so when the hand lets go.
const PATIENCE: Duration = Duration::from_millis(150);

/// A stroke that was picked.
pub(super) struct PickedStroke {
    index: usize,
    /// The side of it that is in hand, for a stroke that is on both.
    is_other: bool,
    /// What the changes are made to, on that side.
    from: Vec<Scar>,
    /// All of it as it is now, if the creature does not have that yet.
    ahead: Option<Vec<Scar>>,
    /// All of it before the change that is being made.
    before: Option<Vec<Scar>>,
    grab: Option<Grab>,
    is_slow: bool,
}

/// The hand on a stroke.
struct Grab {
    plate: Option<Arc<str>>,
    /// Where it took hold, on the mold of the clay as it was then.
    at: Vec3,
    clay: Clay,
}

/// Where the strokes run on their molds.
pub(super) struct Course {
    stroke: usize,
    scar: usize,
    plate: Option<Arc<str>>,
    width: f32,
    points: Vec<Vec3>,
    /// A ball around all of it.
    middle: Vec3,
    reach: f32,
}

impl Course {
    /// How far off a place on the surface is, next to its width, going along the surface.
    fn away(&self, q: Vec3, out: Vec3) -> Option<f32> {
        if q.distance(self.middle) > self.reach + BURIED * self.width {
            return None;
        }
        let ends = self.points.windows(2).map(|ends| [ends[0], ends[1]]);
        let one = self.points.first().map(|only| [*only; 2]);
        let gaps = ends.chain(one).filter_map(|[a, b]| {
            let way = b - a;
            let t = (q - a).dot(way) / way.length_squared().max(1e-12);
            let gap = q - (a + way * t.clamp(0.0, 1.0));
            let up = gap.dot(out);
            let aside = (gap - out * up).length() / self.width;
            (up.abs() < BURIED * self.width && aside < NEAR).then_some(aside)
        });
        gaps.min_by(f32::total_cmp)
    }
}

impl Studio {
    /// The strokes under a ray, the closest first.
    pub fn strokes_under(&self, camera: &OrbitCamera, ray: Vec3) -> Vec<usize> {
        let found = self.courses_under(camera, ray);
        found.into_iter().map(|(stroke, _)| stroke).collect()
    }

    fn courses_under(&self, camera: &OrbitCamera, ray: Vec3) -> Vec<(usize, usize)> {
        let Some((plate, q)) = self.sculpted_at(camera, ray) else {
            return Vec::new();
        };
        let clay = self.ground(None, plate.as_deref());
        let out = clay.surface(q, 0.0).1;
        let mut courses = self.courses.borrow_mut();
        let courses = courses.get_or_insert_with(|| self.find_courses());
        let near = courses.iter().filter(|course| {
            let is_open = !self.veins.is_open || is_vein(&self.strokes[course.stroke]);
            course.plate == plate && is_open
        });
        let near = near.filter_map(|course| Some((course.away(q, out)?, course)));
        let mut near: Vec<_> = near.collect();
        // Of two that are as close, the one on top.
        near.sort_by(|(a, x), (b, y)| a.total_cmp(b).then(y.stroke.cmp(&x.stroke)));
        let mut found: Vec<(usize, usize)> = Vec::new();
        for (_, course) in near {
            if found.iter().all(|(stroke, _)| *stroke != course.stroke) {
                found.push((course.stroke, course.scar));
            }
        }
        found
    }

    /// The plate that a ray meets, if it is one, and where that is on the mold of the clay.
    fn sculpted_at(&self, camera: &OrbitCamera, ray: Vec3) -> Option<(Option<Arc<str>>, Vec3)> {
        let hit = self.seen().raycast(camera.eye(), ray)?;
        let plate = self.sculpted_plate(hit);
        if plate.is_none() && self.flesh().is_hard_at(hit) {
            return None;
        }
        let q = self.on_mold(None, plate.as_deref(), hit)?;
        Some((plate, q))
    }

    fn find_courses(&self) -> Vec<Course> {
        let strokes = self.strokes.iter().enumerate();
        let scars = strokes.flat_map(|(stroke, scars)| {
            let scars = scars.iter().enumerate();
            scars.map(move |(i, scar)| (stroke, i, scar))
        });
        let courses = scars.filter_map(|(stroke, i, scar)| {
            if !self.is_worked_on(scar) || scar.dose() == 0.0 {
                return None;
            }
            let plate = self.plate_of(scar);
            let points = self.ground(None, plate.as_deref()).course(scar);
            let bound = |pick: fn(Vec3, Vec3) -> Vec3| points.iter().copied().reduce(pick);
            let middle = bound(Vec3::min)?.midpoint(bound(Vec3::max)?);
            let away = points.iter().map(|q| q.distance(middle));
            Some(Course {
                stroke,
                scar: i,
                width: self.ground(None, plate.as_deref()).fitted(scar).width(),
                middle,
                reach: away.fold(0.0, f32::max),
                plate,
                points,
            })
        });
        courses.collect()
    }

    /// The plate that a stroke is on.
    pub(super) fn plate_of(&self, scar: &Scar) -> Option<Arc<str>> {
        let anchor = scar.points().first()?.first()?;
        self.flesh
            .plate(&anchor.bone)
            .map(|plate| plate.name.clone())
    }

    /// Picks the stroke under a ray, and the next one below it if that is picked already.
    /// Returns whether there is one.
    pub fn pick_stroke(&mut self, camera: &OrbitCamera, ray: Vec3) -> bool {
        let found = self.courses_under(camera, ray);
        let last = self.picked_stroke.as_ref().map(|picked| picked.index);
        let last = found.iter().position(|(stroke, _)| Some(*stroke) == last);
        let next = last.map_or(0, |i| (i + 1) % found.len().max(1));
        self.take_stroke(found.get(next).copied())
    }

    fn take_stroke(&mut self, found: Option<(usize, usize)>) -> bool {
        self.picked_stroke = found.map(|(index, scar)| {
            let side = self.half_of(index, scar);
            PickedStroke {
                index,
                is_other: side.start > 0,
                from: self.as_big_as_now(&self.strokes[index][side]),
                ahead: None,
                before: None,
                grab: None,
                is_slow: false,
            }
        });
        if let Some(picked) = &self.picked_stroke {
            let mut without = self.strokes.clone();
            without[picked.index].clear();
            let is_known = match self.plate_of(&picked.from[0]) {
                Some(_) => true,
                None => {
                    let rest = self.resting_shape();
                    self.clay.is_behind(&rest, &without).is_some()
                }
            };
            if !is_known && !self.has_recalled {
                self.has_recalled = true;
                self.recall();
            }
        }
        self.picked_stroke.is_some()
    }

    /// Lets go of the stroke that was picked.
    pub fn drop_stroke(&mut self) {
        self.stroke_release();
        self.picked_stroke = None;
    }

    pub fn has_stroke(&self) -> bool {
        self.picked_stroke.is_some()
    }

    /// The brush, the width and the strength of the stroke that was picked. Below zero it digs.
    pub fn stroke_look(&self) -> Option<(Brush, f32, f32)> {
        let scar = self.stroke_in_hand()?.first()?;
        let (_, strength) = scar.brush()?;
        let brush = brush_of(scar)?;
        let plate = self.plate_of(scar);
        let width = self.ground(None, plate.as_deref()).fitted(scar).width();
        Some((brush, width / self.size, strength))
    }

    /// Strokes on limbs that may have become thicker or thinner since.
    fn as_big_as_now(&self, stroke: &[Scar]) -> Vec<Scar> {
        let fitted = stroke.iter().map(|scar| {
            let plate = self.plate_of(scar);
            let clay = self.ground(None, plate.as_deref());
            clay.fitted(scar).into_owned()
        });
        fitted.collect()
    }

    /// The same strokes, which go by how thick the limbs are where they are now.
    fn measured(&self, stroke: &[Scar]) -> Vec<Scar> {
        let measured = stroke.iter().map(|scar| {
            let plate = self.plate_of(scar);
            self.ground(None, plate.as_deref()).measured(scar)
        });
        measured.collect()
    }

    /// The whole stroke as it will be.
    fn stroke_in_hand(&self) -> Option<&Vec<Scar>> {
        let picked = self.picked_stroke.as_ref()?;
        let ahead = picked.ahead.as_ref();
        ahead.or_else(|| self.strokes.get(picked.index))
    }

    /// Where a stroke runs over the creature, or the one that was picked. There is a line for
    /// each stretch.
    pub fn stroke_lines(&self, stroke: Option<usize>) -> Vec<Vec<Vec3>> {
        let scars = match stroke {
            Some(stroke) => self.strokes.get(stroke),
            None => self.stroke_in_hand(),
        };
        let lines = scars.into_iter().flatten().map(|scar| {
            let places = scar.places(self.flesh());
            places.into_iter().flatten().collect()
        });
        lines.filter(|line: &Vec<_>| !line.is_empty()).collect()
    }

    /// Takes hold of the stroke that was picked, if the ray meets it. Returns false if not.
    pub fn stroke_press(&mut self, camera: &OrbitCamera, ray: Vec3) -> bool {
        let Some(picked) = &self.picked_stroke else {
            return false;
        };
        let under = self.courses_under(camera, ray);
        let Some((_, scar)) = under.into_iter().find(|(i, _)| *i == picked.index) else {
            return false;
        };
        let Some((plate, at)) = self.sculpted_at(camera, ray) else {
            return false;
        };
        // The side that the hand is on.
        let side = self.half_of(picked.index, scar);
        let clay = self.ground(None, plate.as_deref()).clone();
        let from = self.as_big_as_now(&self.strokes[picked.index][side.clone()]);
        let picked = self.picked_stroke.as_mut().expect("it is there");
        picked.is_other = side.start > 0;
        picked.from = from;
        picked.grab = Some(Grab { plate, at, clay });
        true
    }

    /// Takes the stroke to where a ray meets the skin.
    pub fn stroke_drag(&mut self, camera: &OrbitCamera, ray: Vec3) {
        let to = self.sculpted_at(camera, ray);
        let grab = self.picked_stroke.as_ref();
        let grab = grab.and_then(|picked| Some((picked.grab.as_ref()?, &picked.from)));
        let (Some((plate, to)), Some((grab, from))) = (to, grab) else {
            return;
        };
        if plate != grab.plate {
            return;
        }
        if plate.is_none() && is_vein(from) {
            let (clay, picked, at) = (grab.clay.clone(), from[0].clone(), grab.at);
            return self.bend_veins(&clay, &picked, at, to);
        }
        let slide = |scar| grab.clay.slide(scar, grab.at, to);
        let moved = from.iter().map(slide).collect();
        self.change_stroke(moved);
    }

    /// Does the stroke that was picked with another brush, as wide as this and as strong.
    /// Below zero it digs. What was pulled stays pulled.
    pub fn stroke_tune(&mut self, brush: Brush, width: f32, strength: f32) {
        let Some(picked) = &self.picked_stroke else {
            return;
        };
        let width = width * self.size;
        // A vein stays thinner toward its end.
        let bigger = width / picked.from[0].width();
        let tuned = picked.from.iter().map(|scar| {
            let plate = self.plate_of(scar);
            let width = scar.width() * bigger;
            let own = brush_of(scar).unwrap_or(brush);
            let can_be = Deed::kind(own) == Deed::kind(brush);
            // Plates do not wrinkle, and have no bones.
            let is_for_skin = matches!(brush, Brush::Folds | Brush::Bone);
            let can_be = can_be && (!is_for_skin || plate.is_none());
            let scar = if (scar.width() - width).abs() < 1e-6 * width {
                scar.clone()
            } else {
                self.ground(None, plate.as_deref()).resized(scar, width)
            };
            // The way that something was turned is no strength.
            let strength = match scar.brush() {
                Some((Brush::Twist, own)) => own,
                _ => strength,
            };
            let brush = if can_be { brush } else { own };
            if scar.recipe().is_none() {
                return scar.with_brush(brush, strength);
            }
            if brush == own {
                return scar.with_brush(Brush::Own, strength);
            }
            // The program has the others too, and they do the same.
            let tapers = scar.recipe().is_some_and(|own| !own.names().is_empty());
            scar.with_brush(brush, strength).with_taper(tapers)
        });
        self.change_stroke(tuned.collect());
    }

    /// Ends a change to the stroke that was picked, which is one step to undo.
    pub fn stroke_release(&mut self) {
        self.veins_release();
        let Some(picked) = &mut self.picked_stroke else {
            return;
        };
        picked.grab = None;
        picked.is_slow = false;
        let index = picked.index;
        if let Some(ahead) = picked.ahead.take() {
            self.strokes[index] = ahead;
            self.repose();
        }
        let before = self.picked_stroke.as_mut().and_then(|p| p.before.take());
        if let Some(before) = before.filter(|before| *before != self.strokes[index]) {
            let change = Change::Stroke(index, before);
            self.did(change);
        }
        self.find_stroke_again();
    }

    /// Takes the stroke that was picked out. With the mirror off, the other side of it
    /// stays. Returns false if none was picked.
    pub fn stroke_delete(&mut self) -> bool {
        self.stroke_release();
        let Some(picked) = &self.picked_stroke else {
            return false;
        };
        let index = picked.index;
        let side = self.half_of(index, if picked.is_other { usize::MAX } else { 0 });
        if is_vein(&self.strokes[index]) && self.plate_of(&self.strokes[index][0]).is_none() {
            self.picked_stroke = None;
            self.delete_vein(index, side);
            return true;
        }
        let mut left = self.strokes[index].clone();
        if self.mirror {
            left.clear();
        } else {
            left.drain(side);
        }
        // Its place stays, because others are known by their number.
        let before = std::mem::replace(&mut self.strokes[index], left);
        let change = Change::Stroke(index, before);
        self.did(change);
        self.picked_stroke = None;
        self.repose();
        true
    }

    /// After undo and the like: what was picked may be another one, or gone.
    pub(super) fn find_stroke_again(&mut self) {
        let Some(picked) = &mut self.picked_stroke else {
            return;
        };
        let stroke = self.strokes.get(picked.index);
        let count = stroke.map_or(0, Vec::len);
        let scar = if picked.is_other {
            count.saturating_sub(1)
        } else {
            0
        };
        let index = picked.index;
        if count == 0 || !self.is_worked_on(&self.strokes[index][0]) {
            self.picked_stroke = None;
            return;
        }
        let side = self.half_of(index, scar);
        let from = self.strokes[index][side].to_vec();
        if let Some(picked) = &mut self.picked_stroke {
            picked.from = from;
            picked.ahead = None;
        }
    }

    /// Puts something else in the place of the side that is in hand, and with the mirror on,
    /// of the other side too.
    fn change_stroke(&mut self, side: Vec<Scar>) {
        let Some(picked) = &self.picked_stroke else {
            return;
        };
        let index = picked.index;
        let old = &self.strokes[index];
        let last = if picked.is_other { old.len() - 1 } else { 0 };
        let place = self.half_of(index, last);
        let mut stroke = self.measured(&side);
        if self.mirror && self.is_even(old) {
            let twins = self.twin_scars(&stroke);
            stroke.extend(self.measured(&twins));
            if picked.is_other && stroke.len() == old.len() {
                stroke.rotate_right(place.start);
            }
        } else {
            stroke.splice(0..0, old[..place.start].iter().cloned());
            stroke.extend(old[place.end..].iter().cloned());
        }
        let waits = picked.is_slow || self.has_far_to_go(index, &stroke);
        let picked = self.picked_stroke.as_mut().expect("it is there");
        if picked.before.is_none() {
            picked.before = Some(self.strokes[index].clone());
        }
        if waits {
            picked.ahead = Some(stroke);
            return;
        }
        picked.ahead = None;
        let begun = Instant::now();
        self.strokes[index] = stroke;
        self.repose();
        let is_slow = self.in_background && begun.elapsed() > PATIENCE;
        if let Some(picked) = &mut self.picked_stroke {
            picked.is_slow = is_slow;
        }
    }

    /// Whether too much lies on top of a stroke to do all of that at once.
    fn has_far_to_go(&mut self, index: usize, stroke: &[Scar]) -> bool {
        if !self.in_background || stroke.iter().any(|scar| self.plate_of(scar).is_some()) {
            return false;
        }
        let rest = self.resting_shape();
        let old = std::mem::replace(&mut self.strokes[index], stroke.to_vec());
        let behind = self.clay.is_behind(&rest, &self.strokes);
        self.strokes[index] = old;
        behind.is_none_or(|behind| behind > AT_ONCE)
    }
}

/// The brush of a stroke. One that the Sculpt extension did goes by the name of its brush.
pub(super) fn brush_of(scar: &Scar) -> Option<Brush> {
    let (brush, _) = scar.brush()?;
    let Some(recipe) = scar.recipe() else {
        return Some(brush);
    };
    let name = recipe.name().strip_prefix("sculpt-");
    let name = name.map(|name| name.split('-').next().unwrap_or(name));
    let is_it =
        |brush: &Brush| name.is_some_and(|name| format!("{brush:?}").to_lowercase() == name);
    Some(Brushes::ALL.into_iter().find(is_it).unwrap_or(brush))
}

#[cfg(test)]
mod tests {
    use flesh_creature::Document;

    use super::*;
    use crate::studio::sculpt::tests::{beast, gap, stroke};

    fn toward(camera: &OrbitCamera, p: Vec3) -> Vec3 {
        let [x, y] = camera.locate(p);
        camera.ray(x, y)
    }

    fn lift(studio: &Studio, bare: &Studio, x: f32, y: f32) -> f32 {
        let [a, b] = [studio, bare].map(|studio| {
            let hit = studio.flesh().raycast(Vec3::new(x, y, 5.0), -Vec3::Z);
            let mut hit = hit.expect("it is there");
            // A ray stops a little before the skin, now more and now less.
            for _ in 0..8 {
                hit.z -= studio.flesh().distance(hit).value;
            }
            hit.z
        });
        a - b
    }

    /// How far the skin came out all over a patch on one side.
    fn patch(studio: &Studio, bare: &Studio, side: f32) -> Vec<f32> {
        let places = (0..49).map(|i| ((i % 7) as f32 - 3.0, (i / 7) as f32 - 3.0));
        let lift = |(x, y): (f32, f32)| lift(studio, bare, side * (0.04 + 0.006 * x), 0.006 * y);
        places.map(lift).collect()
    }

    fn apart(a: &[f32], b: &[f32]) -> f32 {
        let gaps = a.iter().zip(b).map(|(a, b)| (a - b).abs());
        gaps.fold(0.0, f32::max)
    }

    #[test]
    fn flesh_is_dragged_the_same_on_both_sides_and_from_a_file() {
        for (brush, digs) in [
            (Brush::Tug, false),
            (Brush::Twist, false),
            (Brush::Swell, false),
            (Brush::Swell, true),
        ] {
            let (mut studio, camera, path) = beast(&format!("grabs-{brush:?}-{digs}"));
            studio.save().unwrap();
            let bare = Studio::open(Document::open(&path).unwrap()).unwrap();
            // A ridge, or a twist would not show.
            studio.set_brushes(studio.brushes().with(Brush::Clay, 0.04, 1.0));
            let ends = [0.018, -0.018].map(|y| Vec3::new(0.04, y, 0.12));
            stroke(&mut studio, &camera, ends[0], ends[1], false);
            let ridge = patch(&studio, &bare, 1.0);

            studio.set_brushes(studio.brushes().with(brush, 0.09, 0.5));
            let at = Vec3::new(0.04, 0.002, 0.12);
            assert!(studio.sculpt_press(&camera, toward(&camera, at), false, digs));
            for i in 1..=4 {
                let to = at + Vec3::X * 0.004 * i as f32;
                studio.sculpt_drag(camera.eye(), toward(&camera, to));
            }
            studio.sculpt_release();
            let [right, left] = [1.0, -1.0].map(|side| patch(&studio, &bare, side));
            let much = apart(&right, &ridge);
            assert!(much > 1e-3, "{brush:?} {much}");
            let off = apart(&right, &left);
            assert!(off < 0.05 * much, "{brush:?} {digs} {off} {much}");
            let sum = |heights: &[f32]| heights.iter().sum::<f32>();
            if brush == Brush::Swell {
                assert_eq!(sum(&right) > sum(&ridge), !digs, "{digs}");
            }

            // Another width does not turn it the other way.
            assert!(studio.pick_stroke(&camera, toward(&camera, at)));
            let (own, width, strength) = studio.stroke_look().unwrap();
            assert_eq!(own, brush);
            studio.stroke_tune(own, width, strength.abs() * if digs { -1.0 } else { 1.0 });
            studio.stroke_release();
            assert!(apart(&patch(&studio, &bare, -1.0), &left) < 1e-4);

            studio.save().unwrap();
            let again = Studio::open(Document::open(&path).unwrap()).unwrap();
            assert!(gap(studio.flesh(), again.flesh()) < 2e-3, "{brush:?}");
            std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
        }
    }

    #[test]
    fn an_old_stroke_is_moved_tuned_and_deleted_on_both_sides() {
        let (mut studio, camera, path) = beast("old-strokes");
        studio.save().unwrap();
        let bare = Studio::open(Document::open(&path).unwrap()).unwrap();
        let mut brushes = studio.brushes();
        brushes.set_width(0.03);
        studio.set_brushes(brushes);
        let [a, b] = [0.035, 0.045].map(|x| Vec3::new(x, 0.03, 0.12));
        stroke(&mut studio, &camera, a, b, false);
        // This one lies on the end of it, and another one far away.
        stroke(&mut studio, &camera, b, b - Vec3::Y * 0.01, true);
        stroke(
            &mut studio,
            &camera,
            Vec3::Y * -0.05,
            Vec3::Y * -0.06,
            false,
        );
        let before = studio.flesh().clone();
        let count = studio.strokes.len();

        let at = Vec3::new(0.036, 0.03, 0.12);
        assert_eq!(studio.strokes_under(&camera, toward(&camera, at))[0], 0);
        assert!(!studio.pick_stroke(&camera, toward(&camera, Vec3::Y * 5.0)));
        assert!(studio.pick_stroke(&camera, toward(&camera, at)));
        assert_eq!(studio.stroke_lines(None).len(), 2);

        // By hand, a little at a time.
        assert!(studio.stroke_press(&camera, toward(&camera, at)));
        for i in 1..=5 {
            let to = at - Vec3::Y * 0.012 * i as f32;
            studio.stroke_drag(&camera, toward(&camera, to));
        }
        studio.stroke_release();
        assert_eq!(studio.strokes.len(), count);
        for side in [1.0, -1.0] {
            let there = lift(&studio, &bare, side * 0.036, -0.03);
            let here = lift(&studio, &bare, side * 0.036, 0.034);
            assert!(there > 0.1 * studio.sculpt_width(), "{side} {there}");
            assert!(here < 0.3 * there, "{side} {here} {there}");
        }
        let moved = studio.flesh().clone();
        studio.undo();
        assert!(gap(studio.flesh(), &before) < 1e-4);
        studio.redo();
        assert!(gap(studio.flesh(), &moved) < 1e-4);

        // The other way up.
        let (brush, width, strength) = studio.stroke_look().unwrap();
        assert_eq!(brush, Brush::Clay);
        studio.stroke_tune(brush, 1.5 * width, 0.5 * strength);
        studio.stroke_tune(Brush::Inflate, 1.5 * width, -strength);
        studio.stroke_release();
        assert!(lift(&studio, &bare, -0.036, -0.03) < 0.0);
        // What was pulled is something else.
        studio.stroke_tune(Brush::Move, 1.5 * width, -strength);
        assert_eq!(studio.stroke_look().unwrap().0, Brush::Inflate);
        studio.stroke_release();

        studio.save().unwrap();
        let mut again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert!(gap(studio.flesh(), again.flesh()) < 2e-3);
        // Both sides are still known to belong together.
        let at = Vec3::new(-0.036, -0.03, 0.12);
        assert!(again.pick_stroke(&camera, toward(&camera, at)));
        again.set_mirror(true);
        assert!(again.stroke_delete());
        assert!(!again.stroke_delete());
        for side in [1.0, -1.0] {
            assert!(lift(&again, &bare, side * 0.036, -0.03).abs() < 1e-5);
        }
        again.undo();
        assert!(gap(studio.flesh(), again.flesh()) < 2e-3);

        // With the mirror off, a side is on its own.
        again.set_mirror(false);
        assert!(again.pick_stroke(&camera, toward(&camera, at)));
        assert!(again.stroke_delete());
        assert!(lift(&again, &bare, -0.036, -0.03).abs() < 1e-5);
        assert!(lift(&again, &bare, 0.036, -0.03) < 0.0);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn changes_under_many_strokes_come_in_the_background() {
        let (mut studio, camera, path) = beast("old-strokes-later");
        for i in 0..8 {
            let from = Vec3::new(0.02 + 0.003 * i as f32, 0.02, 0.12);
            stroke(&mut studio, &camera, from, from - Vec3::Y * 0.03, false);
        }
        studio.save().unwrap();
        let mut studio = Studio::open_quickly(Document::open(&path).unwrap()).unwrap();
        let wait = |studio: &mut Studio| {
            studio.tend_clay();
            while studio.is_remaking() {
                std::thread::sleep(Duration::from_millis(5));
                studio.tend_clay();
            }
        };
        wait(&mut studio);
        let at = toward(&camera, Vec3::new(0.021, 0.0, 0.12));
        assert!(studio.pick_stroke(&camera, at));
        let index = studio.picked_stroke.as_ref().unwrap().index;
        let old = studio.strokes[index].clone();
        assert!(studio.stroke_press(&camera, at));
        studio.stroke_drag(&camera, toward(&camera, Vec3::new(0.021, -0.05, 0.12)));
        // Only its line moves until the hand lets go.
        assert_eq!(studio.strokes[index], old);
        studio.stroke_release();
        assert_ne!(studio.strokes[index], old);
        assert!(studio.is_remaking() || studio.is_clay_due);
        wait(&mut studio);
        assert!(!studio.is_catching_up());
        studio.save().unwrap();
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert!(gap(studio.flesh(), again.flesh()) < 2e-3);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
