//! Rings of quads around the eyes, the last of which are the lids.
//!
//! The cage is made as if there were no eyes. Then the quads where an eye goes are taken
//! out, and rings lead from the edge of that hole over the lids and around the socket behind
//! them, so that an eye still looks right when somebody takes out its ball.

use crate::maps::{HashMap, HashSet};
use std::f32::consts::{PI, TAU};

use flesh_kernel::{PosedEye, Vec3};
use glam::Vec2;

use crate::{Mesh, Surface, cage::across};

/// The hole for an eye reaches at least this far from it. This and the next are relative to
/// the radius of the ball.
const HOLE: f32 = 1.45;
/// How far the first ring around the lids is from them, but at most halfway to the edge of
/// the hole.
const RING: f32 = 0.35;
/// Where rings are on a lid, for [`PosedEye::lid`]: its outside and behind it, and then
/// around the hollow of a round socket.
const OVER: [f32; 4] = [2.0, 0.0, -0.35, -0.7];

/// A point on a lid. See [`PosedEye::lid`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct Lid {
    pub point: u32,
    /// The place of its eye among those of the field.
    pub eye: usize,
    way: Vec2,
    over: f32,
}

/// How often the lift of the lids is evened out along them.
const EVEN: usize = 6;
/// How many rings of points around lids belong to the fold that skin makes there.
const BESIDE: usize = 4;

impl Mesh {
    /// The points in the skin right around lids, without those of the lids.
    pub(crate) fn beside_lids(&self, near: &[Vec<u32>]) -> Vec<usize> {
        let lids: HashSet<usize> = self.lids.iter().map(|lid| lid.point as usize).collect();
        let mut all = lids.clone();
        let mut edge: Vec<usize> = lids.iter().copied().collect();
        for _ in 0..BESIDE {
            let around = edge.iter().flat_map(|i| &near[*i]).map(|n| *n as usize);
            edge = around.filter(|n| all.insert(*n)).collect();
        }
        let mut beside: Vec<usize> = all.difference(&lids).copied().collect();
        beside.sort_unstable();
        beside
    }
}

/// Evens out how far the points of the skin around lids went from where they were in the
/// `smooth` mesh. In the fold there, some land on the lid and their neighbors on the skin.
pub(crate) fn even_beside(mesh: &mut Mesh, smooth: &[Vec3]) {
    if mesh.lids.is_empty() {
        return;
    }
    let near = mesh.neighbors();
    let beside = mesh.beside_lids(&near);
    for _ in 0..EVEN {
        let went = |i: usize| mesh.points[i] - smooth[i];
        let evened = beside.iter().map(|i| {
            let around: Vec3 = near[*i].iter().map(|n| went(*n as usize)).sum();
            0.5 * (went(*i) + around / near[*i].len() as f32)
        });
        let evened: Vec<Vec3> = evened.collect();
        for (i, went) in beside.iter().zip(evened) {
            mesh.points[*i] = smooth[*i] + went;
        }
    }
}

/// Puts the points of the lids where they belong.
pub(crate) fn place(surface: Surface, mesh: &mut Mesh) {
    let places: Vec<Vec3> = mesh
        .lids
        .iter()
        .map(|lid| surface.eyes()[lid.eye].lid(lid.way, lid.over))
        .collect();
    // Skin that flows into the lids can lift them a bit.
    let lifts = mesh.lids.iter().zip(&places).map(|(lid, p)| {
        let eye = &surface.eyes()[lid.eye];
        let most = if eye.has_ball { 0.15 } else { 0.5 } * eye.size;
        let is_out = lid.over >= 1.0;
        is_out.then(|| (surface.settle(*p) - *p).clamp_length_max(most))
    });
    let mut lifts: Vec<Option<Vec3>> = lifts.collect();
    // Where the skin and a lid meet at an angle, some points go to one and their neighbors to
    // the other, which looks like scratches.
    let index: HashMap<u32, usize> = (0..places.len()).map(|i| (mesh.lids[i].point, i)).collect();
    let mut beside = vec![Vec::new(); places.len()];
    for quad in &mesh.quads {
        for k in 0..4 {
            let ends = [quad[k], quad[(k + 1) % 4]].map(|p| index.get(&p).copied());
            let [Some(a), Some(b)] = ends else { continue };
            let is_along = (mesh.lids[a].over - mesh.lids[b].over).abs() < 1e-4;
            if is_along && lifts[a].is_some() && lifts[b].is_some() {
                beside[a].push(b);
                beside[b].push(a);
            }
        }
    }
    for _ in 0..EVEN {
        let evened = lifts.iter().zip(&beside).map(|(lift, beside)| {
            let others: Vec3 = beside.iter().filter_map(|i| lifts[*i]).sum();
            lift.map(|lift| match beside.len() {
                0 => lift,
                count => 0.5 * (lift + others / count as f32),
            })
        });
        lifts = evened.collect();
    }
    for ((lid, p), lift) in mesh.lids.iter().zip(places).zip(lifts) {
        mesh.points[lid.point as usize] = p + lift.unwrap_or(Vec3::ZERO);
    }
}

/// The points of lids after every quad is cut in four: the old ones, those between two of
/// them, and those between four.
pub(crate) fn cut(
    lids: &[Lid],
    middles: &HashMap<(u32, u32), u32>,
    quads: &[[u32; 4]],
    center: impl Fn(usize) -> u32,
) -> Vec<Lid> {
    if lids.is_empty() {
        return Vec::new();
    }
    let known: HashMap<u32, Lid> = lids.iter().map(|lid| (lid.point, *lid)).collect();
    let between = |point: u32, ends: &[u32]| -> Option<Lid> {
        let ends: Option<Vec<Lid>> = ends.iter().map(|i| known.get(i).copied()).collect();
        let ends = ends?;
        let way = ends.iter().map(|lid| lid.way).sum::<Vec2>() / ends.len() as f32;
        let over = ends.iter().map(|lid| lid.over).sum::<f32>() / ends.len() as f32;
        // Between opposite ones is the middle.
        let is_middle = way.length() < 0.05;
        Some(Lid {
            point,
            eye: ends[0].eye,
            way: way.normalize_or_zero() * if is_middle { 0.0 } else { 1.0 },
            over: if is_middle { -1.0 } else { over },
        })
    };
    let sides = middles.iter();
    let sides = sides.filter_map(|((a, b), point)| between(*point, &[*a, *b]));
    let centers = quads.iter().enumerate();
    let centers = centers.filter_map(|(i, quad)| between(center(i), quad));
    let mut all: Vec<Lid> = lids.iter().copied().chain(sides).chain(centers).collect();
    all.sort_by_key(|lid| lid.point);
    all
}

/// Cuts holes into a mesh of smooth skin and fills them with rings that end at the lids. An
/// eye that there is no room for is left out.
pub(crate) fn sew(surface: Surface, mesh: &mut Mesh) {
    let eyes = surface.eyes();
    let mut gone = vec![false; mesh.quads.len()];
    let mut is_done = vec![false; eyes.len()];
    let faces = faces(mesh);
    let other_quads = other_quads(mesh);
    for (i, eye) in eyes.iter().enumerate() {
        if is_done[i] {
            continue;
        }
        let twin = if mesh.twin.is_empty() {
            None
        } else {
            let there = across(mesh.middle, eye.center);
            let twin = eyes
                .iter()
                .position(|other| other.center.distance(there) < 0.05 * eye.size);
            // Without it, the two sides would not match.
            let Some(twin) = twin else { continue };
            Some(twin)
        };
        let hole = Hole {
            mesh,
            faces: &faces,
            other_quads: &other_quads,
            gone: &gone,
            eye,
            is_middle: twin == Some(i),
        };
        let Some((quads, edge)) = hole.find() else {
            continue;
        };
        // On a tiny head an eye can reach into the mouth, whose lips have to stay whole.
        let mut points = quads.iter().flat_map(|quad| mesh.quads[*quad]);
        if points.any(|p| !edge.contains(&p) && mesh.lips.iter().any(|lip| lip.point == p)) {
            continue;
        }
        let count = edge.len();
        let twins: Vec<u32> = match twin {
            Some(_) => edge.iter().map(|p| mesh.twin[*p as usize]).collect(),
            None => Vec::new(),
        };
        let mut ways = ways(mesh, eye, &edge);
        let flipped = |way: Vec2| Vec2::new(-way.x, way.y);
        if twin == Some(i) {
            let places: Option<Vec<usize>> = twins
                .iter()
                .map(|p| edge.iter().position(|q| q == p))
                .collect();
            let Some(places) = places.filter(|places| places[0] % 2 == 0) else {
                continue;
            };
            for (k, other) in places.iter().enumerate() {
                if k <= *other {
                    ways[*other] = flipped(ways[k]);
                }
                if k == *other {
                    ways[k] = Vec2::new(0.0, ways[k].y.signum());
                }
            }
            let patch = Patch::add(surface, mesh, i, &edge, &ways);
            for ring in &patch.rings {
                for (k, other) in places.iter().enumerate() {
                    mesh.twin[ring[k] as usize] = ring[*other];
                }
            }
            if let Some(middle) = patch.middle {
                mesh.twin[middle as usize] = middle;
            }
        } else {
            let patch = Patch::add(surface, mesh, i, &edge, &ways);
            if let Some(j) = twin {
                // Seen from outside, the other side goes around the other way.
                let back = |k: usize| (count - k) % count;
                let edge: Vec<u32> = (0..count).map(|k| twins[back(k)]).collect();
                let ways: Vec<Vec2> = (0..count).map(|k| flipped(ways[back(k)])).collect();
                let other = Patch::add(surface, mesh, j, &edge, &ways);
                for (ring, others) in patch.rings.iter().zip(&other.rings) {
                    for k in 0..count {
                        let (a, b) = (ring[k], others[back(k)]);
                        (mesh.twin[a as usize], mesh.twin[b as usize]) = (b, a);
                    }
                }
                if let (Some(a), Some(b)) = (patch.middle, other.middle) {
                    (mesh.twin[a as usize], mesh.twin[b as usize]) = (b, a);
                }
                is_done[j] = true;
                quads
                    .iter()
                    .for_each(|quad| gone[other_quads[*quad]] = true);
            }
        }
        quads.iter().for_each(|quad| gone[*quad] = true);
    }
    tidy(mesh, &gone);
}

/// The quads around every point.
pub(crate) fn faces(mesh: &Mesh) -> Vec<Vec<usize>> {
    let mut faces = vec![Vec::new(); mesh.points.len()];
    for (i, quad) in mesh.quads.iter().enumerate() {
        quad.iter().for_each(|p| faces[*p as usize].push(i));
    }
    faces
}

/// The same quad on the other side, for each. Empty if the mesh has no sides.
pub(crate) fn other_quads(mesh: &Mesh) -> Vec<usize> {
    if mesh.twin.is_empty() {
        return Vec::new();
    }
    let sorted = |mut quad: [u32; 4]| {
        quad.sort_unstable();
        quad
    };
    let places = mesh.quads.iter().enumerate();
    let places: HashMap<_, _> = places.map(|(i, quad)| (sorted(*quad), i)).collect();
    let quads = mesh.quads.iter();
    quads
        .map(|quad| places[&sorted(quad.map(|p| mesh.twin[p as usize]))])
        .collect()
}

struct Hole<'a> {
    mesh: &'a Mesh,
    faces: &'a [Vec<usize>],
    other_quads: &'a [usize],
    /// Quads that other eyes have taken.
    gone: &'a [bool],
    eye: &'a PosedEye,
    /// Whether the middle of the creature goes through the eye.
    is_middle: bool,
}

impl Hole<'_> {
    /// The quads to take out for an eye, and the points around them, counterclockwise.
    fn find(&self) -> Option<(HashSet<usize>, Vec<u32>)> {
        let (eye, mesh) = (self.eye, self.mesh);
        let seat = eye.center + eye.turn * Vec3::Z * (0.9 * eye.size);
        let away = |i: &usize| mesh.points[*i].distance(seat);
        // Not those of the lids that other eyes got.
        let points = 0..self.faces.len();
        let nearest = points.min_by(|a, b| away(a).total_cmp(&away(b)))?;
        let mut best = self.grown(&HashSet::default(), nearest);
        if best.is_none() {
            // The one quad that it is in.
            let away = |i: &usize| {
                let corners = mesh.quads[*i].map(|p| mesh.points[p as usize]);
                (corners.iter().sum::<Vec3>() * 0.25).distance(seat)
            };
            let around = self.faces[nearest].iter().copied();
            let quad = around.min_by(|a, b| away(a).total_cmp(&away(b)))?;
            best = self.checked(HashSet::from_iter([quad]));
        }
        let mut best = best?;
        loop {
            let near = best.1.iter().map(|p| *p as usize);
            let mut near: Vec<usize> = near.filter(|p| away(p) < HOLE * eye.size).collect();
            near.sort_by(|a, b| away(a).total_cmp(&away(b)));
            let Some(more) = near.into_iter().find_map(|p| self.grown(&best.0, p)) else {
                return Some(best);
            };
            best = more;
        }
    }

    /// A hole that also has all quads around a point, if it is still a good one.
    fn grown(&self, quads: &HashSet<usize>, point: usize) -> Option<(HashSet<usize>, Vec<u32>)> {
        let mut quads = quads.clone();
        quads.extend(&self.faces[point]);
        self.checked(quads)
    }

    fn checked(&self, mut quads: HashSet<usize>) -> Option<(HashSet<usize>, Vec<u32>)> {
        if !self.other_quads.is_empty() {
            let others: HashSet<usize> = quads.iter().map(|quad| self.other_quads[*quad]).collect();
            if self.is_middle {
                quads.extend(others);
            } else if !quads.is_disjoint(&others) {
                return None;
            }
        }
        if quads.iter().any(|quad| self.gone[*quad]) {
            return None;
        }
        let edge = edge(self.mesh, &quads)?;
        Some((quads, edge))
    }
}

/// The points around some quads, counterclockwise. `None` unless those are one patch without
/// holes.
pub(crate) fn edge(mesh: &Mesh, quads: &HashSet<usize>) -> Option<Vec<u32>> {
    let sides: HashSet<(u32, u32)> = quads
        .iter()
        .flat_map(|quad| {
            let quad = mesh.quads[*quad];
            (0..4).map(move |k| (quad[k], quad[(k + 1) % 4]))
        })
        .collect();
    let edge = sides.iter().filter(|(a, b)| !sides.contains(&(*b, *a)));
    let mut next = HashMap::default();
    let mut count = 0;
    for (a, b) in edge {
        count += 1;
        next.insert(*a, *b);
    }
    // Always the same one, whatever order they came in.
    let first = *next.keys().min()?;
    let mut line = vec![first];
    while let Some(p) = next.get(&line[line.len() - 1]).filter(|p| **p != first) {
        line.push(*p);
        if line.len() > count {
            return None;
        }
    }
    // One edge all around, and nothing but quads within.
    let points: HashSet<u32> = sides.iter().map(|side| side.0).collect();
    let edges = (sides.len() + count) / 2;
    let is_disc = points.len() + quads.len() == edges + 1;
    (line.len() == count && is_disc).then_some(line)
}

/// Which way each point on the edge of a hole is from the eye. Two of them get its corners,
/// and the others are spread evenly between.
fn ways(mesh: &Mesh, eye: &PosedEye, edge: &[u32]) -> Vec<Vec2> {
    let count = edge.len();
    let flat = edge.iter().map(|p| {
        let q = eye.turn.inverse() * (mesh.points[*p as usize] - eye.center);
        q.truncate().normalize_or_zero()
    });
    let flat: Vec<Vec2> = flat.collect();
    let most = |skip: Option<usize>, sign: f32| {
        let is_apart = |k: &usize| {
            skip.is_none_or(|skip| {
                let gap = (*k + count - skip) % count;
                gap.min(count - gap) >= count / 4
            })
        };
        let points = (0..count).filter(is_apart);
        points.max_by(|a, b| (sign * flat[*a].x).total_cmp(&(sign * flat[*b].x)))
    };
    let first = most(None, 1.0).unwrap_or(0);
    let last = most(Some(first), -1.0).unwrap_or((first + count / 2) % count);
    let upper = (last + count - first) % count;
    let ways = (0..count).map(|k| {
        let from = (k + count - first) % count;
        let angle = if from <= upper {
            PI * from as f32 / upper as f32
        } else {
            PI + PI * (from - upper) as f32 / (count - upper) as f32
        };
        Vec2::from_angle(angle % TAU)
    });
    ways.collect()
}

/// What fills a hole.
struct Patch {
    /// From the outside to behind the lids.
    rings: Vec<Vec<u32>>,
    middle: Option<u32>,
}

impl Patch {
    fn add(surface: Surface, mesh: &mut Mesh, index: usize, edge: &[u32], ways: &[Vec2]) -> Self {
        let eye = &surface.eyes()[index];
        let count = edge.len();
        let mut rings = Vec::new();
        let ring = edge.iter().zip(ways).map(|(p, way)| {
            let (from, to) = (eye.lid(*way, 2.0), mesh.points[*p as usize]);
            let part = (RING * eye.size / from.distance(to).max(1e-9)).min(0.5);
            surface.settle(from.lerp(to, part))
        });
        let ring: Vec<Vec3> = ring.collect();
        rings.push(ring.into_iter().map(|p| push(mesh, p)).collect::<Vec<_>>());
        let rings_in = if eye.is_round { OVER.len() } else { 2 };
        for over in OVER.into_iter().take(rings_in) {
            let ring = ways.iter().map(|way| {
                let point = push(mesh, eye.lid(*way, over));
                mesh.lids.push(Lid {
                    point,
                    eye: index,
                    way: *way,
                    over,
                });
                point
            });
            rings.push(ring.collect());
        }
        let mut outer = edge;
        for ring in &rings {
            for k in 0..count {
                let next = (k + 1) % count;
                mesh.quads
                    .push([outer[k], outer[next], ring[next], ring[k]]);
            }
            outer = ring;
        }
        let middle = if let [a, b, c, d] = *outer {
            mesh.quads.push([a, b, c, d]);
            None
        } else {
            let point = push(mesh, eye.lid(Vec2::ZERO, -1.0));
            mesh.lids.push(Lid {
                point,
                eye: index,
                way: Vec2::ZERO,
                over: -1.0,
            });
            for k in (0..count).step_by(2) {
                let [b, c] = [1, 2].map(|on| outer[(k + on) % count]);
                mesh.quads.push([point, outer[k], b, c]);
            }
            Some(point)
        };
        Self { rings, middle }
    }
}

/// Adds a point, which has no twin yet.
pub(crate) fn push(mesh: &mut Mesh, p: Vec3) -> u32 {
    let point = mesh.points.len() as u32;
    mesh.points.push(p);
    if !mesh.twin.is_empty() {
        mesh.twin.push(point);
    }
    point
}

/// Leaves out quads, and the points that only they had.
pub(crate) fn tidy(mesh: &mut Mesh, gone: &[bool]) {
    let mut index = 0..;
    mesh.quads.retain(|_| {
        let i = index.next().unwrap_or(usize::MAX);
        !gone.get(i).is_some_and(|gone| *gone)
    });
    const NONE: u32 = u32::MAX;
    let mut names = vec![NONE; mesh.points.len()];
    mesh.quads
        .iter()
        .flatten()
        .for_each(|p| names[*p as usize] = 0);
    let mut kept = Vec::new();
    for (i, name) in names.iter_mut().enumerate() {
        if *name != NONE {
            *name = kept.len() as u32;
            kept.push(i);
        }
    }
    let name = |p: u32| names[p as usize];
    mesh.points = kept.iter().map(|i| mesh.points[*i]).collect();
    if !mesh.twin.is_empty() {
        mesh.twin = kept.iter().map(|i| name(mesh.twin[*i])).collect();
    }
    mesh.quads.iter_mut().flatten().for_each(|p| *p = name(*p));
    mesh.fixed.retain(|p| name(*p) != NONE);
    mesh.fixed.iter_mut().for_each(|p| *p = name(*p));
    mesh.lips
        .iter_mut()
        .for_each(|lip| lip.point = name(lip.point));
    mesh.lids
        .iter_mut()
        .for_each(|lid| lid.point = name(lid.point));
}
