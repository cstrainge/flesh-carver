//! Painting hair: a drag over the skin grows locks there, which lie the way of the hand.

use std::{collections::HashSet, f32::consts::TAU};

use flesh_kernel::{Armature, Field, HairLook, Quat, Scar, Strand, Vec2, Vec3};
use rayon::prelude::*;

use super::{
    Change, Studio,
    combing::Comb,
    locks::{Grab, HairWay, PLACES, Pulled, hung, seed},
};
use crate::{
    Dial, OrbitCamera,
    hair::{out_of, pushed_out, thickness},
};

/// How wide the brush can be and how long the hair, relative to the size of the creature.
const WIDTHS: [f32; 2] = [0.02, 1.5];
const LENGTHS: [f32; 2] = [0.02, 4.0];
/// How far apart the locks are where there are the fewest and the most.
const GAPS: [f32; 2] = [0.2, 0.006];
/// Hair shorter than this has fewer places along it.
const SHORT: f32 = 0.12;
/// How far the brush goes from one dab to the next, relative to its size.
const STEP: f32 = 0.3;
const MOST_DABS: f32 = 24.0;
/// How many dabs a click is.
const CLICK: usize = 4;
/// How many locks a creature can have before the brush grows no more.
const MOST: usize = 3000;

/// The brush that paints hair. Sizes are relative to that of the creature.
#[derive(Clone, Copy)]
pub(super) struct HairBrush {
    pub width: f32,
    length: f32,
    /// From 0 to 1.
    density: f32,
    /// From 0 where it lies flat to 1 where it stands up.
    lift: f32,
    fill: f32,
}

impl Default for HairBrush {
    fn default() -> Self {
        Self {
            width: 0.2,
            length: 0.4,
            density: 0.5,
            lift: 0.2,
            fill: 0.5,
        }
    }
}

/// A stroke of the brush.
pub(super) struct Growing {
    last: Vec2,
    /// The way of the hand over the skin.
    way: Vec3,
    /// What the artist began on, where hair does not grow by itself.
    insists: Ground,
    /// How many strokes there were.
    from: usize,
    /// All strokes as they were, if this takes hair off.
    before: Option<Vec<Vec<Scar>>>,
    /// Counts all places that were tried, so that no two are the same.
    tried: u32,
    has_moved: bool,
    is_full: bool,
}

/// What the skin is like at some place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Ground {
    plate: bool,
    /// A claw or another limb that is hard all through.
    solid: bool,
    scales: bool,
    scar: bool,
}

/// What hair grows on. Many threads can look at it.
struct Soil<'a> {
    flesh: &'a Field,
    armature: &'a Armature,
    /// Where the scars run.
    strands: &'a [Vec<Strand>],
    size: f32,
    brush: HairBrush,
    look: HairLook,
}

/// A place for a lock.
struct Spot {
    at: Vec3,
    /// How far from the middle of the brush, up to 1.
    off: f32,
    /// Random numbers from 0 to 1.
    luck: [f32; 3],
}

impl Studio {
    /// How far it is from the middle of the hair brush to its edge.
    pub fn hair_brush_width(&self) -> f32 {
        self.hair.brush.width * self.size
    }

    fn soil(&self) -> Soil<'_> {
        Soil {
            flesh: self.flesh(),
            armature: &self.armature,
            strands: &self.strands,
            size: self.size,
            brush: self.hair.brush,
            look: self.hair.look,
        }
    }

    /// Puts the hair brush on the skin, to grow hair or to take it off. Returns false if there
    /// is no skin.
    pub fn hair_press(&mut self, camera: &OrbitCamera, at: [f32; 2], takes_off: bool) -> bool {
        self.drop_lock();
        let hit = self.seen().raycast(camera.eye(), camera.ray(at[0], at[1]));
        let Some(hit) = hit else {
            return false;
        };
        self.hair.grab = Some(Grab::Growing(Box::new(Growing {
            last: at.into(),
            way: Vec3::ZERO,
            insists: self.soil().ground(hit, 0.0),
            from: self.strokes.len(),
            before: takes_off.then(|| self.strokes.clone()),
            tried: self.strokes.len() as u32 * 977,
            has_moved: false,
            is_full: false,
        })));
        if takes_off {
            self.shed(camera, at.into());
        }
        true
    }

    pub(super) fn grow_on(&mut self, growing: &mut Growing, camera: &OrbitCamera, at: [f32; 2]) {
        let (from, to) = (growing.last, Vec2::from(at));
        let ray = |at: Vec2| camera.ray(at.x, at.y);
        let place = |studio: &Self, at: Vec2| studio.seen().raycast(camera.eye(), ray(at));
        let Some(here) = place(self, from).or_else(|| place(self, to)) else {
            growing.last = to;
            return;
        };
        let edge = here + camera.axes()[0] * self.hair_brush_width();
        let [a, b] = [here, edge].map(|p| Vec2::from(camera.locate(p)));
        let step = (STEP * a.distance(b)).max(1e-5);
        // The way of the hand is not clear before that.
        if from.distance(to) < 0.3 * step {
            return;
        }
        growing.last = to;
        let is_first = !std::mem::replace(&mut growing.has_moved, true);
        let dabs = (from.distance(to) / step).ceil().clamp(1.0, MOST_DABS);
        let mut before = place(self, from);
        for i in usize::from(!is_first)..=dabs as usize {
            let at = from.lerp(to, i as f32 / dabs);
            if growing.before.is_some() {
                self.shed(camera, at);
                continue;
            }
            // On the first one, where it goes from here.
            let ahead = from.lerp(to, (i as f32 + 1.0) / dabs);
            let Some(hit) = place(self, at) else {
                before = None;
                continue;
            };
            let way = match before.filter(|p| p.distance(hit) > 0.0) {
                Some(before) => hit - before,
                None => place(self, ahead).map_or(Vec3::ZERO, |ahead| ahead - hit),
            };
            // A leap to something behind an edge is not the way of the hand.
            if way.length() < 2.0 * self.hair_brush_width() {
                growing.way = growing.way.lerp(way.normalize_or_zero(), 0.4);
            }
            before = Some(hit);
            self.sprout(growing, camera, hit);
        }
    }

    /// Grows hair under the brush, where there is none yet.
    fn sprout(&mut self, growing: &mut Growing, camera: &OrbitCamera, middle: Vec3) {
        let brush = self.hair.brush;
        let width = self.hair_brush_width();
        let gap = self.size * GAPS[0] * (GAPS[1] / GAPS[0]).powf(brush.density);
        let count = (2.0 * (width / gap).powi(2)).clamp(6.0, 200.0) as u32;
        let [right, up, forward] = camera.axes();
        let eye = camera.eye();
        let from = growing.tried;
        growing.tried += count;
        let seen = self.seen();
        let insists = growing.insists;
        let soil = self.soil();
        let mut roots: Vec<Vec3> = self.hair.shown.iter().map(|l| l.points()[0].0).collect();
        // Fewer toward the edge.
        let free = |off: f32| gap * (1.0 + 1.5 * off.powi(3));
        let is_free = |roots: &[Vec3], at: Vec3, off: f32| {
            let free = free(off);
            roots.iter().all(|root| root.distance(at) >= free)
        };
        let spots: Vec<Spot> = (from..from + count)
            .into_par_iter()
            .filter_map(|i| {
                let luck = |k: u32| random(i.wrapping_mul(7).wrapping_add(k));
                let (off, turn) = (luck(0).sqrt(), TAU * luck(1));
                let aim = middle + (right * turn.cos() + up * turn.sin()) * (off * width);
                let at = seen.raycast(eye, (aim - eye).normalize())?;
                // Not on what is behind.
                let is_near = (at - middle).dot(forward).abs() < 1.5 * width;
                let is_good = is_near
                    && is_free(&roots, at, off)
                    && soil.ground(at, 0.4 * gap).allows(insists);
                is_good.then(|| Spot {
                    at,
                    off,
                    luck: [2, 3, 4].map(luck),
                })
            })
            .collect();
        let mut chosen = Vec::new();
        for spot in spots {
            if !is_free(&roots, spot.at, spot.off) {
                continue;
            }
            if self.hair.which.len() + 2 * chosen.len() >= MOST {
                growing.is_full = true;
                break;
            }
            roots.push(spot.at);
            chosen.push(spot);
        }
        let way = growing.way;
        let grown: Vec<Scar> = chosen
            .par_iter()
            .filter_map(|spot| {
                let lock = soil.sprig(spot, way, gap)?;
                (insists.solid || !soil.is_on_solid(&lock)).then_some(lock)
            })
            .collect();
        for lock in grown {
            let mut stroke = vec![lock];
            stroke.extend(self.twin_scars(&stroke));
            self.onto_layer(&mut stroke);
            let number = self.strokes.len();
            for (side, lock) in stroke.iter().enumerate() {
                if let Some(lock) = hung(self.flesh(), lock, seed(number, side)) {
                    self.hair.which.push((number, side));
                    self.hair.shown.push(lock);
                }
            }
            self.strands.push(self.trace(&stroke));
            self.strokes.push(stroke);
        }
    }

    /// Takes off the hair that grows under the brush.
    fn shed(&mut self, camera: &OrbitCamera, at: Vec2) {
        let comb = Comb::new(self, camera, at, self.hair_brush_width());
        let all = self.hair.which.iter().zip(&self.hair.shown);
        let gone = all.filter(|(_, lock)| comb.off(lock.points()[0].0).is_some());
        let mut gone: Vec<_> = gone.map(|(which, _)| *which).collect();
        if gone.is_empty() {
            return;
        }
        // The last side first, because the others move up.
        gone.sort_by(|a, b| b.cmp(a));
        for &(stroke, side) in &gone {
            if self.mirror {
                self.strokes[stroke].clear();
            } else if side < self.strokes[stroke].len() {
                self.strokes[stroke].remove(side);
            }
            self.strands[stroke] = self.trace(&self.strokes[stroke]);
        }
        let gone: HashSet<usize> = gone.into_iter().map(|(stroke, _)| stroke).collect();
        self.comb_only(|stroke| gone.contains(&stroke));
    }

    /// Lifts the hair brush, which makes one step to undo of the whole stroke.
    pub(super) fn grow_lift(
        &mut self,
        mut growing: Growing,
        camera: Option<&OrbitCamera>,
    ) -> Pulled {
        if let Some(before) = growing.before.take() {
            if before != self.strokes {
                self.changes
                    .push((self.strokes.len(), Change::Scars(before)));
                self.undone.clear();
                self.courses.take();
            }
            return Pulled::Fine;
        }
        // A click grows hair that hangs down.
        if let Some(camera) = camera.filter(|_| !growing.has_moved) {
            let ray = camera.ray(growing.last.x, growing.last.y);
            let hit = self.seen().raycast(camera.eye(), ray);
            // As often as a drag comes by each place.
            for hit in hit.into_iter().cycle().take(CLICK) {
                self.sprout(&mut growing, camera, hit);
            }
        }
        if self.strokes.len() > growing.from {
            self.undone.clear();
            self.courses.take();
            self.bundle(growing.from);
            self.comb_only(|stroke| stroke >= growing.from);
        }
        match growing.is_full {
            true => Pulled::Full,
            false => Pulled::Fine,
        }
    }

    pub(super) fn hair_brush_dials(&self) -> Vec<Dial> {
        let brush = self.hair.brush;
        let root = |label: &str, value: f32, [low, high]: [f32; 2]| Dial {
            label: label.to_owned(),
            value: (value / high).sqrt(),
            range: [(low / high).sqrt(), 1.0],
        };
        let dial = |label: &str, value| Dial {
            label: label.to_owned(),
            value,
            range: [0.0, 1.0],
        };
        vec![
            root("Size", brush.width, WIDTHS),
            root("Length", brush.length, LENGTHS),
            dial("Density", brush.density),
            dial("Stands up", brush.lift),
            dial("Fill", brush.fill),
        ]
    }

    pub(super) fn set_hair_brush_dial(&mut self, index: usize, value: f32) {
        let square = |[low, high]: [f32; 2]| (high * value * value).clamp(low, high);
        let part = value.clamp(0.0, 1.0);
        let brush = &mut self.hair.brush;
        match index {
            0 => brush.width = square(WIDTHS),
            1 => brush.length = square(LENGTHS),
            2 => brush.density = part,
            3 => brush.lift = part,
            _ => brush.fill = part,
        }
    }

    /// Whether a drag grows hair.
    pub fn paints_hair(&self) -> bool {
        self.hair.way == HairWay::Paint
    }
}

impl Soil<'_> {
    /// One lock that comes out of the skin, bends the way of the hand and then hangs down.
    fn sprig(&self, spot: &Spot, way: Vec3, gap: f32) -> Option<Scar> {
        let brush = self.brush;
        let shorter = (1.0 - 0.45 * spot.off * spot.off) * (0.85 + 0.3 * spot.luck[0]);
        let long = brush.length * self.size * shorter;
        let width = (0.75 * gap).min(0.3 * long);
        let out = out_of(self.flesh, spot.at, width);
        let way = if way.length() > 0.1 { way } else { Vec3::NEG_Y };
        let flat = (way - out * way.dot(out)).normalize_or_zero();
        let flat = Quat::from_axis_angle(out, 0.5 * (spot.luck[1] - 0.5)) * flat;
        let lift = brush.lift + 0.15 * (spot.luck[2] - 0.5);
        let goal = flat * (1.0 - lift) + out * lift;
        let mut heading = (goal + 0.4 * out).normalize_or(out);
        let places = if brush.length < SHORT { 4 } else { PLACES };
        let step = long / (places - 1) as f32;
        let mut run = vec![spot.at];
        for i in 1..places {
            let along = i as f32 / (places - 1) as f32;
            // The longer it is, the more it hangs.
            let weight = (step * i as f32 / self.size).min(1.0) * (1.0 - 0.8 * brush.lift);
            let next = goal.lerp(Vec3::NEG_Y, weight);
            heading = heading.lerp(next, 0.35).normalize_or(heading);
            let before = run[i - 1];
            let at = pushed_out(
                self.flesh,
                before + heading * step,
                0.8 * width * thickness(along),
            );
            run.push(before + (at - before).normalize_or(heading) * step);
        }
        Scar::lock(width, brush.fill, self.flesh, &run).map(|lock| lock.with_look(self.look))
    }

    /// Whether what a lock grows on is hard all through, as a claw is.
    fn is_on_solid(&self, lock: &Scar) -> bool {
        let holder = lock.points().first().and_then(|anchors| anchors.first());
        let joint = holder.and_then(|anchor| self.armature.find(&anchor.bone));
        joint.is_some_and(|joint| self.armature.is_solid(joint))
    }

    /// What there is at a place of the skin and as close to it as `around`.
    fn ground(&self, p: Vec3, around: f32) -> Ground {
        let flesh = self.flesh;
        let plate = flesh.plate_at(p).is_some();
        let out = out_of(flesh, p, 0.01 * self.size);
        let side = out.any_orthonormal_vector() * around;
        let beside = [side, -side, out.cross(side), -out.cross(side), Vec3::ZERO];
        let is_covered = |by: &Vec3| flesh.worn(p + *by).is_some_and(|worn| worn.cover > 0.3);
        let scars = self.strands.iter().flatten().flat_map(|s| s.points());
        Ground {
            plate,
            // Eyes and teeth are hard too, and there it never grows.
            solid: around == 0.0
                && Scar::lock(1.0, 0.0, flesh, &[p, p + out]).is_some_and(|l| self.is_on_solid(&l)),
            scales: beside.iter().any(is_covered),
            scar: { scars }.any(|point| point.position.distance(p) < 1.2 * point.width),
        }
    }
}

impl Ground {
    /// Whether hair grows here if the artist began on `insists`.
    fn allows(self, insists: Self) -> bool {
        (!self.plate || insists.plate)
            && (!self.solid || insists.solid)
            && (!self.scales || insists.scales)
            && (!self.scar || insists.scar)
    }
}

/// A number from 0 to 1 that looks random and is always the same for the same `i`.
fn random(i: u32) -> f32 {
    let mut x = u64::from(i)
        .wrapping_add(1)
        .wrapping_mul(0x9e37_79b9_7f4a_7c15);
    x = (x ^ x >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ x >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((x ^ x >> 31) >> 40) as f32 / (1_u32 << 24) as f32
}

#[cfg(test)]
mod tests {
    use flesh_kernel::mirrored;

    use super::*;
    use crate::studio::sculpt::tests::beast;

    fn paint(studio: &mut Studio, camera: &OrbitCamera, from: Vec3, to: Vec3, takes_off: bool) {
        let [a, b] = [from, to].map(|p| Vec2::from(camera.locate(p)));
        assert!(studio.hair_press(camera, a.to_array(), takes_off));
        for i in 1..=8 {
            studio.lock_drag(camera, a.lerp(b, i as f32 / 8.0).to_array());
        }
        studio.lock_release();
    }

    fn brushed(name: &str) -> (Studio, OrbitCamera, std::path::PathBuf) {
        let (mut studio, camera, path) = beast(name);
        studio.set_hair_way(HairWay::Paint);
        (studio, camera, path)
    }

    #[test]
    fn a_drag_grows_a_patch_that_lies_the_way_of_the_hand() {
        let (mut studio, camera, path) = brushed("grow");
        studio.set_lock_dial(1, 0.15);
        studio.set_mirror(false);
        let (from, to) = (Vec3::new(-0.05, 0.0, 0.1), Vec3::new(0.05, 0.0, 0.1));
        paint(&mut studio, &camera, from, to, false);
        let count = studio.locks_of_hair().len();
        assert!((10..400).contains(&count), "{count} locks");
        let ways = studio.locks_of_hair().iter().map(|lock| {
            let points = lock.points();
            (points[15].0 - points[0].0).normalize().x
        });
        let mean = ways.sum::<f32>() / count as f32;
        assert!(mean > 0.4, "they go {mean} along");
        let roots = |studio: &Studio| -> Vec<Vec3> {
            let locks = studio.locks_of_hair().iter();
            locks.map(|lock| lock.points()[0].0).collect()
        };
        let first = roots(&studio);
        for (i, a) in first.iter().enumerate() {
            assert!(first[..i].iter().all(|b| a.distance(*b) > 0.002));
        }
        // Over it again fills up the edges and no more than that.
        paint(&mut studio, &camera, from, to, false);
        let more = studio.locks_of_hair().len();
        assert!(more < 2 * count, "{count} and then {more}");

        // Each stroke is one step.
        studio.undo();
        assert_eq!(roots(&studio), first);
        studio.undo();
        assert!(studio.locks_of_hair().is_empty());
        studio.redo();
        assert_eq!(roots(&studio), first);

        paint(&mut studio, &camera, from, from, true);
        let left = studio.locks_of_hair().len();
        assert!(left < count && left > 0, "{left} of {count} are left");
        studio.undo();
        assert_eq!(roots(&studio), first);

        studio.save().unwrap();
        let opened = flesh_creature::Document::open(&path).unwrap();
        let opened = Studio::open(opened).unwrap();
        assert_eq!(opened.locks_of_hair().len(), count);
    }

    #[test]
    fn the_mirror_grows_both_sides_and_a_click_is_enough() {
        let (mut studio, camera, _) = brushed("grow-mirror");
        studio.set_lock_dial(0, 0.2);
        let at = camera.locate(Vec3::new(0.06, 0.0, 0.1));
        assert!(studio.hair_press(&camera, at, false));
        studio.hair_click(&camera);
        let roots: Vec<Vec3> = studio
            .strokes
            .iter()
            .flat_map(|stroke| stroke.iter().map(|lock| lock.run(&studio.flesh)[0]))
            .collect();
        assert!(roots.len() > 2);
        for root in &roots {
            let twin = mirrored(*root);
            assert!(
                roots.iter().any(|other| other.distance(twin) < 2e-3),
                "{root}"
            );
        }
        studio.undo();
        assert!(studio.locks_of_hair().is_empty());
    }

    #[test]
    fn hair_grows_around_a_scar() {
        let (mut studio, camera, _) = brushed("grow-scar");
        studio.set_mirror(false);
        let [a, b] = [-0.05, 0.05].map(|x| Vec3::new(x, 0.0, 0.1));
        let ray = |p: Vec3| {
            let [x, y] = camera.locate(p);
            camera.ray(x, y)
        };
        studio.set_brush(0.01);
        assert!(studio.press(camera.eye(), ray(a)));
        for i in 1..=10 {
            studio.drag(camera.eye(), ray(a.lerp(b, i as f32 / 10.0)));
        }
        studio.release();
        let points: Vec<_> = studio
            .strands
            .iter()
            .flatten()
            .flat_map(|s| s.points().to_vec())
            .collect();
        assert!(!points.is_empty());
        // From beside it and then over it.
        let up = Vec3::Y * 0.06;
        paint(&mut studio, &camera, a + up, b - up, false);
        let roots = |studio: &Studio| -> Vec<Vec3> {
            let locks = studio
                .strokes
                .iter()
                .flatten()
                .filter(|s| s.hair().is_some());
            locks.map(|lock| lock.run(&studio.flesh)[0]).collect()
        };
        let on_scar = |roots: Vec<Vec3>| {
            let is_on = |r: &Vec3| points.iter().any(|p| p.position.distance(*r) < p.width);
            roots.iter().filter(|r| is_on(r)).count()
        };
        assert!(roots(&studio).len() > 5);
        assert_eq!(on_scar(roots(&studio)), 0);
        // Who begins on it means it.
        studio.undo();
        paint(&mut studio, &camera, a.lerp(b, 0.5), b, false);
        assert!(on_scar(roots(&studio)) > 0);
    }

    const ARM: &str = include_str!("../../samples/arm.flesh");

    fn arm() -> Studio {
        let path = std::path::Path::new("arm.flesh");
        let document = flesh_creature::Document::create_with(path, ARM).unwrap();
        let mut studio = Studio::open_quickly(document).unwrap();
        studio.set_hair_way(HairWay::Paint);
        studio
    }

    /// Places of soft limbs that the camera sees skin at, from the left to the right.
    fn soft(studio: &Studio, camera: &OrbitCamera) -> Vec<Vec3> {
        let handles = studio.handles().iter();
        let soft = handles.filter(|h| !studio.armature.is_solid(h.joint));
        let mut soft: Vec<Vec3> = soft
            .map(|h| h.position)
            .filter(|p| {
                let [x, y] = camera.locate(*p);
                let hit = studio.flesh.raycast(camera.eye(), camera.ray(x, y));
                hit.is_some_and(|hit| !studio.soil().ground(hit, 0.0).solid)
            })
            .collect();
        soft.sort_by(|a, b| camera.locate(*a)[0].total_cmp(&camera.locate(*b)[0]));
        soft
    }

    #[test]
    fn claws_stay_bare() {
        let mut studio = arm();
        let solid = |studio: &Studio| -> Vec<Vec3> {
            let handles = studio.handles().iter();
            let solid = handles.filter(|h| studio.armature.is_solid(h.joint));
            solid.map(|h| h.position).collect()
        };
        let claws = solid(&studio);
        assert!(!claws.is_empty());
        let camera = OrbitCamera::framing(studio.flesh.bounding_sphere());
        let soft = soft(&studio, &camera);
        studio.set_lock_dial(0, 0.5);
        studio.set_lock_dial(1, 0.1);
        for claw in claws {
            let near = |a: &&Vec3, b: &&Vec3| a.distance(claw).total_cmp(&b.distance(claw));
            let from = *soft.iter().min_by(near).unwrap();
            paint(&mut studio, &camera, from, claw, false);
        }
        let hair = studio
            .strokes
            .iter()
            .flatten()
            .filter(|s| s.hair().is_some());
        let hair: Vec<_> = hair.collect();
        assert!(hair.len() > 20, "{}", hair.len());
        assert!(hair.iter().all(|lock| !studio.soil().is_on_solid(lock)));
    }

    /// Hair that is not touched stays as it is, and must be what laying it again gives.
    #[test]
    fn hair_beside_the_brush_stays_as_fresh() {
        let mut studio = arm();
        let camera = OrbitCamera::framing(studio.flesh.bounding_sphere());
        let soft = soft(&studio, &camera);
        let at = |t: f32| camera.locate(soft[(t * (soft.len() - 1) as f32) as usize]);
        for (mirror, sheds) in [(true, false), (true, true), (false, false), (false, true)] {
            studio.set_mirror(mirror);
            assert!(studio.hair_press(&camera, at(0.3), sheds));
            for i in 1..=4 {
                studio.lock_drag(&camera, at(0.3 + 0.05 * i as f32));
            }
            studio.lock_release();
            assert!(!studio.locks_of_hair().is_empty());
            let (which, shown) = (studio.hair.which.clone(), studio.hair.shown.clone());
            studio.comb();
            assert_eq!(which, studio.hair.which);
            assert!(shown == studio.hair.shown);
            studio.set_mirror(true);
            assert!(studio.hair_press(&camera, at(0.8), false));
            studio.lock_drag(&camera, at(0.9));
            studio.lock_release();
        }
    }

    /// Not a test: `cargo test --release -p flesh-viewport growing_costs -- --ignored --nocapture`.
    #[test]
    #[ignore = "it only measures"]
    fn growing_costs() {
        let mut studio = arm();
        let camera = OrbitCamera::framing(studio.flesh.bounding_sphere());
        let soft = soft(&studio, &camera);
        let [a, b] = [soft[0], soft[soft.len() - 1]].map(|p| Vec2::from(camera.locate(p)));
        let at = |t: f32| a.lerp(b, t).to_array();
        for density in [0.3, 0.6, 0.8] {
            studio.set_lock_dial(2, density);
            assert!(studio.hair_press(&camera, at(0.0), false));
            let mut worst = std::time::Duration::ZERO;
            for i in 1..=30 {
                let start = std::time::Instant::now();
                studio.lock_drag(&camera, at(i as f32 / 30.0));
                worst = worst.max(start.elapsed());
            }
            studio.lock_release();
            let start = std::time::Instant::now();
            studio.comb();
            let all = start.elapsed();
            let count = studio.locks_of_hair().len();
            println!("density {density}: {count} locks, worst step {worst:?}, all again {all:?}");
        }
    }
}
