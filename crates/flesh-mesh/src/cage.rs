use std::f32::consts::TAU;

use flesh_kernel::Vec3;
use rayon::prelude::*;

use crate::{
    Surface,
    dense::Dense,
    flow::{Flow, Loop, distances},
    limbs::{Kind, Limbs, Tube},
};

/// Quads, counterclockwise from outside.
#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub points: Vec<Vec3>,
    pub quads: Vec<[u32; 4]>,
    /// Points that stay where they were put, which keeps tips from shrinking back.
    fixed: Vec<u32>,
}

/// How fine a mesh is.
#[derive(Clone, Copy, Debug)]
pub struct Density {
    /// How long the edges of the coarsest version are around a limb, in meters.
    pub edge: f32,
    /// How often that is cut in four to get the finest one.
    pub cuts: usize,
}

/// Why there is no mesh.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeshError(pub String);

impl std::fmt::Display for MeshError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "cannot make a mesh of this creature: {}", self.0)
    }
}

impl std::error::Error for MeshError {}

/// The fewest and the most edges around a limb of the coarsest mesh.
const AROUND: [i32; 2] = [4, 40];
/// How long quads are along a limb, next to how wide they are, away from joints and near
/// them.
const LONG: f32 = 1.7;
const SHORT: f32 = 0.85;
/// How far from the mesh a part of the body may be before it gets a tip of its own,
/// relative to the length of the edges.
const MISSED: f32 = 2.0;
/// Corners at least this good, as the sine of their angle, may still get a bit worse.
const SQUARE_ENOUGH: f32 = 0.6;
/// Rounds of looking for places where no quad is folded over.
const UNFOLD: i32 = 8;
/// How far a limb may turn from one row to the next, in radians.
const TURN: f32 = 0.5;

/// Meshes from the coarsest to the finest. Every one holds the points of the one before
/// it, in the same order.
pub fn mesh(surface: Surface, density: Density) -> Result<Vec<Mesh>, MeshError> {
    let thinnest = thinnest(surface);
    let (_, size) = surface.bounds();
    let cell = (0.45 * thinnest).clamp(size / 260.0, size / 60.0);
    let mut cage = Mesh::default();
    let mut pins = Vec::new();
    for mut dense in Dense::new(surface, cell).shells() {
        let mut tips = tips(surface, &mut dense, cell);
        let mut attempt = 0;
        let shell = loop {
            let flow = Flow::new(&dense, &tips);
            let shell = Weaver::weave(&flow, surface, density.edge, cell).map_err(MeshError)?;
            // Nothing pulls the loops into a horn that is no bone, so it has to be found.
            let missed = shell.farthest(&dense);
            attempt += 1;
            match missed {
                (tip, away) if away > MISSED * density.edge && attempt < 12 => tips.push(tip),
                _ => break shell,
            }
        };
        let first = cage.points.len() as u32;
        pins.extend(tips.iter().map(|tip| dense.points[*tip as usize]));
        cage.points.extend(shell.points);
        let quads = shell.quads.iter().map(|quad| quad.map(|i| i + first));
        cage.quads.extend(quads);
        cage.fixed.extend(shell.fixed.iter().map(|i| i + first));
    }
    let mut meshes = vec![cage];
    ease(surface, &mut meshes[0], &[], 12);
    for _ in 0..density.cuts {
        let mut finer = meshes[meshes.len() - 1].cut();
        ease(surface, &mut finer, &pins, 10);
        meshes.push(finer);
    }
    Ok(meshes)
}

/// The radius of the thinnest bone, leaving out the points of claws.
fn thinnest(surface: Surface) -> f32 {
    let field = match surface {
        Surface::Skin(field) => field,
        Surface::Plate(plate) => return plate.thickness,
    };
    let bones = field.parts().iter().filter(|part| !part.is_muscle);
    let radii = bones.map(|part| {
        let [a, b] = part.posed.radii();
        a.max(b)
    });
    radii.fold(f32::INFINITY, f32::min)
}

/// Points of the mesh where limbs end. The flow starts at the first. Claws are thinner
/// than the mesh can show, so these points are put right on their tips.
fn tips(surface: Surface, dense: &mut Dense, cell: f32) -> Vec<u32> {
    let parts = match surface {
        Surface::Skin(field) => field.parts(),
        Surface::Plate(_) => &[],
    };
    let bones: Vec<_> = parts.iter().filter(|part| !part.is_muscle).collect();
    let mut tips: Vec<(u32, f32, Vec3)> = Vec::new();
    for (i, bone) in bones.iter().enumerate() {
        let bone = &bone.posed;
        let [r0, r1] = bone.radii();
        let axis = bone.frame()[1];
        for (end, out, radius) in [(bone.start(), -axis, r0), (bone.end(), axis, r1)] {
            let p = end + out * radius;
            // It is no tip if other flesh goes on from there.
            let others = bones.iter().enumerate().filter(|(j, _)| *j != i);
            let covered = others.map(|(_, other)| other.posed.distance(p).value);
            if covered.fold(f32::INFINITY, f32::min) < 0.35 * radius {
                continue;
            }
            let (point, away) = dense.nearest(p);
            if away < radius + 4.0 * cell && tips.iter().all(|tip| tip.0 != point) {
                tips.push((point, radius, surface.settle(p)));
            }
        }
    }
    // Two in one lump are one.
    let mut kept: Vec<(u32, f32)> = Vec::new();
    tips.sort_by(|a, b| b.1.total_cmp(&a.1));
    for (tip, radius, p) in tips {
        if kept
            .iter()
            .all(|(other, r)| dense.points[*other as usize].distance(p) > 0.9 * radius.max(*r))
        {
            kept.push((tip, radius));
            dense.points[tip as usize] = p;
        }
    }
    if kept.len() < 2 {
        // A lump without limbs goes from one end to the other.
        let far = |from: u32| {
            let far = distances(dense, from);
            (0..far.len())
                .max_by(|a, b| far[*a].total_cmp(&far[*b]))
                .expect("not empty") as u32
        };
        let start = far(kept.first().map_or(0, |tip| tip.0));
        return vec![start, far(start)];
    }
    kept.into_iter().map(|(tip, _)| tip).collect()
}

/// Builds the coarsest mesh, tube by tube.
struct Weaver<'a> {
    flow: &'a Flow<'a>,
    points: Vec<Vec3>,
    quads: Vec<[u32; 4]>,
    fixed: Vec<u32>,
    /// The loop of points at each end of each tube, in the direction of a [`Loop`].
    rims: Vec<[Option<Vec<u32>>; 2]>,
    /// Loops along each tube, at even steps, with how far along they are.
    slices: Vec<Vec<(f32, Loop)>>,
    around: Vec<i32>,
    edge: f32,
    /// How large the triangles of the dense mesh are.
    cell: f32,
}

impl<'a> Weaver<'a> {
    fn weave(flow: &'a Flow<'a>, surface: Surface, edge: f32, cell: f32) -> Result<Mesh, String> {
        let limbs = Limbs::new(flow)?;
        let slices: Vec<_> = limbs
            .tubes
            .par_iter()
            .map(|tube| slices(flow, tube, 0.4 * edge))
            .collect();
        let around = around(&limbs, &slices, edge)?;
        let mut weaver = Self {
            flow,
            points: Vec::new(),
            quads: Vec::new(),
            fixed: Vec::new(),
            rims: limbs.tubes.iter().map(|_| [None, None]).collect(),
            slices,
            around,
            edge,
            cell,
        };
        let reversed = flow.reversed();
        for (i, end) in limbs.ends.iter().enumerate() {
            match end.kind {
                Kind::Tip => {}
                Kind::Split => weaver.fork(&limbs, i, flow, 1.0)?,
                Kind::Join => weaver.fork(&limbs, i, &reversed, -1.0)?,
            }
        }
        let joints = joints(surface);
        for (i, tube) in limbs.tubes.iter().enumerate() {
            weaver.sleeve(i, tube, &limbs, &joints);
        }
        Ok(Mesh {
            points: weaver.points,
            quads: weaver.quads,
            fixed: weaver.fixed,
        })
    }

    fn add(&mut self, p: Vec3) -> u32 {
        self.points.push(p);
        self.points.len() as u32 - 1
    }

    /// Lays out the seam where one tube becomes two. `up` is -1 if two become one, and
    /// then `flow` is upside down.
    fn fork(&mut self, limbs: &Limbs, end: usize, flow: &Flow, up: f64) -> Result<(), String> {
        let saddle = limbs.ends[end].point;
        // Which end of a tube is its lower one, in this flow.
        let (low, high) = if up > 0.0 { (0, 1) } else { (1, 0) };
        let tubes = 0..limbs.tubes.len();
        let trunk = tubes
            .clone()
            .find(|t| limbs.tubes[*t].ends[high] == end)
            .ok_or("a fork has no trunk")?;
        let branches: Vec<_> = tubes.filter(|t| limbs.tubes[*t].ends[low] == end).collect();
        let [mut a, mut b] = branches[..] else {
            return Err("a fork has no branches".into());
        };
        if self.around[a] > self.around[b] {
            (a, b) = (b, a);
        }
        let [x, na, nb] = [trunk, a, b].map(|t| self.around[t]);
        // A patch cut out of the trunk has four gentle corners. If it does not fit, the
        // two branches just meet in a seam, with two sharper corners.
        let (seam, near) = ((na + nb - x) / 2, (na + x - nb) / 2);
        let is_patch = seam >= 2 && near >= 2 && na > AROUND[0];
        let (seam, near) = if is_patch {
            (seam - 1, near - 1)
        } else {
            (seam, near)
        };
        let far = x - near;

        // How far down the trunk the seam may start.
        let height = flow.height[saddle as usize];
        let steps = &self.slices[trunk];
        let long = steps[steps.len() - 1].0;
        let spot = if up > 0.0 { 0.45 * long } else { 0.55 * long };
        let nearest = steps
            .iter()
            .min_by(|a, b| (a.0 - spot).abs().total_cmp(&(b.0 - spot).abs()));
        let floor = up * nearest.expect("a tube has slices").1.level;
        // Quads as large as those of the thinner branch, or it would get a wide skirt.
        let steps = &self.slices[a];
        let wide = nearest_slice(steps, 0.5 * steps[steps.len() - 1].0).length / na as f32;
        let reach = 0.5 * wide.min(self.edge) * (seam + 2 * i32::from(is_patch)) as f32;
        let ways = flow.sides(saddle, false);
        let drop = |way: u32| {
            let path = flow.descend(saddle, way, floor);
            let mut length = 0.0;
            for step in path.windows(2) {
                length += step[0].distance(step[1]);
                if length > reach {
                    let at = flow.dense.nearest(step[0]).0;
                    return flow.height[at as usize].clamp(floor, height);
                }
            }
            floor
        };
        let level = 0.5 * (drop(ways[0]) + drop(ways[1]));
        let level = level.min(height - 1e-6 * (height - floor)).max(floor) + 1e-9;
        let paths = [ways[0], ways[1]].map(|way| flow.descend(saddle, way, level));

        let tube = &limbs.tubes[trunk];
        let line = {
            let slice = tube.slice(self.flow, up * level);
            if up > 0.0 {
                slice
            } else {
                let turned = |c: &(u32, u32)| (c.1, c.0);
                let crossings = slice.crossings.iter().rev().map(turned).collect();
                Loop::new(level, crossings, slice.points.into_iter().rev().collect())
            }
        };
        let foot = |path: &Vec<Vec3>| line.nearest(path[path.len() - 1]);
        let feet = [foot(&paths[0]), foot(&paths[1])];
        // From one foot to the other, on the side that flows into branch `a`.
        let into_a = {
            let inside = &limbs.tubes[a].inside;
            let (start, edge) = if up > 0.0 {
                inside[0]
            } else {
                inside[inside.len() - 1]
            };
            let edge = if up > 0.0 { edge } else { (edge.1, edge.0) };
            let rim = flow.trace(up * start, edge);
            let votes = |from: f32, to: f32| {
                let span = (to - from).rem_euclid(line.length);
                let votes = (1..8).filter(|k| {
                    let along = from + span * *k as f32 / 8.0;
                    let p = line.at(along);
                    let away = |c: &(u32, u32)| flow.dense.points[c.1 as usize].distance_squared(p);
                    let edge = line
                        .crossings
                        .iter()
                        .min_by(|a, b| away(a).total_cmp(&away(b)));
                    let edge = *edge.expect("a loop has crossings");
                    flow.climb(edge, up * start)
                        .is_some_and(|edge| rim.holds(edge))
                });
                votes.count()
            };
            votes(feet[0], feet[1]) >= votes(feet[1], feet[0])
        };
        let [j, k] = if into_a { [0, 1] } else { [1, 0] };
        let arc = |from: f32, to: f32, count: i32| -> Vec<Vec3> {
            let span = (to - from).rem_euclid(line.length);
            (0..=count)
                .map(|i| line.at(from + span * i as f32 / count as f32))
                .collect()
        };
        let near_arc = arc(feet[j], feet[k], near);
        let far_arc = arc(feet[k], feet[j], far);
        // Over the saddle, from the end of the near arc back to its start.
        let mut over: Vec<Vec3> = paths[k].iter().rev().copied().collect();
        over.extend(&paths[j][1..]);
        let over = spread(&over, seam + 2 * i32::from(is_patch));

        let near_ids: Vec<u32> = near_arc.iter().map(|p| self.add(*p)).collect();
        let (first, last) = (near_ids[0], near_ids[near as usize]);
        let mut far_ids = vec![last];
        far_ids.extend(far_arc[1..far as usize].iter().map(|p| self.add(*p)));
        far_ids.push(first);
        let over_ids: Vec<u32> = over[1..over.len() - 1]
            .iter()
            .map(|p| self.add(*p))
            .collect();

        let trunk_rim = [&near_ids[..near as usize], &far_ids[..far as usize]].concat();
        let mut rim_a = near_ids.clone();
        rim_a.extend(&over_ids);
        let mut rim_b;
        if is_patch {
            // One more row on the far side, level with the patch.
            let (from, to) = (over_ids[0], over_ids[over_ids.len() - 1]);
            let mut row = vec![from];
            for (i, from) in far_arc.iter().enumerate().take(far as usize).skip(1) {
                let t = i as f32 / far as f32;
                let lift = (over[1] - over[0]).lerp(over[over.len() - 2] - over[over.len() - 1], t);
                row.push(self.add(*from + lift));
            }
            row.push(to);
            for i in 0..far as usize {
                self.quads
                    .push([far_ids[i], row[i], row[i + 1], far_ids[i + 1]]);
            }
            rim_b = row;
            rim_b.extend(over_ids[1..over_ids.len() - 1].iter().rev());
        } else {
            rim_b = far_ids.clone();
            rim_b.extend(over_ids.iter().rev());
        }
        for (tube, side, mut rim) in [(trunk, high, trunk_rim), (a, low, rim_a), (b, low, rim_b)] {
            if rim.len() as i32 != self.around[tube] {
                return Err(format!(
                    "{} points around a limb of {}",
                    rim.len(),
                    self.around[tube]
                ));
            }
            if up < 0.0 {
                rim.reverse();
            }
            self.rims[tube][side] = Some(rim);
        }
        Ok(())
    }

    /// Fills in one tube between its ends.
    fn sleeve(&mut self, which: usize, tube: &Tube, limbs: &Limbs, joints: &[(Vec3, f32)]) {
        let n = self.around[which];
        let slices = std::mem::take(&mut self.slices[which]);
        let long = slices[slices.len() - 1].0;
        let rims = std::mem::take(&mut self.rims[which]);
        // Where the ends are along the tube.
        let place = |rim: &Option<Vec<u32>>, is_top: bool| match rim {
            Some(rim) => {
                let at = rim.iter().map(|i| {
                    let p = self.points[*i as usize];
                    let away = |l: &Loop| l.at(l.nearest(p)).distance_squared(p);
                    let near = slices
                        .iter()
                        .min_by(|a, b| away(&a.1).total_cmp(&away(&b.1)));
                    near.expect("a tube has slices").0
                });
                at.sum::<f32>() / rim.len() as f32
            }
            // Caps start about as far from the tip as they are wide.
            None => {
                let from_tip = |at: f32| if is_top { long - at } else { at };
                let fits = |s: &&(f32, Loop)| from_tip(s.0) >= 0.8 * s.1.length / TAU;
                let found = if is_top {
                    slices.iter().rev().find(fits)
                } else {
                    slices.iter().find(fits)
                };
                // Closer in, the loops are smaller than the triangles they come from.
                let least = (1.8 * self.cell).min(0.3 * long);
                let at = found
                    .map_or(0.3 * long, |s| from_tip(s.0))
                    .clamp(least, 0.45 * long);
                if is_top { long - at } else { at }
            }
        };
        let (low, high) = (place(&rims[0], false), place(&rims[1], true));
        let high = high.max(low);

        // Steps of a length that suits the limb there.
        let step = |at: f32| {
            let slice = nearest_slice(&slices, at);
            let wide = slice.length / n as f32;
            let middle = slice.middle();
            let radius = slice.length / TAU;
            let bends = joints
                .iter()
                .any(|(joint, r)| joint.distance(middle) < 0.75 * r.max(radius));
            let wanted = wide * if bends { SHORT } else { LONG };
            // Where the limb itself is bent, no row turns by more than so much.
            let [before, after] =
                [at - radius, at + radius].map(|at| nearest_slice(&slices, at).middle());
            let turn = (middle - before).angle_between(after - middle);
            let most = TURN * radius / turn.max(1e-3);
            let wanted = if turn.is_finite() {
                wanted.min(most.max(0.3 * wide))
            } else {
                wanted
            };
            // Claws would get endless little rows otherwise.
            wanted.max(0.2 * self.edge)
        };
        const PARTS: usize = 200;
        let span = (high - low) / PARTS as f32;
        let mut needed = vec![0.0];
        for i in 0..PARTS {
            let at = low + span * (i as f32 + 0.5);
            needed.push(needed[i] + span / step(at).max(1e-6));
        }
        let rows = (needed[PARTS].round() as usize).max(1);
        let at_row = |row: usize| {
            let goal = needed[PARTS] * row as f32 / rows as f32;
            let i = needed.partition_point(|x| *x < goal).clamp(1, PARTS);
            let t = (goal - needed[i - 1]) / (needed[i] - needed[i - 1]).max(1e-9);
            low + span * (i as f32 - 1.0 + t)
        };

        let ring = |line: &Loop, start: f32| -> Vec<Vec3> {
            (0..n)
                .map(|k| line.at(start + line.length * k as f32 / n as f32))
                .collect()
        };
        // Turns a loop so that its points are opposite those of the one before.
        let follow = |line: &Loop, before: &[Vec3]| {
            let try_at = |start: f32| -> f32 {
                ring(line, start)
                    .iter()
                    .zip(before)
                    .map(|(p, q)| p.distance_squared(*q))
                    .sum()
            };
            let tries = 48 * n as usize / 4;
            let best = (0..tries).map(|i| line.length * i as f32 / tries as f32);
            best.min_by(|a, b| try_at(*a).total_cmp(&try_at(*b)))
                .expect("there are tries")
        };
        let level = |at: f32| {
            let i = slices
                .partition_point(|s| s.0 < at)
                .clamp(1, slices.len() - 1);
            let (a, b) = (&slices[i - 1], &slices[i]);
            let t = ((at - a.0) / (b.0 - a.0).max(1e-9)).clamp(0.0, 1.0);
            a.1.level + (b.1.level - a.1.level) * f64::from(t)
        };

        let first_free = usize::from(rims[0].is_some());
        let last_free = if rims[1].is_some() { rows } else { rows + 1 };
        let mut lines: Vec<(Loop, f32)> = Vec::new();
        let mut before: Option<Vec<Vec3>> = rims[0]
            .as_ref()
            .map(|rim| rim.iter().map(|i| self.points[*i as usize]).collect());
        for row in first_free..last_free {
            let line = tube.slice(self.flow, level(at_row(row)));
            let start = before.as_ref().map_or(0.0, |before| follow(&line, before));
            before = Some(ring(&line, start));
            lines.push((line, start));
        }
        let mut top = rims[1].clone();
        if let (Some(rim), Some(before)) = (&mut top, &before) {
            let cost = |shift: usize| -> f32 {
                let at = |k: usize| self.points[rim[(k + shift) % rim.len()] as usize];
                before
                    .iter()
                    .enumerate()
                    .map(|(k, p)| p.distance_squared(at(k)))
                    .sum()
            };
            let shift = (0..rim.len())
                .min_by(|a, b| cost(*a).total_cmp(&cost(*b)))
                .unwrap_or(0);
            rim.rotate_left(shift);
            // What is left of the turn is spread over the whole tube.
            if let Some((line, start)) = lines.last() {
                let half = 0.5 * line.length;
                let turn: f32 = rim
                    .iter()
                    .enumerate()
                    .map(|(k, i)| {
                        let at = line.nearest(self.points[*i as usize]);
                        let own = start + line.length * k as f32 / n as f32;
                        (at - own + half).rem_euclid(line.length) - half
                    })
                    .sum::<f32>()
                    / (n as f32 * line.length);
                let count = lines.len() as f32 + 1.0;
                for (i, (line, start)) in lines.iter_mut().enumerate() {
                    let t = if rims[0].is_some() {
                        (i + 1) as f32 / count
                    } else {
                        1.0
                    };
                    *start += turn * t * line.length;
                }
            }
        }

        let mut rings: Vec<Vec<u32>> = rims[0].iter().cloned().collect();
        for (line, start) in &lines {
            let ids = ring(line, *start)
                .into_iter()
                .map(|p| self.add(p))
                .collect();
            rings.push(ids);
        }
        rings.extend(top);
        for pair in rings.windows(2) {
            for k in 0..n as usize {
                let next = (k + 1) % n as usize;
                self.quads
                    .push([pair[0][k], pair[1][k], pair[1][next], pair[0][next]]);
            }
        }
        let tip = |end: usize| self.flow.dense.points[limbs.ends[tube.ends[end]].point as usize];
        if rims[0].is_none() {
            self.cap(&rings[0].clone(), tip(0), false);
        }
        if rims[1].is_none() {
            self.cap(&rings[rings.len() - 1].clone(), tip(1), true);
        }
    }

    /// Closes a loop with a square of quads that bulges toward `tip`.
    fn cap(&mut self, rim: &[u32], tip: Vec3, is_top: bool) {
        self.fixed.extend(rim);
        let n = rim.len();
        let wide = n / 4;
        let tall = n / 2 - wide;
        let corner = |x: usize, y: usize| -> Option<usize> {
            if y == 0 {
                Some(x)
            } else if x == wide {
                Some(wide + y)
            } else if y == tall {
                Some(wide + tall + (wide - x))
            } else if x == 0 {
                Some(n - y)
            } else {
                None
            }
        };
        let at = |x, y| self.points[rim[corner(x, y).expect("on the rim") % n] as usize];
        let mut inner = Vec::new();
        for y in 1..tall {
            for x in 1..wide {
                let (u, v) = (x as f32 / wide as f32, y as f32 / tall as f32);
                let flat = at(x, 0).lerp(at(x, tall), v) + at(0, y).lerp(at(wide, y), u)
                    - at(0, 0)
                        .lerp(at(wide, 0), u)
                        .lerp(at(0, tall).lerp(at(wide, tall), u), v);
                let rise = 16.0 * u * (1.0 - u) * v * (1.0 - v);
                inner.push(flat.lerp(tip, 0.8 * rise));
            }
        }
        let first = self.points.len();
        self.points.extend(inner);
        let id = |x: usize, y: usize| match corner(x, y) {
            Some(i) => rim[i % n],
            None => (first + (y - 1) * (wide - 1) + x - 1) as u32,
        };
        for y in 0..tall {
            for x in 0..wide {
                let mut quad = [id(x, y), id(x + 1, y), id(x + 1, y + 1), id(x, y + 1)];
                if is_top {
                    quad.reverse();
                }
                self.quads.push(quad);
            }
        }
    }
}

/// Points at even steps along a line, both ends included.
fn spread(line: &[Vec3], count: i32) -> Vec<Vec3> {
    let mut along = vec![0.0];
    for step in line.windows(2) {
        along.push(along[along.len() - 1] + step[0].distance(step[1]));
    }
    let long = along[along.len() - 1];
    let at = |goal: f32| {
        let i = along
            .partition_point(|a| *a < goal)
            .clamp(1, line.len() - 1);
        let t = (goal - along[i - 1]) / (along[i] - along[i - 1]).max(1e-9);
        line[i - 1].lerp(line[i], t.clamp(0.0, 1.0))
    };
    (0..=count)
        .map(|i| at(long * i as f32 / count as f32))
        .collect()
}

fn nearest_slice(slices: &[(f32, Loop)], at: f32) -> &Loop {
    let i = slices.partition_point(|s| s.0 < at).min(slices.len() - 1);
    &slices[i].1
}

/// Places where limbs bend, with how thick they are there.
fn joints(surface: Surface) -> Vec<(Vec3, f32)> {
    let Surface::Skin(field) = surface else {
        return Vec::new();
    };
    let bones = field.parts().iter().filter(|part| !part.is_muscle);
    // Curves are chains of short bones, and bend everywhere or nowhere.
    let bones = bones.filter(|part| part.posed.length() > 1.6 * part.posed.radii()[0]);
    bones
        .map(|part| (part.posed.start(), part.posed.radii()[0]))
        .collect()
}

/// Cuts a tube into loops that are at most `gap` apart.
fn slices(flow: &Flow, tube: &Tube, gap: f32) -> Vec<(f32, Loop)> {
    let [low, high] = tube.levels();
    // Not quite at the ends, where a loop can be pinched or no more than a dot.
    let inset = 1e-4 * (high - low);
    let (low, high) = (low + inset, high - inset);
    let mut lines = vec![tube.slice(flow, low)];
    let mut open = vec![(tube.slice(flow, high), 0)];
    while let Some((next, depth)) = open.pop() {
        let last = &lines[lines.len() - 1];
        let is_close = last.gap(&next) < gap && last.middle().distance(next.middle()) < gap;
        if depth >= 14 || is_close {
            lines.push(next);
        } else {
            let middle = tube.slice(flow, 0.5 * (last.level + next.level));
            open.push((next, depth + 1));
            open.push((middle, depth + 1));
        }
    }
    let mut at = 0.0;
    let mut slices: Vec<(f32, Loop)> = Vec::with_capacity(lines.len());
    for line in lines {
        if let Some((_, last)) = slices.last() {
            at += last.gap(&line).max(last.middle().distance(line.middle()));
        }
        slices.push((at, line));
    }
    slices
}

/// How many edges go around each tube, so that they fit together where tubes meet.
fn around(limbs: &Limbs, slices: &[Vec<(f32, Loop)>], edge: f32) -> Result<Vec<i32>, String> {
    let wanted: Vec<f32> = slices
        .iter()
        .map(|slices| {
            let mut lengths: Vec<f32> = slices.iter().map(|(_, line)| line.length).collect();
            lengths.sort_by(f32::total_cmp);
            (lengths[lengths.len() / 2] / edge).clamp(AROUND[0] as f32, AROUND[1] as f32)
        })
        .collect();
    let counts: Vec<i32> = wanted
        .iter()
        .map(|w| 2 * (w * 0.5).round() as i32)
        .collect();
    let forks: Vec<[usize; 3]> = (0..limbs.ends.len())
        .filter(|end| limbs.ends[*end].kind != Kind::Tip)
        .map(|end| {
            let (low, high) = if limbs.ends[end].kind == Kind::Split {
                (0, 1)
            } else {
                (1, 0)
            };
            let at = |side: usize| {
                let tubes = 0..limbs.tubes.len();
                tubes
                    .filter(move |t| limbs.tubes[*t].ends[side] == end)
                    .collect::<Vec<_>>()
            };
            [at(high), at(low)]
                .concat()
                .try_into()
                .map_err(|_| "a fork is not of three limbs")
        })
        .collect::<Result<_, _>>()?;
    // Short stretches between two forks matter less than long limbs.
    let weight = |tube: usize| {
        let slices = &slices[tube];
        (slices[slices.len() - 1].0 / edge).clamp(0.3, 6.0)
    };
    let stray = |tube: usize, count: i32| weight(tube) * (count as f32 / wanted[tube]).ln().powi(2);
    // No limb may have more than the other two together, less the seam.
    let excess = |counts: &[i32], fork: &[usize; 3]| {
        let sum: i32 = fork.iter().map(|tube| counts[*tube]).sum();
        let over = |tube: &usize| 2 * counts[*tube] - sum + 2;
        fork.iter().copied().find(|tube| over(tube) > 0)
    };
    // What fits is found by small changes for the better, from different starts. That can
    // get stuck, and then one of the others goes further.
    // Limbs next to each other often can only change together.
    let mut groups: Vec<Vec<usize>> = (0..counts.len()).map(|tube| vec![tube]).collect();
    for fork in &forks {
        let [a, b, c] = *fork;
        groups.extend([vec![a, b], vec![a, c], vec![b, c], vec![a, b, c]]);
    }
    for (i, one) in forks.iter().enumerate() {
        for other in &forks[i + 1..] {
            if one.iter().any(|tube| other.contains(tube)) {
                let mut both = [*one, *other].concat();
                both.sort_unstable();
                both.dedup();
                let pairs = both.iter().flat_map(|a| both.iter().map(|b| vec![*a, *b]));
                groups.extend(pairs.filter(|pair| pair[0] < pair[1]));
                groups.push(both);
            }
        }
    }
    let improve = |mut counts: Vec<i32>| {
        // Lowering the largest always works in the end, as four around everything fits.
        while let Some(big) = forks.iter().find_map(|fork| excess(&counts, fork)) {
            counts[big] -= 2;
        }
        loop {
            let mut best = (-1e-5, None);
            for group in &groups {
                for change in [-2, 2] {
                    let gain = |tube: &usize| {
                        stray(*tube, counts[*tube] + change) - stray(*tube, counts[*tube])
                    };
                    let gain: f32 = group.iter().map(gain).sum();
                    let too_few = |tube: &usize| counts[*tube] + change < AROUND[0];
                    if gain >= best.0 || group.iter().any(too_few) {
                        continue;
                    }
                    let mut tried = counts.clone();
                    for tube in group {
                        tried[*tube] += change;
                    }
                    if forks.iter().all(|fork| excess(&tried, fork).is_none()) {
                        best = (gain, Some(tried));
                    }
                }
            }
            match best.1 {
                Some(better) => counts = better,
                None => return counts,
            }
        }
    };
    let most = counts.iter().copied().max().unwrap_or(AROUND[0]);
    let starts = [
        counts.clone(),
        vec![AROUND[0]; counts.len()],
        vec![most; counts.len()],
    ];
    let total = |counts: &Vec<i32>| -> f32 {
        counts
            .iter()
            .enumerate()
            .map(|(tube, count)| stray(tube, *count))
            .sum()
    };
    let found = starts.into_iter().map(improve);
    let best = found
        .min_by(|a, b| total(a).total_cmp(&total(b)))
        .expect("three starts");
    Ok(best)
}

impl Mesh {
    /// The point of the surface that is furthest from this mesh, and how far it is.
    fn farthest(&self, dense: &Dense) -> (u32, f32) {
        let middles = self
            .quads
            .iter()
            .map(|q| q.map(|i| self.points[i as usize]));
        let middles = middles.map(|corners| corners.iter().sum::<Vec3>() * 0.25);
        let places: Vec<Vec3> = middles.chain(self.points.iter().copied()).collect();
        let away = dense.points.par_iter().map(|p| {
            let squares = places.iter().map(|q| q.distance_squared(*p));
            squares.fold(f32::INFINITY, f32::min)
        });
        let farthest = away.enumerate().max_by(|a, b| a.1.total_cmp(&b.1));
        farthest.map_or((0, 0.0), |(i, square)| (i as u32, square.sqrt()))
    }

    /// Cuts every quad in four.
    fn cut(&self) -> Self {
        let mut points = self.points.clone();
        let mut middles = std::collections::HashMap::new();
        let mut quads = Vec::with_capacity(self.quads.len() * 4);
        for quad in &self.quads {
            let corners = quad.map(|i| self.points[i as usize]);
            let sides: [u32; 4] = std::array::from_fn(|k| {
                let (a, b) = (quad[k], quad[(k + 1) % 4]);
                *middles.entry((a.min(b), a.max(b))).or_insert_with(|| {
                    points.push(self.points[a as usize].midpoint(self.points[b as usize]));
                    points.len() as u32 - 1
                })
            });
            points.push(corners.iter().sum::<Vec3>() * 0.25);
            let center = points.len() as u32 - 1;
            for k in 0..4 {
                quads.push([quad[k], sides[k], center, sides[(k + 3) % 4]]);
            }
        }
        Self {
            points,
            quads,
            fixed: self.fixed.clone(),
        }
    }

    /// 1 if a quad has only right angles, 0 if a corner is flat, less if it is folded
    /// over. `normals` are those of the surface, one for each point.
    fn squareness(&self, quad: usize, normals: &[Vec3]) -> f32 {
        let quad = self.quads[quad];
        let corners = (0..4).map(|k| {
            let [before, at, after] = [k + 3, k, k + 1].map(|k| quad[k % 4] as usize);
            let p = self.points[at];
            let (next, last) = (self.points[after] - p, self.points[before] - p);
            let turn = next.normalize_or_zero().cross(last.normalize_or_zero());
            turn.dot(normals[at])
        });
        let worst = corners.fold(1.0, f32::min);
        // Slivers count as bad too.
        let place = |k: usize| self.points[quad[k % 4] as usize];
        let sides: [f32; 4] = std::array::from_fn(|k| place(k).distance(place(k + 1)));
        let [short, long] = [
            sides.iter().copied().fold(f32::INFINITY, f32::min),
            sides.iter().copied().fold(1e-9, f32::max),
        ];
        if worst > 0.0 {
            worst * (4.0 * short / long).min(1.0)
        } else {
            worst
        }
    }

    fn neighbors(&self) -> Vec<Vec<u32>> {
        let mut near = vec![Vec::new(); self.points.len()];
        for quad in &self.quads {
            for k in 0..4 {
                near[quad[k] as usize].push(quad[(k + 1) % 4]);
            }
        }
        near
    }
}

/// Evens out a mesh along the surface. The points closest to the `tips` are put right on
/// them and stay there, which keeps claws sharp.
fn ease(surface: Surface, mesh: &mut Mesh, tips: &[Vec3], rounds: usize) {
    let near = mesh.neighbors();
    let mut free = vec![true; near.len()];
    mesh.points
        .par_iter_mut()
        .for_each(|p| *p = surface.settle(*p));
    for i in &mesh.fixed {
        free[*i as usize] = false;
    }
    for tip in tips {
        let away = |i: &usize| mesh.points[*i].distance_squared(*tip);
        let closest = (0..near.len()).min_by(|a, b| away(a).total_cmp(&away(b)));
        if let Some(i) = closest {
            mesh.points[i] = surface.settle(*tip);
            free[i] = false;
        }
    }
    let mut faces = vec![Vec::new(); near.len()];
    for (i, quad) in mesh.quads.iter().enumerate() {
        quad.iter()
            .for_each(|corner| faces[*corner as usize].push(i));
    }
    let normal = |p: Vec3| surface.gradient(p).normalize_or_zero();
    let mut normals: Vec<Vec3> = mesh.points.par_iter().map(|p| normal(*p)).collect();
    for _ in 0..rounds {
        let old = &mesh.points;
        let moved: Vec<Option<(Vec3, Vec3)>> = (0..old.len())
            .into_par_iter()
            .map(|i| {
                let p = old[i];
                // The way to each neighbor over the surface, and not through the flesh. The
                // shortcut would pull thin limbs with few edges around them together.
                let ways = near[i].iter().map(|n| {
                    let way = old[*n as usize] - p;
                    way.reject_from_normalized(normals[i]).normalize_or_zero() * way.length()
                });
                let way = ways.sum::<Vec3>() / near[i].len() as f32;
                free[i].then(|| {
                    let p = surface.settle(p + way * 0.5);
                    (p, normal(p))
                })
            })
            .collect();
        for (i, moved) in moved.into_iter().enumerate() {
            let Some((p, normal)) = moved else { continue };
            let worst = |mesh: &Mesh, normals: &[Vec3]| {
                let squareness = faces[i].iter().map(|quad| mesh.squareness(*quad, normals));
                squareness.fold(1.0, f32::min)
            };
            let was = worst(mesh, &normals);
            let old = (mesh.points[i], normals[i]);
            (mesh.points[i], normals[i]) = (p, normal);
            // No step may spoil a quad. A loop could slip off its limb otherwise.
            if worst(mesh, &normals) < was.min(SQUARE_ENOUGH) {
                (mesh.points[i], normals[i]) = old;
            }
        }
    }
    // What is still folded over sits in sharp creases. There, points look around for a
    // better place.
    for round in 0..UNFOLD {
        let reach = 0.3 * 0.8f32.powi(round);
        for i in (0..near.len()).filter(|i| free[*i]) {
            let worst = |mesh: &Mesh, normals: &[Vec3]| {
                let squareness = faces[i].iter().map(|quad| mesh.squareness(*quad, normals));
                squareness.fold(1.0, f32::min)
            };
            let mut best = (worst(mesh, &normals), mesh.points[i], normals[i]);
            if best.0 > 0.2 {
                continue;
            }
            let (from, up) = (mesh.points[i], normals[i]);
            let away = near[i]
                .iter()
                .map(|n| mesh.points[*n as usize].distance(from));
            let step = reach * away.sum::<f32>() / near[i].len() as f32;
            let across = up.any_orthonormal_vector();
            for k in 0..8 {
                let (sin, cos) = (k as f32 * TAU / 8.0).sin_cos();
                let p = surface.settle(from + (across * cos + up.cross(across) * sin) * step);
                (mesh.points[i], normals[i]) = (p, normal(p));
                let score = worst(mesh, &normals);
                if score > best.0 {
                    best = (score, p, normals[i]);
                }
            }
            (mesh.points[i], normals[i]) = (best.1, best.2);
        }
    }
}
