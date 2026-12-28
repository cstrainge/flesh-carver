use crate::maps::HashMap;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};

use flesh_kernel::Vec3;
use glam::{DVec2, Vec2};
use rayon::prelude::*;

use crate::{Mesh, flatten::Sheet};

/// Where a quad lies when its piece of the surface is flat, in meters.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Flat {
    /// The island that it is part of.
    pub island: u32,
    pub corners: [Vec2; 4],
}

/// Skin may be stretched or squeezed by this much before it is cut open some more.
const STRETCHED: f64 = 1.45;
/// The most cuts to make in one island. More would leave it in shreds.
const CUTS: usize = 10;
/// Rounds of evening out an island, roughly and then finely.
const ROUNDS: [usize; 2] = [150, 25];
/// Islands with fewer quads of the coarsest mesh go to a neighbor.
const CRUMB: usize = 6;
/// The longest that an island may be, relative to a square with all of the surface. A longer
/// one would leave much of the texture empty.
const LONG: f32 = 1.0;

type Edge = (u32, u32);
/// Quads of the finest mesh with their corners laid flat.
type Island = Vec<(u32, [Vec2; 4])>;

fn edge(a: u32, b: u32) -> Edge {
    (a.min(b), a.max(b))
}

fn sides(quad: &[u32; 4]) -> [(u32, u32); 4] {
    std::array::from_fn(|k| (quad[k], quad[(k + 1) % 4]))
}

/// Cuts a surface into islands and lays them flat. `meshes` go from the coarsest to the
/// finest, each with four quads for every one before, and share the result. `limbs` says
/// which quads of the coarsest belong together. Seams go where `shown` is low, which says
/// how much each of its points can be seen.
pub(crate) fn unwrap(meshes: &[Mesh], limbs: &[u32], shown: &[f32]) -> Vec<Vec<Flat>> {
    let (cage, finest) = (&meshes[0], &meshes[meshes.len() - 1]);
    let limbs = tidied(cage, limbs);
    let mut parts: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for (quad, limb) in limbs.iter().enumerate() {
        parts.entry(*limb).or_default().push(quad as u32);
    }
    let parts: Vec<Vec<u32>> = parts.into_values().flat_map(|p| pieces(cage, &p)).collect();

    // The other side of the creature gets the same islands, turned over.
    let twins = twin_quads(cage);
    let is_first = |part: &Vec<u32>| {
        twins.is_empty() || {
            let least = part.iter().min();
            let twin = part.iter().map(|quad| &twins[*quad as usize]).min();
            least <= twin
        }
    };
    let longest = LONG * cage.area().sqrt();
    let lay = |parts: Vec<&Vec<u32>>| -> Vec<Island> {
        let islands = parts.into_par_iter();
        let islands = islands.flat_map_iter(|part| opened(cage, finest, part, shown, longest));
        islands.collect()
    };
    let islands = lay(parts.iter().filter(|part| is_first(part)).collect());

    let each = finest.quads.len() / cage.quads.len();
    let mut flats: Vec<Option<Flat>> = vec![None; finest.quads.len()];
    let mut count = 0;
    for island in &islands {
        for (quad, corners) in island {
            flats[*quad as usize] = Some(Flat {
                island: count,
                corners: *corners,
            });
        }
        count += 1;
    }
    if !twins.is_empty() {
        let twins = twin_quads(finest);
        for island in &islands {
            let mut is_new = false;
            for (quad, corners) in island {
                let twin = twins[*quad as usize] as usize;
                if flats[twin].is_some() {
                    continue;
                }
                is_new = true;
                let here = finest.quads[*quad as usize].map(|i| finest.twin[i as usize]);
                let there = finest.quads[twin].map(|i| {
                    let k = here.iter().position(|other| *other == i);
                    let p = corners[k.expect("twins have the same corners")];
                    Vec2::new(-p.x, p.y)
                });
                flats[twin] = Some(Flat {
                    island: count,
                    corners: there,
                });
            }
            count += u32::from(is_new);
        }
    }
    // Where limbs did not end at the same quads on both sides, some are left.
    let left = (0..cage.quads.len()).filter(|quad| flats[quad * each].is_none());
    let left: Vec<u32> = left.map(|quad| quad as u32).collect();
    for island in lay(pieces(cage, &left).iter().collect()) {
        for (quad, corners) in island {
            flats[quad as usize] = Some(Flat {
                island: count,
                corners,
            });
        }
        count += 1;
    }
    let flats: Vec<Flat> = flats
        .into_iter()
        .map(|flat| flat.expect("every quad is on an island"))
        .collect();
    debug_assert_eq!(flats.len(), each * cage.quads.len());

    // The first corner of every quarter is a corner of the quad it was cut from.
    let mut all = vec![flats];
    for _ in 1..meshes.len() {
        let finer = &all[all.len() - 1];
        let coarser = finer.chunks(4).map(|quarters| Flat {
            island: quarters[0].island,
            corners: std::array::from_fn(|k| quarters[k].corners[0]),
        });
        all.push(coarser.collect());
    }
    all.reverse();
    all
}

/// The quad on the other side for every quad, or nothing if the mesh has no sides.
fn twin_quads(mesh: &Mesh) -> Vec<u32> {
    if mesh.twin.is_empty() {
        return Vec::new();
    }
    let sorted = |mut quad: [u32; 4]| {
        quad.sort_unstable();
        quad
    };
    let places: HashMap<[u32; 4], u32> = mesh
        .quads
        .iter()
        .enumerate()
        .map(|(i, quad)| (sorted(*quad), i as u32))
        .collect();
    let twin = |quad: &[u32; 4]| places.get(&sorted(quad.map(|i| mesh.twin[i as usize])));
    let twins: Option<Vec<u32>> = mesh.quads.iter().map(|quad| twin(quad).copied()).collect();
    twins.unwrap_or_default()
}

/// The quads on either side of every edge.
fn beside(mesh: &Mesh) -> HashMap<Edge, Vec<u32>> {
    let mut beside: HashMap<Edge, Vec<u32>> = HashMap::default();
    for (i, quad) in mesh.quads.iter().enumerate() {
        for (a, b) in sides(quad) {
            beside.entry(edge(a, b)).or_default().push(i as u32);
        }
    }
    beside
}

/// The same limbs with straighter borders and without crumbs.
fn tidied(mesh: &Mesh, limbs: &[u32]) -> Vec<u32> {
    let beside = beside(mesh);
    let near = |quad: usize| {
        sides(&mesh.quads[quad]).map(|(a, b)| {
            let other = beside[&edge(a, b)].iter().find(|q| **q != quad as u32);
            other.copied().unwrap_or(quad as u32)
        })
    };
    let near: Vec<[u32; 4]> = (0..limbs.len()).map(near).collect();
    let mut limbs = limbs.to_vec();
    for _ in 0..4 {
        let old = limbs.clone();
        for (i, near) in near.iter().enumerate() {
            let around = near.map(|n| old[n as usize]);
            let most = around.iter().find(|limb| {
                **limb != old[i] && around.iter().filter(|other| other == limb).count() >= 3
            });
            limbs[i] = most.copied().unwrap_or(old[i]);
        }
    }
    // Every piece on its own, so that a crumb can move without the rest of its limb.
    let mut parts: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for (quad, limb) in limbs.iter().enumerate() {
        parts.entry(*limb).or_default().push(quad as u32);
    }
    let all = parts.into_values().flat_map(|part| pieces(mesh, &part));
    for (which, piece) in all.enumerate() {
        piece
            .iter()
            .for_each(|quad| limbs[*quad as usize] = which as u32);
    }
    loop {
        let mut sizes: BTreeMap<u32, usize> = BTreeMap::new();
        limbs
            .iter()
            .for_each(|limb| *sizes.entry(*limb).or_default() += 1);
        let mut crumbs: Vec<(usize, u32)> = sizes.iter().map(|(limb, n)| (*n, *limb)).collect();
        crumbs.sort_unstable();
        let moved = crumbs
            .iter()
            .take_while(|(n, _)| *n < CRUMB)
            .any(|(_, crumb)| {
                let mut borders: BTreeMap<u32, usize> = BTreeMap::new();
                for (i, near) in near.iter().enumerate().filter(|(i, _)| limbs[*i] == *crumb) {
                    let others = near.iter().map(|n| limbs[*n as usize]);
                    others
                        .filter(|other| *other != limbs[i])
                        .for_each(|other| *borders.entry(other).or_default() += 1);
                }
                let Some((to, _)) = borders.into_iter().max_by_key(|(_, long)| *long) else {
                    return false;
                };
                let all = limbs.iter_mut().filter(|limb| **limb == *crumb);
                all.for_each(|limb| *limb = to);
                true
            });
        if !moved {
            return limbs;
        }
    }
}

/// The parts of some quads that hang together by their edges.
fn pieces(mesh: &Mesh, quads: &[u32]) -> Vec<Vec<u32>> {
    let mut at: HashMap<Edge, Vec<u32>> = HashMap::default();
    for quad in quads {
        for (a, b) in sides(&mesh.quads[*quad as usize]) {
            at.entry(edge(a, b)).or_default().push(*quad);
        }
    }
    let mut left: BTreeSet<u32> = quads.iter().copied().collect();
    let mut pieces = Vec::new();
    while let Some(first) = left.pop_first() {
        let mut piece = vec![first];
        let mut next = 0;
        while let Some(quad) = piece.get(next).copied() {
            next += 1;
            for (a, b) in sides(&mesh.quads[quad as usize]) {
                let others = at[&edge(a, b)].iter();
                piece.extend(others.filter(|other| left.remove(other)));
            }
        }
        piece.sort_unstable();
        pieces.push(piece);
    }
    pieces
}

/// Quads cut open along some edges. A point where a cut goes through is there once for
/// each side.
struct Cut {
    quads: Vec<[usize; 4]>,
    /// The point of the mesh that each of its own is.
    from: Vec<u32>,
    /// The lines around it, each with the quads on its left.
    edges: Vec<Vec<usize>>,
}

impl Cut {
    fn new(mesh: &Mesh, part: &[u32], seams: &BTreeSet<Edge>) -> Self {
        let mut at: HashMap<(u32, u32), (usize, usize)> = HashMap::default();
        for (i, quad) in part.iter().enumerate() {
            for (k, side) in sides(&mesh.quads[*quad as usize]).into_iter().enumerate() {
                at.insert(side, (i, k));
            }
        }
        // Corners that meet across an edge are one point, unless it is cut.
        let mut same: Vec<usize> = (0..4 * part.len()).collect();
        fn root(same: &mut [usize], mut i: usize) -> usize {
            while same[i] != i {
                same[i] = same[same[i]];
                i = same[i];
            }
            i
        }
        let mut open = Vec::new();
        for (i, quad) in part.iter().enumerate() {
            for (k, (a, b)) in sides(&mesh.quads[*quad as usize]).into_iter().enumerate() {
                let next = 4 * i + (k + 1) % 4;
                match at.get(&(b, a)).filter(|_| !seams.contains(&edge(a, b))) {
                    Some((j, l)) => {
                        for (p, q) in [(4 * i + k, 4 * j + (l + 1) % 4), (next, 4 * j + l)] {
                            let (p, q) = (root(&mut same, p), root(&mut same, q));
                            same[p.max(q)] = p.min(q);
                        }
                    }
                    None => open.push((4 * i + k, next)),
                }
            }
        }
        let mut names = HashMap::default();
        let mut from = Vec::new();
        let corner: Vec<usize> = (0..4 * part.len())
            .map(|i| {
                *names.entry(root(&mut same, i)).or_insert_with(|| {
                    from.push(mesh.quads[part[i / 4] as usize][i % 4]);
                    from.len() - 1
                })
            })
            .collect();
        let after: BTreeMap<usize, usize> =
            open.iter().map(|(a, b)| (corner[*a], corner[*b])).collect();
        let mut left = after.clone();
        let mut edges = Vec::new();
        while let Some((first, mut to)) = left.pop_first() {
            let mut line = vec![first];
            while to != first {
                line.push(to);
                let Some(next) = left.remove(&to) else {
                    break;
                };
                to = next;
            }
            edges.push(line);
        }
        Self {
            quads: corner.chunks(4).map(|q| [q[0], q[1], q[2], q[3]]).collect(),
            from,
            edges,
        }
    }

    /// Whether it can be laid flat.
    fn is_disc(&self) -> bool {
        let mut lines = BTreeSet::new();
        for quad in &self.quads {
            for k in 0..4 {
                let (a, b) = (quad[k], quad[(k + 1) % 4]);
                lines.insert((a.min(b), a.max(b)));
            }
        }
        self.edges.len() == 1 && self.from.len() + self.quads.len() == lines.len() + 1
    }
}

/// Finds ways for seams over some quads.
struct Paths<'a> {
    mesh: &'a Mesh,
    /// The points next to each, and how much a seam to there would cost.
    near: BTreeMap<u32, Vec<(u32, f32)>>,
}

impl<'a> Paths<'a> {
    fn new(mesh: &'a Mesh, part: &[u32], shown: &[f32]) -> Self {
        let mut near: BTreeMap<u32, Vec<(u32, f32)>> = BTreeMap::new();
        for quad in part {
            for (a, b) in sides(&mesh.quads[*quad as usize]) {
                let long = mesh.points[a as usize].distance(mesh.points[b as usize]);
                let cost = long * 0.5 * (shown[a as usize] + shown[b as usize]);
                for (a, b) in [(a, b), (b, a)] {
                    let near = near.entry(a).or_default();
                    if near.iter().all(|(other, _)| *other != b) {
                        near.push((b, cost));
                    }
                }
            }
        }
        Self { mesh, near }
    }

    /// The cheapest way from some points to the first that is asked for, and how far every
    /// point on the way there is.
    fn find(&self, from: &BTreeSet<u32>, is_there: impl Fn(u32) -> bool) -> Vec<u32> {
        let mut far: HashMap<u32, (f32, u32)> = from.iter().map(|i| (*i, (0.0, *i))).collect();
        let mut next: BinaryHeap<(std::cmp::Reverse<Cost>, u32)> = from
            .iter()
            .map(|i| (std::cmp::Reverse(Cost(0.0)), *i))
            .collect();
        while let Some((std::cmp::Reverse(Cost(cost)), at)) = next.pop() {
            if cost > far[&at].0 {
                continue;
            }
            if is_there(at) {
                let mut path = vec![at];
                let mut at = at;
                while far[&at].1 != at {
                    at = far[&at].1;
                    path.push(at);
                }
                return path;
            }
            for (to, more) in &self.near[&at] {
                let cost = cost + more;
                if far.get(to).is_none_or(|(old, _)| cost < *old) {
                    far.insert(*to, (cost, at));
                    next.push((std::cmp::Reverse(Cost(cost)), *to));
                }
            }
        }
        Vec::new()
    }

    /// The point furthest away in space.
    fn farthest(&self, from: u32) -> u32 {
        let place = |i: &u32| self.mesh.points[*i as usize];
        let away = |i: &u32| place(i).distance_squared(place(&from));
        let farthest = self.near.keys().max_by(|a, b| away(a).total_cmp(&away(b)));
        farthest.copied().unwrap_or(from)
    }
}

#[derive(PartialEq)]
struct Cost(f32);

impl Eq for Cost {}

impl PartialOrd for Cost {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Cost {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&other.0)
    }
}

/// Lays some quads of the cage flat, as one island if that can be. Returns quads of the
/// finest mesh.
fn opened(cage: &Mesh, finest: &Mesh, part: &[u32], shown: &[f32], longest: f32) -> Vec<Island> {
    let halved = || -> Vec<Island> {
        halves(cage, part)
            .iter()
            .flat_map(|half| opened(cage, finest, half, shown, longest))
            .collect()
    };
    let paths = Paths::new(cage, part, shown);
    let mut seams = BTreeSet::new();
    let mut cut = Cut::new(cage, part, &seams);
    let add = |seams: &mut BTreeSet<Edge>, path: &[u32]| {
        let old = seams.len();
        seams.extend(path.windows(2).map(|pair| edge(pair[0], pair[1])));
        seams.len() > old
    };
    // One edge around it first.
    while !cut.is_disc() {
        let path = if cut.edges.is_empty() {
            let from = paths.farthest(cage.quads[part[0] as usize][0]);
            let to = paths.farthest(from);
            paths.find(&BTreeSet::from([from]), |i| i == to)
        } else {
            let line = |line: &Vec<usize>| -> BTreeSet<u32> {
                line.iter().map(|i| cut.from[*i]).collect()
            };
            let from = line(&cut.edges[0]);
            let others: BTreeSet<u32> = cut.edges[1..].iter().flat_map(line).collect();
            paths.find(&from, |i| others.contains(&i))
        };
        if !add(&mut seams, &path) {
            return if part.len() > 1 { halved() } else { Vec::new() };
        }
        cut = Cut::new(cage, part, &seams);
    }

    // Then a cut to wherever it stretches most.
    let mut tries = 0;
    let (cut, flat) = loop {
        let points: Vec<_> = cut
            .from
            .iter()
            .map(|i| cage.points[*i as usize].as_dvec3())
            .collect();
        let sheet = Sheet::new(&points, &cut.quads);
        let mut flat = sheet.start(&points, &cut.edges[0]);
        let is_flat = sheet.relax(&mut flat, ROUNDS[0]);
        let edge: BTreeSet<u32> = cut.edges[0].iter().map(|i| cut.from[*i]).collect();
        let stretches = sheet.stretches(&flat);
        let inside = (0..flat.len()).filter(|i| !edge.contains(&cut.from[*i]));
        let worst = inside.max_by(|a, b| stretches[*a].total_cmp(&stretches[*b]));
        let worst = worst.filter(|i| !is_flat || stretches[*i] > STRETCHED);
        let more = worst.filter(|_| tries < CUTS).map(|worst| {
            let from = BTreeSet::from([cut.from[worst]]);
            paths.find(&from, |i| edge.contains(&i))
        });
        tries += 1;
        if let Some(path) = more
            && add(&mut seams, &path)
        {
            let opened = Cut::new(cage, part, &seams);
            if opened.is_disc() {
                cut = opened;
                continue;
            }
        }
        let far = |p: &DVec2| flat.iter().map(|q| p.distance(*q)).fold(0.0, f64::max);
        let is_long = far(&flat[0]) > 0.5 * f64::from(longest)
            && flat.iter().map(far).fold(0.0, f64::max) > f64::from(longest);
        let is_bad = !is_flat || is_long || overlaps(&cut.quads, &flat);
        if is_bad && part.len() > 1 {
            return halved();
        }
        break (cut, flat);
    };

    // The finest mesh starts from there.
    let mut fine = Mesh {
        points: flat
            .iter()
            .map(|p| p.as_vec2().extend(0.0))
            .collect::<Vec<Vec3>>(),
        quads: cut.quads.iter().map(|q| q.map(|i| i as u32)).collect(),
        ..Mesh::default()
    };
    let mut each = 1;
    while each * cage.quads.len() < finest.quads.len() {
        fine = fine.cut();
        each *= 4;
    }
    let quads: Vec<u32> = part
        .iter()
        .flat_map(|quad| (0..each as u32).map(move |k| quad * each as u32 + k))
        .collect();
    let mut points = vec![glam::DVec3::ZERO; fine.points.len()];
    for (quad, own) in quads.iter().zip(&fine.quads) {
        for (i, own) in finest.quads[*quad as usize].iter().zip(own) {
            points[*own as usize] = finest.points[*i as usize].as_dvec3();
        }
    }
    let own: Vec<[usize; 4]> = fine.quads.iter().map(|q| q.map(|i| i as usize)).collect();
    let mut flat: Vec<DVec2> = fine
        .points
        .iter()
        .map(|p| p.truncate().as_dvec2())
        .collect();
    Sheet::new(&points, &own).relax(&mut flat, ROUNDS[1]);

    let turn = upright(&points, &own, &flat);
    let flat: Vec<Vec2> = flat.iter().map(|p| turn.rotate(*p).as_vec2()).collect();
    let island = quads.into_iter().zip(own);
    vec![
        island
            .map(|(quad, own)| (quad, own.map(|i| flat[i])))
            .collect(),
    ]
}

/// The turn that puts what is up on the creature up on the island.
fn upright(points: &[glam::DVec3], quads: &[[usize; 4]], flat: &[DVec2]) -> DVec2 {
    let up: DVec2 = quads
        .iter()
        .map(|[a, b, c, d]| {
            // How the height changes over the flat quad, times its area.
            let (ac, bd) = (flat[*c] - flat[*a], flat[*d] - flat[*b]);
            let (h, k) = (points[*c].y - points[*a].y, points[*d].y - points[*b].y);
            bd.perp() * -h + ac.perp() * k
        })
        .sum();
    let up = up.normalize_or(DVec2::Y);
    // From there to straight up.
    DVec2::new(up.y, up.x)
}

/// Two parts of some quads, each around one of two ends.
fn halves(mesh: &Mesh, part: &[u32]) -> Vec<Vec<u32>> {
    let place = |quad: &u32| {
        let corners = mesh.quads[*quad as usize].map(|i| mesh.points[i as usize]);
        corners.iter().sum::<Vec3>() * 0.25
    };
    let farthest = |from: Vec3| {
        let away = |quad: &&u32| place(quad).distance_squared(from);
        let quad = part.iter().max_by(|a, b| away(a).total_cmp(&away(b)));
        quad.map_or(from, place)
    };
    let one = farthest(place(&part[0]));
    let other = farthest(one);
    let (near, far): (Vec<u32>, Vec<u32>) = part.iter().partition(|quad| {
        let p = place(quad);
        p.distance_squared(one) < p.distance_squared(other)
    });
    if near.is_empty() || far.is_empty() {
        let (near, far) = part.split_at(part.len() / 2);
        return vec![near.to_vec(), far.to_vec()];
    }
    [near, far]
        .iter()
        .flat_map(|half| pieces(mesh, half))
        .collect()
}

/// Whether an island lies on top of itself somewhere.
fn overlaps(quads: &[[usize; 4]], flat: &[DVec2]) -> bool {
    const ACROSS: f64 = 200.0;
    let low = flat.iter().copied().fold(DVec2::INFINITY, DVec2::min);
    let high = flat.iter().copied().fold(DVec2::NEG_INFINITY, DVec2::max);
    let cell = (high - low).max_element() / ACROSS;
    let mut covered = BTreeSet::new();
    let mut twice = 0;
    for quad in quads {
        let corners = quad.map(|i| ((flat[i] - low) / cell).as_vec2());
        cells(corners, 0.0, |x, y| {
            twice += usize::from(!covered.insert((x, y)))
        });
    }
    // Rounding may count a cell on an edge twice.
    twice > covered.len() / 300
}

/// Every cell of a grid whose middle is in a quad, or this far from it.
pub(crate) fn cells(corners: [Vec2; 4], margin: f32, mut mark: impl FnMut(i32, i32)) {
    let low = corners.into_iter().fold(Vec2::INFINITY, Vec2::min) - margin;
    let high = corners.into_iter().fold(Vec2::NEG_INFINITY, Vec2::max) + margin;
    let halves = [[0, 1, 2], [0, 2, 3]].map(|half| half.map(|k: usize| corners[k]));
    for y in (low.y - 0.5).ceil() as i32..=(high.y - 0.5).floor() as i32 {
        for x in (low.x - 0.5).ceil() as i32..=(high.x - 0.5).floor() as i32 {
            let p = Vec2::new(x as f32, y as f32) + 0.5;
            let is_in = |half: &[Vec2; 3]| {
                let away = (0..3).map(|k| {
                    let (a, b) = (half[k], half[(k + 1) % 3]);
                    (b - a).normalize_or_zero().perp_dot(p - a)
                });
                away.fold(f32::INFINITY, f32::min) >= -margin
            };
            if halves.iter().any(is_in) {
                mark(x, y);
            }
        }
    }
}
