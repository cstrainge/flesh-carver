use std::{
    f32::consts::{FRAC_PI_2, TAU},
    ops::Range,
    sync::Arc,
};

use glam::{Quat, Vec3};

use crate::{Armature, Field, Plate, capsule::square_front};

/// Steps from the middle of a plate to a corner.
const STEPS: usize = 8;
/// Tries at finding the way to a corner.
const TRIES: usize = 8;
/// Where the skin has turned this far away from the middle, a stiff plate stops
/// following it. This is the cosine.
const OVERHANG: f32 = 0.2;
/// The fewest corners of a plate, and of a rod.
const FEWEST: [usize; 2] = [3, 2];
const MOST: usize = 32;
const MOST_HOLES: usize = 12;
/// The corners of a new hole.
const ROUND: usize = 6;

/// A plate that has been lifted off the skin like a sewing pattern, to lay it down
/// somewhere else.
///
/// Every corner remembers the way there from the middle, as a walk over the resting
/// skin. So a plate goes around a limb, or lies flat on a back, and stays as big.
#[derive(Clone, Debug)]
pub struct Pattern {
    plate: Plate,
    corners: Vec<Corner>,
    /// Where each hole starts among the corners.
    holes: Vec<usize>,
    /// Where the middle is on the resting skin.
    middle: Vec3,
    /// From the pattern's frame to the world. There, z is out of the body.
    frame: Quat,
}

#[derive(Clone, Copy, Debug)]
struct Corner {
    /// Which way and how far to walk, in the pattern's frame. It has no z.
    way: Vec3,
    /// From where that ends to the corner. It is nothing for one that lies on the skin.
    off: Vec3,
    is_sharp: bool,
}

impl Pattern {
    /// Lifts a plate off a body. `flesh` is that body, compiled in any pose. `None` if the
    /// plate's bone is gone.
    pub fn of(body: &Armature, flesh: &Field, plate: &Plate) -> Option<Self> {
        let seat = body.seat_at_rest(flesh, &plate.home, plate.along)?;
        let bed = plate.bed(flesh, seat);
        let mut pattern = Self {
            middle: seat.outside(bed.middle),
            frame: (seat.turn * bed.frame).normalize(),
            corners: Vec::new(),
            holes: plate.holes.clone(),
            plate: plate.clone(),
        };
        let corners = plate.outline.iter().enumerate().map(|(i, corner)| Corner {
            is_sharp: plate.sharp.contains(&i),
            ..pattern.corner_at(flesh, seat.outside(*corner))
        });
        pattern.corners = corners.collect();
        Some(pattern)
    }

    pub fn len(&self) -> usize {
        self.corners.len()
    }

    pub fn is_empty(&self) -> bool {
        self.corners.is_empty()
    }

    /// Where the middle is on the resting skin.
    pub fn middle(&self) -> Vec3 {
        self.middle
    }

    /// The ways along the limb and around it, on the skin at the middle, at rest.
    pub fn ways(&self, flesh: &Field) -> [Vec3; 2] {
        let out = self.frame * Vec3::Z;
        let home = flesh.part(&flesh.bone_at_rest(self.middle));
        let axis = home.map_or(Vec3::Y, |home| home.rest.end() - home.rest.start());
        let along = square_front(axis.normalize_or(Vec3::Y), out);
        [along, along.cross(out)]
    }

    /// Points on the resting skin, from the middle in one direction.
    pub fn path(&self, flesh: &Field, way: Vec3, steps: usize) -> Vec<Vec3> {
        let mut walk = Walk::new(self.middle, self.frame, way);
        let mut points = vec![self.middle];
        for _ in 0..steps {
            walk.step(flesh, way.length() / steps as f32);
            points.push(walk.at);
        }
        points
    }

    /// Moves the middle over the resting skin toward a point that is not too far.
    pub fn slide_to(&mut self, flesh: &Field, to: Vec3) {
        self.middle = flesh.settle_at_rest(to);
        self.lean(flesh);
    }

    /// Walks straight over the resting skin, as far as `way` is long.
    pub fn walk(&mut self, flesh: &Field, way: Vec3) {
        let far = way.length();
        // Finer than a corner's, because this can go all the way around a limb.
        let steps = (far / 0.01).ceil().clamp(1.0, 200.0);
        let mut walk = Walk::new(self.middle, self.frame, way);
        for _ in 0..steps as usize {
            walk.step(flesh, far / steps);
            self.frame =
                (Quat::from_rotation_arc(self.frame * Vec3::Z, walk.out) * self.frame).normalize();
        }
        self.middle = walk.at;
    }

    /// Turns it on the spot, counterclockwise as seen from outside.
    pub fn turn(&mut self, angle: f32) {
        self.frame = (self.frame * Quat::from_rotation_z(angle)).normalize();
    }

    /// Makes the outline bigger or smaller. The thickness stays.
    pub fn scale(&mut self, factor: f32) {
        for corner in &mut self.corners {
            corner.way *= factor;
            corner.off *= factor;
        }
    }

    /// Where a corner is at rest.
    pub fn corner(&self, flesh: &Field, index: usize) -> Option<Vec3> {
        let corner = self.corners.get(index)?;
        Some(self.end_of(flesh, corner.way) + self.frame * corner.off)
    }

    /// Puts a corner at a point near the resting skin.
    pub fn move_corner(&mut self, flesh: &Field, index: usize, to: Vec3) {
        let corner = self.corner_at(flesh, flesh.settle_at_rest(to));
        if let Some(old) = self.corners.get_mut(index) {
            *old = Corner {
                is_sharp: old.is_sharp,
                ..corner
            };
        }
    }

    /// Makes a corner a point, or smooth again.
    pub fn sharpen(&mut self, index: usize) {
        if let Some(corner) = self.corners.get_mut(index) {
            corner.is_sharp = !corner.is_sharp;
        }
    }

    /// Puts a new corner before the one that is at `index` now. Returns false if there
    /// are enough.
    pub fn add_corner(&mut self, flesh: &Field, index: usize, at: Vec3) -> bool {
        let part = self.loop_of(index.saturating_sub(1));
        if part.len() >= MOST || index > self.corners.len() {
            return false;
        }
        let corner = self.corner_at(flesh, flesh.settle_at_rest(at));
        self.corners.insert(index, corner);
        // It goes with the one before it.
        let later = self.holes.iter_mut().filter(|start| **start >= index);
        later.for_each(|start| *start += 1);
        true
    }

    /// Whether there would be enough corners left without this one. A hole can always
    /// lose one, because in the end it closes.
    pub fn can_lose_corner(&self, index: usize) -> bool {
        let part = self.loop_of(index);
        part.start > 0 || part.len() > FEWEST[usize::from(self.plate.is_rod)]
    }

    /// Returns false if the rest would be too few.
    pub fn remove_corner(&mut self, index: usize) -> bool {
        if !self.can_lose_corner(index) || index >= self.corners.len() {
            return false;
        }
        let part = self.loop_of(index);
        if part.start > 0 && part.len() <= FEWEST[0] {
            let hole = self.holes.iter().position(|start| *start == part.start);
            return hole.is_some_and(|hole| self.close_hole(hole));
        }
        self.corners.remove(index);
        let later = self.holes.iter_mut().filter(|start| **start > index);
        later.for_each(|start| *start -= 1);
        true
    }

    /// The corners around the same hole as this one, or around the rim.
    fn loop_of(&self, index: usize) -> Range<usize> {
        let start = self.holes.iter().rev().find(|start| **start <= index);
        let end = self.holes.iter().find(|start| **start > index);
        start.copied().unwrap_or(0)..end.copied().unwrap_or(self.corners.len())
    }

    /// Makes a round hole with its middle at a point of the plate, in the plate's frame.
    /// Returns false if there is no room for one.
    pub fn punch(&mut self, at: Vec3) -> bool {
        if self.plate.is_rod || self.holes.len() >= MOST_HOLES {
            return false;
        }
        let at = at.with_z(0.0);
        let edges = self.edges();
        let room = edges.iter().map(|(_, [a, b])| {
            let along = *b - *a;
            let t = (at - *a).dot(along) / along.length_squared().max(1e-12);
            at.distance(*a + along * t.clamp(0.0, 1.0))
        });
        let rim = &self.corners[self.loop_of(0)];
        let size = rim.iter().map(|corner| corner.way.length()).sum::<f32>() / rim.len() as f32;
        let radius = (0.55 * room.fold(f32::INFINITY, f32::min)).min(0.35 * size);
        // Anything smaller is filled in by the round edge of the plate.
        if radius < 1.5 * self.plate.thickness || !self.is_on_plate(at) {
            return false;
        }
        self.holes.push(self.corners.len());
        self.corners.extend((0..ROUND).map(|i| {
            let turn = Quat::from_rotation_z(i as f32 * TAU / ROUND as f32);
            Corner {
                way: at + turn * Vec3::X * radius,
                off: Vec3::ZERO,
                is_sharp: false,
            }
        }));
        true
    }

    /// Fills a hole in. Returns false if there is none by that number.
    pub fn close_hole(&mut self, hole: usize) -> bool {
        let Some(start) = self.holes.get(hole).copied() else {
            return false;
        };
        let part = self.loop_of(start);
        self.holes.remove(hole);
        let later = self.holes.iter_mut().skip(hole);
        later.for_each(|start| *start -= part.len());
        self.corners.drain(part);
        true
    }

    /// Moves a hole in the plate, in the plate's frame.
    pub fn move_hole(&mut self, hole: usize, by: Vec3) {
        if let Some(start) = self.holes.get(hole) {
            let part = self.loop_of(*start);
            for corner in &mut self.corners[part] {
                corner.way += by.with_z(0.0);
            }
        }
    }

    /// Whether every hole is all inside the rim, and none runs into another.
    pub fn has_sound_holes(&self) -> bool {
        if self.holes.is_empty() {
            return true;
        }
        let edges = self.edges();
        let crosses = |[a, b]: [Vec3; 2], [c, d]: [Vec3; 2]| {
            let side = |p: Vec3, q: Vec3, r: Vec3| (q - p).cross(r - p).z > 0.0;
            side(a, b, c) != side(a, b, d) && side(c, d, a) != side(c, d, b)
        };
        let is_apart = edges.iter().enumerate().all(|(i, (one, edge))| {
            let rest = edges[i + 1..].iter().filter(|(other, _)| other != one);
            rest.into_iter().all(|(_, other)| !crosses(*edge, *other))
        });
        is_apart
            && self.holes.iter().all(|start| {
                let at = self.corners[*start].way;
                let own = self.loop_of(*start).start;
                let others = edges.iter().filter(|(part, _)| *part != own);
                is_within(others.map(|(_, edge)| *edge), at)
            })
    }

    /// Whether a point in the plate's frame is on the plate, and not beside it or in a
    /// hole.
    fn is_on_plate(&self, at: Vec3) -> bool {
        is_within(self.edges().into_iter().map(|(_, edge)| edge), at)
    }

    /// The edges in the plate's frame, each with the first corner of its loop.
    fn edges(&self) -> Vec<(usize, [Vec3; 2])> {
        let edge = |i: usize| {
            let part = self.loop_of(i);
            let next = if i + 1 == part.end { part.start } else { i + 1 };
            (part.start, [i, next].map(|i| self.corners[i].way))
        };
        (0..self.corners.len()).map(edge).collect()
    }

    /// The plate where the pattern is now, on the nearest bone. `flesh` is `body`,
    /// compiled in any pose.
    pub fn laid(&self, body: &Armature, flesh: &Field) -> Option<Plate> {
        let home = flesh.bone_at_rest(self.middle);
        let bone = flesh.part(&home)?.rest;
        let along = match bone.coords(self.middle).t {
            // Right at the start it would be hard to tell from the bone before.
            along if bone.length() > 0.0 => along.clamp(0.01, 1.0),
            along => along,
        };
        let seat = body.seat_at_rest(flesh, &home, along)?;
        let place =
            |corner: &Corner| seat.inside(self.end_of(flesh, corner.way) + self.frame * corner.off);
        Some(Plate {
            home,
            along,
            outline: self.corners.iter().map(place).collect(),
            sharp: (0..self.corners.len())
                .filter(|i| self.corners[*i].is_sharp)
                .collect(),
            holes: self.holes.clone(),
            ..self.plate.clone()
        })
    }

    /// Turns the frame so that its z is out of the body again.
    fn lean(&mut self, flesh: &Field) {
        let out = flesh.normal_at_rest(self.middle);
        let lean = Quat::from_rotation_arc(self.frame * Vec3::Z, out);
        self.frame = (lean * self.frame).normalize();
    }

    /// Where a walk from the middle ends.
    fn end_of(&self, flesh: &Field, way: Vec3) -> Vec3 {
        let mut walk = Walk::new(self.middle, self.frame, self.frame * way);
        for _ in 0..STEPS {
            // A rod bends with the skin all the way around.
            if !self.plate.is_rod && walk.out.dot(self.frame * Vec3::Z) < OVERHANG {
                walk.at += walk.way * way.length() / STEPS as f32;
            } else {
                walk.step(flesh, way.length() / STEPS as f32);
            }
        }
        walk.at
    }

    /// Finds the way to a corner.
    fn corner_at(&self, flesh: &Field, at: Vec3) -> Corner {
        let missed = |way: Vec3| self.frame.inverse() * (at - self.end_of(flesh, way));
        let mut way = (self.frame.inverse() * (at - self.middle)).with_z(0.0);
        let mut off = missed(way);
        for _ in 0..TRIES {
            let next = way + off.with_z(0.0);
            let now = missed(next);
            if now.length() >= off.length() {
                break;
            }
            (way, off) = (next, now);
            if off.length() < 1e-5 {
                break;
            }
        }
        Corner {
            way,
            off,
            is_sharp: false,
        }
    }
}

/// Whether a line from a point crosses the edges an odd number of times.
fn is_within(edges: impl Iterator<Item = [Vec3; 2]>, at: Vec3) -> bool {
    let crossed = edges.filter(|[a, b]| {
        let t = (at.y - a.y) / (b.y - a.y);
        (a.y > at.y) != (b.y > at.y) && at.x < a.x + (b.x - a.x) * t
    });
    crossed.count() % 2 == 1
}

/// Goes straight ahead over the resting skin.
struct Walk {
    at: Vec3,
    way: Vec3,
    out: Vec3,
}

impl Walk {
    fn new(at: Vec3, frame: Quat, way: Vec3) -> Self {
        let out = frame * Vec3::Z;
        Self {
            at,
            way: way
                .reject_from_normalized(out)
                .normalize_or(frame * Vec3::X),
            out,
        }
    }

    fn step(&mut self, flesh: &Field, far: f32) {
        self.at = flesh.settle_at_rest(self.at + self.way * far);
        let out = flesh.normal_at_rest(self.at);
        let way = if self.out.angle_between(out) < FRAC_PI_2 {
            Quat::from_rotation_arc(self.out, out) * self.way
        } else {
            self.way
        };
        self.out = out;
        self.way = way.reject_from_normalized(out).normalize_or(way);
    }
}

impl Field {
    /// The bone that a point near the resting body belongs to.
    pub fn bone_at_rest(&self, p: Vec3) -> Arc<str> {
        let bones = self.parts().iter().filter(|part| !part.is_muscle);
        let away = bones.map(|part| (part.rest.distance(p).value, &part.name));
        let nearest = away.min_by(|a, b| a.0.total_cmp(&b.0));
        nearest.map_or_else(|| "".into(), |(_, name)| name.clone())
    }

    /// Where a point on the skin in this pose is on the resting skin.
    pub fn at_rest(&self, p: Vec3) -> Vec3 {
        let p = self.settle(p);
        let weights = self.weights(p, 0.0);
        let nearest = weights.iter().max_by(|a, b| a.1.total_cmp(&b.1));
        let Some((bone, _)) = nearest else {
            return p;
        };
        let bone = bone.posed;
        let radius = p.distance(bone.start().lerp(bone.end(), bone.coords(p).t));
        // Over a joint it goes smoothly from bone to bone.
        let weights = self.weights(p, radius);
        let sum = weights
            .iter()
            .map(|(part, weight)| part.to_rest(p) * *weight);
        self.settle_at_rest(sum.sum())
    }

    /// Where a point on or near the resting skin is in this pose.
    pub fn in_pose(&self, p: Vec3) -> Vec3 {
        let home = self.part(&self.bone_at_rest(p));
        home.map_or(p, |home| home.to_posed(p))
    }

    /// The same flesh without any plates.
    pub fn bare(&self) -> Self {
        let mut bare = self.clone();
        bare.set_plates(Vec::new());
        bare
    }
}
