use std::{
    f32::consts::{FRAC_PI_2, TAU},
    ops::Range,
    sync::Arc,
};

use glam::{Quat, Vec3};

use crate::{Armature, Field, Plate, Spot, capsule::square_front};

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
    /// The plate's lift in that frame.
    lift: Vec3,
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
            lift: bed.frame.inverse() * plate.lift,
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

    /// Lifts points off the resting skin, to move them over it together. They bend with
    /// it all the way around. `None` if there are none.
    pub fn over(flesh: &Field, points: &[Vec3]) -> Option<Self> {
        let sum: Vec3 = points.iter().sum();
        Self::around(flesh, sum / points.len().max(1) as f32, points)
    }

    /// The same, turning and growing around a place near the skin.
    pub fn around(flesh: &Field, middle: Vec3, points: &[Vec3]) -> Option<Self> {
        let middle = flesh.settle_at_rest(middle);
        let out = flesh.normal_at_rest(middle);
        // Only its corners matter.
        let plate = Plate {
            name: "".into(),
            home: "".into(),
            along: 0.0,
            outline: Vec::new(),
            sharp: Vec::new(),
            holes: Vec::new(),
            dome: 0.0,
            lift: Vec3::ZERO,
            is_rod: true,
            thickness: 0.0,
            depth: 0.0,
            stretches: false,
            raw: 0.0,
            swell: 0.0,
            loose: 0.0,
            ride: None,
            sink: 0.0,
            color: crate::Stuff::Plate.shown(),
            shine: 0.0,
        };
        let mut pattern = Self {
            middle,
            frame: Quat::from_rotation_arc(Vec3::Z, out),
            lift: Vec3::ZERO,
            corners: Vec::new(),
            holes: Vec::new(),
            plate,
        };
        let corners = points.iter().map(|p| pattern.corner_at(flesh, *p));
        pattern.corners = corners.collect();
        (!points.is_empty()).then_some(pattern)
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

    /// The angle of a direction of the world on the pattern, counterclockwise as seen from
    /// outside. It only changes when the pattern turns under it.
    pub fn heading(&self, way: Vec3) -> f32 {
        let way = self.frame.inverse() * way;
        way.y.atan2(way.x)
    }

    /// How long it is in a direction of the world, edge to edge.
    pub fn extent(&self, way: Vec3) -> f32 {
        let way = (self.frame.inverse() * way)
            .with_z(0.0)
            .normalize_or(Vec3::Y);
        let along = self.corners.iter().map(|corner| corner.way.dot(way));
        let [low, high] = along.fold([f32::INFINITY, f32::NEG_INFINITY], |[low, high], x| {
            [low.min(x), high.max(x)]
        });
        high - low + 2.0 * self.plate.thickness
    }

    /// The same plate at another place of a [`Row`](crate::Row). `first` is the place of
    /// this one. `lift` is how steep its far edge stands up.
    pub fn repeated(&self, first: &Spot, spot: &Spot, lift: f32) -> Self {
        let mut pattern = self.clone();
        pattern.middle = spot.at;
        pattern.frame = (spot.turn * first.turn.inverse() * self.frame).normalize();
        pattern.scale(spot.size);
        pattern.plate.thickness *= spot.size;
        pattern.lift = pattern.frame.inverse() * (spot.turn * Vec3::Y * lift);
        pattern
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

    /// Cuts a plate in two, straight from one corner of the rim to another. `None` if they
    /// are next to each other, or if the cut would leave the plate or go into a hole.
    pub fn split(&self, from: usize, to: usize) -> Option<[Self; 2]> {
        let rim = self.loop_of(0);
        let (a, b) = (from.min(to), from.max(to));
        if self.plate.is_rod || b >= rim.end || b - a < 2 || a + rim.end - b < 2 {
            return None;
        }
        let cut = [self.corners[a].way, self.corners[b].way];
        let along = (cut[1] - cut[0]).normalize_or(Vec3::Y);
        // Whatever starts at an end of the cut only touches it.
        let inner = [cut[0].lerp(cut[1], 0.01), cut[1].lerp(cut[0], 0.01)];
        let edges = self.edges();
        if !self.is_on_plate(cut[0].midpoint(cut[1]))
            || edges
                .iter()
                .any(|(_, edge)| crossing(inner, *edge).is_some())
        {
            return None;
        }
        let area = around(&self.corners[rim.clone()]).map(|[a, b]| a.cross(b).z);
        let turns = area.sum::<f32>().signum();
        // The edge of a plate is round and as thick as the plate, so both step back.
        let aside = Vec3::Z.cross(along) * turns * 1.3 * self.plate.thickness;
        let piece = |own: Vec<usize>, aside: Vec3| {
            let mut corners: Vec<_> = own.iter().map(|i| self.corners[*i]).collect();
            let last = corners.len() - 1;
            for end in [0, last] {
                corners[end].way += aside;
                corners[end].is_sharp = true;
            }
            let mut piece = Self {
                corners,
                holes: Vec::new(),
                ..self.clone()
            };
            let rim = piece.corners.clone();
            for start in &self.holes {
                let hole = self.loop_of(*start);
                if is_within(around(&rim), self.corners[*start].way) {
                    piece.holes.push(piece.corners.len());
                    piece.corners.extend_from_slice(&self.corners[hole]);
                }
            }
            piece
        };
        // Going around, the first is on the right of the cut and the second on the left.
        let first = piece((a..=b).collect(), -aside);
        let second = piece((b..rim.end).chain(0..=a).collect(), aside);
        let are_sound = [&first, &second]
            .iter()
            .all(|piece| is_simple(&piece.corners[piece.loop_of(0)]) && piece.has_sound_holes());
        are_sound.then_some([first, second])
    }

    /// Makes one plate of this and another that lies over it or beside it. It keeps the
    /// looks of this one. `None` if they are too far apart.
    pub fn joined(&self, flesh: &Field, other: &Self) -> Option<Self> {
        if self.plate.is_rod || other.plate.is_rod {
            return None;
        }
        let corners = (0..other.corners.len()).map(|i| {
            let at = other.corner(flesh, i)?;
            Some(Corner {
                is_sharp: other.corners[i].is_sharp,
                ..self.corner_at(flesh, at)
            })
        });
        let corners: Vec<_> = corners.collect::<Option<_>>()?;
        let own = counterclockwise(self.corners[self.loop_of(0)].to_vec());
        let added = counterclockwise(corners[other.loop_of(0)].to_vec());
        let near = 4.0 * self.plate.thickness.max(other.plate.thickness);
        let mut rim = union(&own, &added).or_else(|| bridged(&own, &added, near))?;
        while rim.len() > MOST {
            let matters = |i: &usize| {
                let n = rim.len();
                let [before, at, after] = [i + n - 1, *i, i + 1].map(|i| rim[i % n].way);
                (before - at).cross(after - at).length()
            };
            let least = (0..rim.len()).min_by(|a, b| matters(a).total_cmp(&matters(b)));
            rim.remove(least?);
        }
        if !is_simple(&rim) {
            return None;
        }
        let mut joined = Self {
            corners: rim,
            holes: Vec::new(),
            ..self.clone()
        };
        let holes = self
            .holes
            .iter()
            .map(|start| &self.corners[self.loop_of(*start)]);
        let more = other
            .holes
            .iter()
            .map(|start| &corners[other.loop_of(*start)]);
        for hole in holes.chain(more).take(MOST_HOLES) {
            joined.holes.push(joined.corners.len());
            joined.corners.extend_from_slice(hole);
        }
        joined.has_sound_holes().then_some(joined)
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
        let is_apart = edges.iter().enumerate().all(|(i, (one, edge))| {
            let rest = edges[i + 1..].iter().filter(|(other, _)| other != one);
            rest.into_iter()
                .all(|(_, other)| crossing(*edge, *other).is_none())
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
        let bone = &flesh.part(&home)?.rest;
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
            lift: seat.turn.inverse() * (self.frame * self.lift),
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

/// Whether two edges cross, seen from above, and how far along both.
fn crossing([a, b]: [Vec3; 2], [c, d]: [Vec3; 2]) -> Option<[f32; 2]> {
    let (one, other) = (b - a, d - c);
    let turn = one.cross(other).z;
    let t = (c - a).cross(other).z / turn;
    let s = (c - a).cross(one).z / turn;
    (0.0..1.0).contains(&t).then_some(())?;
    (0.0..1.0).contains(&s).then_some([t, s])
}

/// The edges around some corners.
fn around(corners: &[Corner]) -> impl Iterator<Item = [Vec3; 2]> + '_ {
    let next = corners.iter().cycle().skip(1);
    corners.iter().zip(next).map(|(a, b)| [a.way, b.way])
}

/// Puts corners in counterclockwise order.
fn counterclockwise(mut corners: Vec<Corner>) -> Vec<Corner> {
    let area: f32 = around(&corners).map(|[a, b]| a.cross(b).z).sum();
    if area < 0.0 {
        corners.reverse();
    }
    corners
}

/// The outline of two that overlap, both counterclockwise. `None` if they do not, or if
/// it is a mess.
fn union(one: &[Corner], other: &[Corner]) -> Option<Vec<Corner>> {
    let both = [one, other];
    let overlap = around(one).any(|a| around(other).any(|b| crossing(a, b).is_some()))
        || is_within(around(one), other[0].way)
        || is_within(around(other), one[0].way);
    if !overlap {
        return None;
    }
    // The one that is farthest out to a side is on the edge for sure.
    let all = (0..2).flat_map(|which| (0..both[which].len()).map(move |i| (which, i)));
    let first = all.max_by(|a, b| {
        let side = |(which, i): (usize, usize)| both[which][i].way.x;
        side(*a).total_cmp(&side(*b))
    })?;
    let (mut which, mut index) = first;
    // How far along the edge from that corner it is already.
    let mut gone = 0.0;
    let mut outline = vec![both[which][index]];
    for _ in 0..4 * (one.len() + other.len()) {
        let corners = both[which];
        let next = (index + 1) % corners.len();
        let edge = [corners[index].way, corners[next].way];
        let crossings = around(both[1 - which]).enumerate();
        let crossings = crossings.filter_map(|(i, there)| Some((i, crossing(edge, there)?)));
        let ahead = crossings.filter(|(_, [t, _])| *t > gone + 1e-4);
        if let Some((i, [t, s])) = ahead.min_by(|a, b| a.1[0].total_cmp(&b.1[0])) {
            // From here on, the other one is outside.
            outline.push(Corner {
                way: edge[0].lerp(edge[1], t),
                off: corners[index].off.lerp(corners[next].off, t),
                is_sharp: false,
            });
            (which, index, gone) = (1 - which, i, s);
            continue;
        }
        if (which, next) == first {
            return Some(outline);
        }
        outline.push(corners[next]);
        (index, gone) = (next, 0.0);
    }
    None
}

/// One outline around two that lie side by side, both counterclockwise. Corners closer
/// than `near` become one.
fn bridged(one: &[Corner], other: &[Corner], near: f32) -> Option<Vec<Corner>> {
    let [n, m] = [one.len(), other.len()];
    let gap = |i: usize, j: usize| one[i % n].way.distance(other[j % m].way);
    // The edges that face each other, by the corners that they start from.
    let pairs = (0..n).flat_map(|i| (0..m).map(move |j| (i, j)));
    let apart = |&(i, j): &(usize, usize)| gap(i, j + 1) + gap(i + 1, j);
    let (i, j) = pairs.min_by(|a, b| apart(a).total_cmp(&apart(b)))?;
    let ends = [gap(i, j + 1), gap(i + 1, j)];
    let size = around(one).chain(around(other));
    let size: f32 = size.map(|[a, b]| a.distance(b)).sum();
    if ends[0] + ends[1] > 0.5 * size {
        return None;
    }
    // Where the sides go on facing each other, the gap between them is closed too.
    let faces = |last: f32, next: f32| next < 1.5 * last.max(near);
    // How many corners go on either side of the bridge.
    let (mut after, mut before) = (0, 0);
    let is_left = |gone: usize| gone + 2 < n.min(m);
    let after_gap = |k: usize| gap(i + 1 + k, j + m - k);
    while is_left(after + before) && faces(after_gap(after), after_gap(after + 1)) {
        after += 1;
    }
    let before_gap = |k: usize| gap(i + n - k, j + 1 + k);
    while is_left(after + before) && faces(before_gap(before), before_gap(before + 1)) {
        before += 1;
    }
    let ends = [before_gap(before), after_gap(after)];
    let first = (after..n - before).map(|k| one[(i + 1 + k) % n]);
    let second = (before..m - after).map(|k| other[(j + 1 + k) % m]);
    let count = n - before - after;
    let mut outline: Vec<_> = first.chain(second).collect();
    let middle = |a: Corner, b: Corner| Corner {
        way: a.way.midpoint(b.way),
        off: a.off.midpoint(b.off),
        is_sharp: false,
    };
    if ends[1] < near {
        let last = outline.pop()?;
        outline[0] = middle(outline[0], last);
    }
    if ends[0] < near {
        let next = outline.remove(count);
        outline[count - 1] = middle(outline[count - 1], next);
    }
    Some(outline)
}

/// Whether an outline does not run over itself.
fn is_simple(corners: &[Corner]) -> bool {
    let edges: Vec<_> = around(corners).collect();
    let n = edges.len();
    n >= 3
        && (0..n).all(|i| {
            // Edges next to each other share a corner.
            let rest = (i + 2..n).filter(|j| (j + 1) % n != i);
            rest.into_iter()
                .all(|j| crossing(edges[i], edges[j]).is_none())
        })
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
    /// Goes straight ahead over the resting skin from a point on it, as far as `way` is
    /// long.
    pub fn walk_at_rest(&self, from: Vec3, way: Vec3) -> Vec3 {
        let frame = Quat::from_rotation_arc(Vec3::Z, self.normal_at_rest(from));
        let mut walk = Walk::new(from, frame, way);
        for _ in 0..2 * STEPS {
            walk.step(self, way.length() / (2 * STEPS) as f32);
        }
        walk.at
    }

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
        let bone = &bone.posed;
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
