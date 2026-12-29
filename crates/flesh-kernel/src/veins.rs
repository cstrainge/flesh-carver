//! Networks of veins that grow over the skin of a creature by themselves.
//!
//! The skin is covered with places that are joined to those next to them, which makes a map of
//! all ways over it. From a number of tips, drawn from a seed, each vein looks for the best way
//! to what has grown already. That is the balance of Cuntz et al., "One Rule to Grow Them All"
//! (2010): it costs to make a new vein, and it costs to be far from where the blood comes from.
//! So they run along the limbs, join on the way, and get thicker the more of them have joined,
//! as in Murray, "The Physiological Principle of Minimum Work" (1926).

use std::{
    cmp::Ordering,
    collections::{BinaryHeap, HashMap, hash_map::Entry},
    sync::Arc,
};

use glam::Vec3;
use rayon::prelude::*;

use crate::{Brush, Clay, Field, Scar};

/// How far apart the places on the skin are, relative to how thick the limb is there.
const APART: f32 = 0.24;
/// The same at least and at most, relative to the creature.
const LEAST: f32 = 0.005;
const MOST: f32 = 0.02;
/// Places this far off the skin of a body, relative to its size, belong to another one.
const OFF: f32 = 1e-3;
/// More places than this take too long.
const PLACES: usize = 60_000;
/// How much it counts how far a vein is from where the blood comes from, next to how long the
/// vein itself is. Without it they wander, and with much of it each goes its own way.
const HOMEWARD: f32 = 0.8;
/// How crooked the ways are.
const WIGGLE: f32 = 1.4;
/// How much veins stay out of hollows.
const HOLLOW: f32 = 5.0;
/// How many of them close a loop.
const LOOPS: f32 = 0.18;
/// How much thicker than a tip a vein gets at most.
const THICKEST: f32 = 2.0;
/// How far they snake to either side, and how long that takes them, in widths of a thin one.
const SNAKES: [[f32; 2]; 2] = [[2.6, 26.0], [1.3, 9.0]];
/// A vein goes on with a thinner brush below this much of its width.
const STEP: f32 = 0.86;
/// How many points a piece of a vein begins before the last one ends.
const LAP: usize = 3;
/// Pieces of skin with fewer places than this get none.
const SCRAP: usize = 24;

/// What a network of veins is like.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Veins {
    /// The same one gives the same veins on the same body.
    pub seed: u32,
    /// How many tips there are, if they grow on the whole creature.
    pub count: usize,
    /// From the middle of a thin vein to its edge, relative to the size of the creature.
    pub width: f32,
    /// How far they stand out, up to 1. Below zero they are cracks.
    pub height: f32,
}

/// A place on the skin.
struct Place {
    at: Vec3,
    out: Vec3,
    /// How far it is to the next ones.
    apart: f32,
    /// How thick the limb is.
    thick: f32,
    /// The bone that it is on most.
    part: usize,
}

/// Places all over the skin of a body at rest. They take the longest to find, so keep them for
/// the next time.
pub struct Ground {
    places: Vec<Place>,
    /// The names of the parts that they are on.
    parts: Vec<Arc<str>>,
}

struct Skin<'a> {
    places: &'a [Place],
    /// The places next to each, and how hard it is to get there.
    ways: Vec<Vec<(u32, f32)>>,
}

/// Something that is waiting for its turn, the cheapest first.
#[derive(PartialEq)]
struct Next(f32, u32);

impl Eq for Next {}

impl Ord for Next {
    fn cmp(&self, other: &Self) -> Ordering {
        other.0.total_cmp(&self.0).then(other.1.cmp(&self.1))
    }
}

impl PartialOrd for Next {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Chance that is the same every time.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        mix(self.0)
    }

    fn below(&mut self, count: usize) -> usize {
        (self.next() % count.max(1) as u64) as usize
    }
}

/// The mixer of the public domain generator SplitMix64.
fn mix(x: u64) -> u64 {
    let x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// A vein from where it leaves another one to its tip.
struct Vein {
    run: Vec<u32>,
    /// How much flows through each place of it.
    flow: Vec<f32>,
    /// Whether it ends on another one instead of running out.
    is_loop: bool,
}

impl Veins {
    /// Grows them on a body at rest, whose skin is `ground`, but only where `is_wanted` holds,
    /// which gets the name of a bone and a place on the skin. `clay` is what they are going to
    /// be a part of.
    ///
    /// Each vein is a stroke of its own, in more than one piece where it gets thinner. The first
    /// ones are those that others come out of.
    pub fn grow(
        &self,
        body: &Field,
        ground: &Ground,
        clay: &Clay,
        is_wanted: impl Fn(&str, Vec3) -> bool + Sync,
    ) -> Vec<Vec<Scar>> {
        let size = body.bounding_sphere().1;
        let skin = Skin {
            places: &ground.places,
            ways: join(body, &ground.places, self.seed),
        };
        if skin.places.is_empty() {
            return Vec::new();
        }
        let wanted: Vec<bool> = skin
            .places
            .par_iter()
            .map(|place| is_wanted(&body.parts()[place.part].name, place.at))
            .collect();
        let veins = skin.grow(self, &wanted);
        self.lay(&skin, veins, body, clay, size)
    }

    /// Makes strokes of them.
    fn lay(
        &self,
        skin: &Skin<'_>,
        veins: Vec<Vein>,
        body: &Field,
        clay: &Clay,
        size: f32,
    ) -> Vec<Vec<Scar>> {
        // Where the places of veins ended up, so that those that branch off begin on them.
        let mut moved: HashMap<u32, Vec3> = HashMap::new();
        let mut strokes = Vec::new();
        for vein in veins {
            let place = |i: u32| skin.places[i as usize].at;
            let mut run: Vec<Vec3> = vein.run.iter().map(|i| place(*i)).collect();
            let last = run.len() - 1;
            run[0] = moved.get(&vein.run[0]).copied().unwrap_or(run[0]);
            if vein.is_loop {
                run[last] = moved.get(&vein.run[last]).copied().unwrap_or(run[last]);
            }
            for _ in 0..4 {
                let old = run.clone();
                for i in 1..last {
                    run[i] = 0.5 * old[i] + 0.25 * (old[i - 1] + old[i + 1]);
                }
            }
            let width = |i: usize| {
                let place = &skin.places[vein.run[i] as usize];
                let thicker = vein.flow[i].cbrt().min(THICKEST);
                // They run out toward the tip, and dive where they come from.
                let left = 1.0 - i as f32 / last as f32;
                let end = if vein.is_loop {
                    1.0
                } else {
                    0.55 + 0.45 * (3.0 * left).min(1.0)
                };
                // Not all of a finger.
                (self.width * size * thicker * end).min(0.8 * APART * place.thick)
            };
            let widths: Vec<f32> = (0..=last).map(width).collect();
            let points = self.snake(&run, &widths, body, size, strokes.len() as u32);
            for (i, p) in vein.run.iter().zip(&run) {
                let away = |q: &&(Vec3, f32)| q.0.distance_squared(*p);
                let near = points.iter().min_by(|a, b| away(a).total_cmp(&away(b)));
                moved.entry(*i).or_insert(near.map_or(*p, |near| near.0));
            }
            strokes.extend(self.stroke(&points, clay, self.width * size));
        }
        strokes
    }

    /// Evenly spaced points on the skin along a vein, which snakes a little, and how thick it is
    /// there.
    fn snake(
        &self,
        run: &[Vec3],
        widths: &[f32],
        body: &Field,
        size: f32,
        which: u32,
    ) -> Vec<(Vec3, f32)> {
        let mut points = vec![(run[0], widths[0])];
        let (mut end, mut wide) = (run[0], widths[0]);
        for (next, width) in run.iter().zip(widths).skip(1) {
            loop {
                let left = end.distance(*next);
                let step = Clay::spacing_of(Brush::Vein, wide);
                if left < step || step <= 0.0 {
                    break;
                }
                let t = step / left;
                end = end.lerp(*next, t);
                wide += (width - wide) * t;
                points.push((end, wide));
            }
        }
        let mut far = 0.0;
        let mut fars = vec![0.0];
        for ends in points.windows(2) {
            far += ends[0].0.distance(ends[1].0);
            fars.push(far);
        }
        let thin = self.width * size;
        let aside = |i: usize| {
            // Both ends stay where they are.
            let free = (fars[i].min(far - fars[i]) / (8.0 * thin)).min(1.0);
            let sum: f32 = SNAKES
                .iter()
                .enumerate()
                .map(|(k, [most, long])| {
                    let at = Vec3::new(2.0 * fars[i] / (long * thin), k as f32 * 7.5, 0.5);
                    most * (2.0 * bumps(at, self.seed ^ which << 12) - 1.0)
                })
                .sum();
            sum * free * thin
        };
        let place = |i: usize| {
            let (p, wide) = points[i];
            let after = points[(i + 1).min(points.len() - 1)].0;
            let way = after - points[i.saturating_sub(1)].0;
            let out = slope(body, p, wide);
            let side = out.cross(way).normalize_or_zero();
            (onto(body, p + side * aside(i)), wide)
        };
        (0..points.len()).into_par_iter().map(place).collect()
    }

    /// One stroke, in pieces where it gets thinner.
    fn stroke(&self, points: &[(Vec3, f32)], clay: &Clay, thin: f32) -> Option<Vec<Scar>> {
        if points.len() < 6 {
            return None;
        }
        let points: Vec<_> = points
            .par_iter()
            .map(|(p, wide)| (clay.bind(*p), *wide))
            .collect();
        let mut stroke = Vec::new();
        let mut from = 0;
        while from + 1 < points.len() {
            let wide = points[from].1;
            let is_as_wide = |(_, other): &(_, f32)| *other > STEP * wide && *other < wide / STEP;
            let more = points[from..].iter().take_while(|p| is_as_wide(p)).count();
            let mut to = from + more.max(2 * LAP);
            // No bit at the end that is too short to see.
            if to + 2 * LAP > points.len() {
                to = points.len();
            }
            // Thick ones lie deeper.
            let thicker = (wide / thin).max(1.0);
            let mut scar = Scar::sculpting(Brush::Vein, wide, self.height / thicker.sqrt());
            for (anchors, _) in &points[from.saturating_sub(LAP)..to] {
                scar.extend(anchors.clone());
            }
            stroke.push(clay.measured(&scar));
            from = to;
        }
        Some(stroke)
    }
}

/// The surface near a place that is almost on it.
fn onto(body: &Field, p: Vec3) -> Vec3 {
    let size = body.bounding_sphere().1;
    let mut at = p;
    for _ in 0..4 {
        let value = body.distance(at).value;
        if value.abs() < 2e-5 * size {
            break;
        }
        let slope = slope(body, at, 1e-3 * size);
        at -= slope * (value / slope.length_squared().max(0.25));
    }
    at
}

/// How the distance changes around a place, from the corners of a tetrahedron.
fn slope(body: &Field, p: Vec3, step: f32) -> Vec3 {
    let corners = [
        Vec3::new(1.0, -1.0, -1.0),
        Vec3::new(-1.0, -1.0, 1.0),
        Vec3::new(-1.0, 1.0, -1.0),
        Vec3::ONE,
    ];
    let pulls = corners.map(|way| way * body.distance(p + way * step).value);
    pulls.into_iter().sum::<Vec3>() / (4.0 * step)
}

impl Ground {
    /// Covers the skin of a body at rest, but only the parts of it that `is_side` holds for.
    pub fn cover(body: &Field, is_side: impl Fn(&str, Vec3) -> bool + Sync) -> Self {
        let size = body.bounding_sphere().1;
        // Cubes that the surface goes through, down to how close the places are to be.
        let (middle, radius) = body.bounding_sphere();
        let mut cubes = vec![(middle, 1.05 * radius)];
        let mut places: Vec<Place> = Vec::new();
        while !cubes.is_empty() {
            let found = cubes.par_iter().map(|(center, half)| {
                let value = body.distance(*center).value;
                // Flesh that melts together is not quite as far as it says.
                if value.abs() > 2.2 * half {
                    return (None, true);
                }
                if 2.0 * half > 2.0 * MOST * size {
                    return (None, false);
                }
                let weights = body.weights(*center, 0.0);
                let most = weights.iter().max_by(|a, b| a.1.total_cmp(&b.1));
                let Some((part, _)) = most else {
                    return (None, true);
                };
                let bone = &part.posed;
                let t = bone.coords(*center).t;
                let thick = center.distance(bone.start().lerp(bone.end(), t));
                let apart = (APART * thick).clamp(LEAST * size, MOST * size);
                if 2.0 * half > 1.4 * apart {
                    return (None, false);
                }
                let at = onto(body, *center);
                let is_here = (at - *center).abs().max_element() <= 1.02 * half;
                // In sharp corners it cannot be found.
                let is_on = body.distance(at).value.abs() < 0.5 * OFF * size;
                if !is_here || !is_on || body.is_hard_at(at) || !is_side(&part.name, at) {
                    return (None, true);
                }
                let out = slope(body, at, 0.3 * apart).normalize_or(Vec3::Y);
                let index = body
                    .parts()
                    .iter()
                    .position(|other| other.name == part.name);
                let place = Place {
                    at,
                    out,
                    apart: 2.0 * half,
                    thick,
                    part: index.unwrap_or(0),
                };
                (Some(place), true)
            });
            let found: Vec<_> = found.collect();
            let mut smaller = Vec::new();
            for ((center, half), (place, is_done)) in cubes.iter().zip(found) {
                places.extend(place);
                if !is_done {
                    let half = 0.5 * half;
                    smaller.extend((0..8).map(|i| {
                        let way =
                            [0, 1, 2].map(|axis| if i >> axis & 1 == 0 { -half } else { half });
                        (*center + Vec3::from_array(way), half)
                    }));
                }
            }
            if places.len() > PLACES {
                break;
            }
            cubes = smaller;
        }
        let parts = body.parts().iter();
        Self {
            places,
            parts: parts.map(|part| part.name.clone()).collect(),
        }
    }

    /// Whether this is still the skin of a body.
    pub fn fits(&self, body: &Field) -> bool {
        let size = body.bounding_sphere().1;
        let names = body.parts().iter().map(|part| &part.name);
        self.parts.iter().eq(names)
            && self.places.par_iter().all(|place| {
                body.distance(place.at).value.abs() < OFF * size && !body.is_hard_at(place.at)
            })
    }
}

impl Skin<'_> {
    /// How far each place is from the nearest of some others, going by the ways.
    fn away_from(&self, from: &[u32]) -> Vec<f32> {
        let mut away = vec![f32::INFINITY; self.places.len()];
        let mut waiting = BinaryHeap::new();
        for i in from {
            away[*i as usize] = 0.0;
            waiting.push(Next(0.0, *i));
        }
        while let Some(Next(so_far, i)) = waiting.pop() {
            if so_far > away[i as usize] {
                continue;
            }
            for (next, cost) in &self.ways[i as usize] {
                let there = so_far + cost;
                if there < away[*next as usize] {
                    away[*next as usize] = there;
                    waiting.push(Next(there, *next));
                }
            }
        }
        away
    }

    /// The best way from a place to one that `goal` gives a number for, which counts as if it
    /// were that much farther. It includes both.
    fn way(&self, from: u32, goal: impl Fn(u32) -> Option<f32>) -> Option<Vec<u32>> {
        let mut known: HashMap<u32, (f32, u32)> = HashMap::from([(from, (0.0, from))]);
        let mut waiting = BinaryHeap::from([Next(0.0, from)]);
        let mut best: Option<(f32, u32)> = None;
        while let Some(Next(so_far, i)) = waiting.pop() {
            if best.is_some_and(|(cost, _)| so_far >= cost) {
                break;
            }
            if so_far > known[&i].0 {
                continue;
            }
            if let Some(more) = goal(i).filter(|_| i != from) {
                if best.is_none_or(|(cost, _)| so_far + more < cost) {
                    best = Some((so_far + more, i));
                }
                // Past it, it would only run next to the vein that it could join.
                continue;
            }
            for (next, cost) in &self.ways[i as usize] {
                let there = so_far + cost;
                if known.get(next).is_none_or(|(old, _)| there < *old) {
                    known.insert(*next, (there, i));
                    waiting.push(Next(there, *next));
                }
            }
        }
        let mut run = vec![best?.1];
        while run.last() != Some(&from) {
            run.push(known[run.last()?].1);
        }
        run.reverse();
        Some(run)
    }

    /// Where the blood comes from: some places where the body is thickest, on each piece of it.
    fn hearts(&self, dice: &mut Dice) -> Vec<u32> {
        let mut hearts: Vec<u32> = Vec::new();
        let mut away = vec![f32::INFINITY; self.places.len()];
        loop {
            let lost = (0..self.places.len() as u32).filter(|i| away[*i as usize].is_infinite());
            let thick = |i: &u32| self.places[*i as usize].thick;
            let Some(thickest) = lost.max_by(|a, b| thick(a).total_cmp(&thick(b))) else {
                break;
            };
            hearts.push(thickest);
            let reach = self.away_from(&[thickest]);
            let here = |i: &u32| reach[*i as usize].is_finite();
            let good = (0..self.places.len() as u32).filter(here);
            let good: Vec<_> = good.filter(|i| thick(i) > 0.8 * thick(&thickest)).collect();
            // A few, so that not all of them meet in one place.
            hearts.extend((0..3).map(|_| good[dice.below(good.len())]));
            for (away, reach) in away.iter_mut().zip(reach) {
                *away = away.min(reach);
            }
        }
        hearts
    }

    fn grow(&self, veins: &Veins, wanted: &[bool]) -> Vec<Vein> {
        let mut dice = Dice(mix(u64::from(veins.seed) + 1));
        let hearts = self.hearts(&mut dice);
        let home = self.away_from(&hearts);
        let good: Vec<u32> = (0..self.places.len() as u32)
            .filter(|i| wanted[*i as usize] && self.ways[*i as usize].len() > 1)
            .collect();
        if good.len() < SCRAP {
            return Vec::new();
        }
        // As dense on one limb as if all had them.
        let share = good.len() as f32 / self.places.len() as f32;
        let count = ((veins.count as f32 * share).ceil() as usize).clamp(2, good.len());

        // Each as far from the others as a few tries can find, next to how thick the limb is.
        let mut tips: Vec<u32> = Vec::with_capacity(count);
        for _ in 0..count {
            let tries = (0..24).map(|_| good[dice.below(good.len())]);
            let tries: Vec<_> = tries.collect();
            let room = |i: &u32| {
                let place = &self.places[*i as usize];
                let gaps = tips.iter().map(|tip| {
                    let tip = &self.places[*tip as usize];
                    // The other side of a limb is far away.
                    let around = 1.0 + (1.0 - tip.out.dot(place.out));
                    tip.at.distance(place.at) * around
                });
                gaps.fold(f32::INFINITY, f32::min) / place.apart
            };
            tips.extend(tries.into_iter().max_by(|a, b| room(a).total_cmp(&room(b))));
        }
        // The long ones first. The others join them.
        tips.sort_by(|a, b| {
            home[*b as usize]
                .total_cmp(&home[*a as usize])
                .then(a.cmp(b))
        });
        tips.dedup();

        let mut before: HashMap<u32, u32> = HashMap::new();
        let mut flow: HashMap<u32, f32> = HashMap::new();
        let mut roots: Vec<u32> = Vec::new();
        for tip in tips {
            if flow.contains_key(&tip) {
                continue;
            }
            // Where none are wanted it comes from below.
            let goal = |i: u32| {
                let is_end =
                    flow.contains_key(&i) || home[i as usize] == 0.0 || !wanted[i as usize];
                is_end.then_some(HOMEWARD * home[i as usize])
            };
            let Some(run) = self.way(tip, goal) else {
                continue;
            };
            for ends in run.windows(2) {
                before.insert(ends[0], ends[1]);
                flow.insert(ends[0], 0.0);
            }
            let end = run[run.len() - 1];
            if let Entry::Vacant(new) = flow.entry(end) {
                new.insert(0.0);
                roots.push(end);
            }
            let mut at = tip;
            loop {
                *flow.entry(at).or_default() += 1.0;
                match before.get(&at) {
                    Some(next) => at = *next,
                    None => break,
                }
            }
        }
        let mut grown = trace(&roots, &before, &flow);
        self.close_loops(&mut grown, &mut dice, wanted);
        grown
    }

    /// Joins some veins across to others, as real ones are.
    fn close_loops(&self, veins: &mut Vec<Vein>, dice: &mut Dice, wanted: &[bool]) {
        let mut on: HashMap<u32, usize> = HashMap::new();
        for (which, vein) in veins.iter().enumerate() {
            for i in &vein.run {
                on.entry(*i).or_insert(which);
            }
        }
        let count = (LOOPS * veins.len() as f32).round() as usize;
        for _ in 0..count {
            let vein = &veins[dice.below(veins.len())];
            if vein.is_loop || vein.run.len() < 8 {
                continue;
            }
            // Not where it begins, or it would run next to the one that it comes from.
            let half = vein.run.len() / 2;
            let from = vein.run[half + dice.below(half - 1)];
            let own = on[&from];
            // Its own places are no goal, and only cross over at a price.
            let other = |i: u32| on.get(&i).filter(|which| **which != own).map(|_| 0.0);
            let Some(run) = self.way(from, other) else {
                continue;
            };
            let is_clear = run[1..]
                .iter()
                .all(|i| wanted[*i as usize] && on.get(i).is_none_or(|which| *which != own));
            if run.len() < 5 || !is_clear {
                continue;
            }
            for i in &run {
                on.entry(*i).or_insert(veins.len());
            }
            veins.push(Vein {
                flow: vec![0.8; run.len()],
                run,
                is_loop: true,
            });
        }
    }
}

/// Takes a tree apart into veins that each go on with the thickest branch.
fn trace(roots: &[u32], before: &HashMap<u32, u32>, flow: &HashMap<u32, f32>) -> Vec<Vein> {
    let mut after: HashMap<u32, Vec<u32>> = HashMap::new();
    for (i, next) in before {
        after.entry(*next).or_default().push(*i);
    }
    for next in after.values_mut() {
        // The order in a map is not the same every time.
        next.sort_by(|a, b| flow[b].total_cmp(&flow[a]).then(a.cmp(b)));
    }
    let branches = |i: u32| after.get(&i).map_or(&[][..], |next| &next[..]);
    // Where each begins, and the first place that is its own.
    let mut begin: Vec<(u32, u32)> = Vec::new();
    for root in roots {
        begin.extend(branches(*root).iter().map(|next| (*root, *next)));
    }
    let mut veins = Vec::new();
    let mut done = 0;
    while let Some((from, first)) = begin.get(done).copied() {
        done += 1;
        let mut run = vec![from, first];
        let mut at = first;
        while let Some((next, others)) = branches(at).split_first() {
            begin.extend(others.iter().map(|other| (at, *other)));
            run.push(*next);
            at = *next;
        }
        // It is as thick where it leaves the other one as after that.
        let through = |i: usize| flow[&run[i.max(1)]];
        veins.push(Vein {
            flow: (0..run.len()).map(through).collect(),
            run,
            is_loop: false,
        });
    }
    veins
}

/// The ways between places that are next to each other on the skin.
fn join(body: &Field, places: &[Place], seed: u32) -> Vec<Vec<(u32, f32)>> {
    let widest = places.iter().map(|place| place.apart).fold(1e-6, f32::max);
    let reach = 1.9 * widest;
    let room = |p: Vec3| (p / reach).floor().as_ivec3();
    let mut rooms: HashMap<glam::IVec3, Vec<u32>> = HashMap::new();
    for (i, place) in places.iter().enumerate() {
        rooms.entry(room(place.at)).or_default().push(i as u32);
    }
    let ways = |(i, place): (usize, &Place)| {
        let here = room(place.at);
        let around = (0..27).map(|k| here + glam::IVec3::new(k % 3 - 1, k / 3 % 3 - 1, k / 9 - 1));
        let near = around.filter_map(|room| rooms.get(&room)).flatten();
        let mut ways: Vec<(u32, f32)> = near
            .filter_map(|j| {
                let other = &places[*j as usize];
                let way = other.at - place.at;
                let far = way.length();
                let is_near = *j as usize != i && far < 1.9 * place.apart.max(other.apart);
                if !is_near || place.out.dot(other.out) < 0.1 {
                    return None;
                }
                // Not across a gap, or through flesh that only touches.
                let between = place.at.midpoint(other.at);
                if body.distance(between).value.abs() > 0.35 * far {
                    return None;
                }
                let parts = [place, other].map(|place| &*body.parts()[place.part].name);
                if parts[0] != parts[1] && !body.is_whole(parts[0], parts[1], between) {
                    return None;
                }
                // Hollows are where the ways out lean toward each other.
                let hollow = (place.out - other.out).dot(way) / far;
                let hollow = HOLLOW * hollow.clamp(0.0, 1.0);
                let bend = bumps(between / (6.0 * place.apart), seed);
                let pair = [i.min(*j as usize), i.max(*j as usize)];
                let own = mix((pair[0] as u64) << 32 | pair[1] as u64) ^ mix(seed.into());
                let own = (own % 1024) as f32 / 1024.0;
                Some((*j, far * (1.0 + hollow + WIGGLE * (bend + 0.5 * own))))
            })
            .collect();
        ways.sort_by_key(|(j, _)| *j);
        ways
    };
    places.par_iter().enumerate().map(ways).collect()
}

/// Soft noise from 0 to 1, with bumps about 1 apart.
fn bumps(p: Vec3, seed: u32) -> f32 {
    let base = p.floor();
    let t = p - base;
    let t = t * t * (Vec3::splat(3.0) - 2.0 * t);
    let base = base.as_ivec3();
    let corner = |i: i32| {
        let way = glam::IVec3::new(i & 1, i >> 1 & 1, i >> 2 & 1);
        let at = base + way;
        let [x, y, z] = at.to_array().map(|x| x as u32 as u64);
        let value = mix(mix(mix(x ^ u64::from(seed) << 32) ^ y) ^ z) % 1024;
        let share = |t: f32, is_far: i32| if is_far == 1 { t } else { 1.0 - t };
        value as f32 / 1024.0 * share(t.x, way.x) * share(t.y, way.y) * share(t.z, way.z)
    };
    (0..8).map(corner).sum()
}
