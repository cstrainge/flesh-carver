use flesh_kernel::Vec3;
use rayon::prelude::*;

use crate::{
    Surface,
    cage::{Mesh, across},
};

/// How many quads around a fold are ironed with it, and the rounds of pulling them flat,
/// tried one after the other.
const PATCHES: [(usize, usize); 6] = [(1, 4), (2, 6), (2, 15), (3, 10), (4, 20), (6, 30)];
/// How far from the surface a point may stay, relative to the edges around it.
const AWAY: f32 = 0.3;
/// How far a point may go when it is pulled flat, relative to the edges around it.
const REACH: f32 = 1.0;
/// Rounds of laying it back on the surface.
const LAY: usize = 14;
/// Two quads are folded onto each other if their normals are further apart than this cosine.
const FOLDED: f32 = -0.3;
/// Rounds of stretching what is left.
const STRETCH: usize = 40;
/// Skin bends sharply where the ways out at two points next to each other are further apart
/// than this cosine.
const SHARP: f32 = 0.8;
/// How many rings of points beside such a crease are rounded off with it.
const BESIDE: usize = 1;
/// Rounds of evening out the skin there, and its normals.
const ROUND: usize = 8;
const SOFT: usize = 3;
/// How far a point goes for that at most, relative to the longest edge there.
const FILL: f32 = 0.8;
/// Quads are fine from here on. 0 is folded.
const FINE: f32 = 0.3;

/// Irons out folds. In the narrow crease between two fingers, points that are pulled onto
/// the surface land on the wrong finger. So the mesh around a fold is pulled flat like a
/// cloth, and then laid back as far as it goes without folding again. Whatever is left
/// spans the bottom of the crease.
pub(crate) fn iron(surface: Surface, mesh: &mut Mesh, pins: &[Vec3]) {
    let iron = Iron::new(surface, mesh, pins);
    for (rings, rounds) in PATCHES {
        let folded: Vec<usize> = (0..mesh.points.len())
            .into_par_iter()
            .filter(|i| iron.free[*i] && iron.is_folded(mesh, *i))
            .collect();
        if folded.is_empty() {
            return;
        }
        let patches = iron.patches(mesh, &folded, rings).into_par_iter();
        let better: Vec<_> = patches
            .filter_map(|patch| iron.press(mesh, &patch, rounds))
            .collect();
        for (i, p) in better.into_iter().flatten() {
            mesh.points[i] = p;
        }
    }
}

/// Skin that is still folded back on itself after all ironing, which happens in the crack
/// between two limbs, is stretched flat between the good skin around it.
pub(crate) fn stretch(surface: Surface, mesh: &mut Mesh, pins: &[Vec3]) {
    let iron = Iron::new(surface, mesh, pins);
    let folded: Vec<usize> = (0..mesh.points.len())
        .into_par_iter()
        .filter(|i| iron.free[*i] && iron.creases(mesh, *i) > 0)
        .collect();
    if folded.is_empty() {
        return;
    }
    let patches = iron.patches(mesh, &folded, 1).into_par_iter();
    let better = patches.filter_map(|patch| {
        let mut flat = mesh.clone();
        let folds = |mesh: &Mesh| -> usize { patch.iter().map(|i| iron.creases(mesh, *i)).sum() };
        for _ in 0..STRETCH {
            for i in patch.iter().filter(|i| iron.free[**i]) {
                let near = iron.near[*i].iter().map(|n| flat.points[*n as usize]);
                let middle = near.sum::<Vec3>() / iron.near[*i].len() as f32;
                let way = middle - mesh.points[*i];
                let most = REACH * iron.edges[*i];
                put(&mut flat, *i, mesh.points[*i] + way.clamp_length_max(most));
            }
        }
        let is_better = folds(&flat) < folds(mesh);
        is_better.then(|| -> Vec<_> { patch.iter().map(|i| (*i, flat.points[*i])).collect() })
    });
    let better: Vec<_> = better.collect();
    for (i, p) in better.into_iter().flatten() {
        mesh.points[i] = p;
    }
}

/// The points along sharp creases, as between two fingers that touch, and those next to them.
/// `normals` are those of the surface. The way between two points is halved `closer` times to
/// see whether it is still as sharp.
fn creased(
    surface: Surface,
    mesh: &Mesh,
    near: &[Vec<u32>],
    normals: &[Vec3],
    closer: usize,
) -> Vec<bool> {
    let is_sharp = |i: usize, n: u32| {
        let [mut a, mut b] = [i, n as usize].map(|i| (mesh.points[i], normals[i]));
        let is_bent = |a: (Vec3, Vec3), b: (Vec3, Vec3)| a.1.dot(b.1) < SHARP;
        if !is_bent(a, b) || (b.0 - a.0).dot(b.1 - a.1) >= 0.0 {
            return false;
        }
        // Where limbs melt together it is as round as anything from close up.
        for _ in 0..closer {
            let p = a.0.midpoint(b.0);
            let middle = (p, surface.gradient(p).normalize_or_zero());
            if a.1.dot(middle.1) < b.1.dot(middle.1) {
                b = middle;
            } else {
                a = middle;
            }
        }
        is_bent(a, b)
    };
    let mut is_creased: Vec<bool> = (0..near.len())
        .into_par_iter()
        .map(|i| near[i].iter().any(|n| is_sharp(i, *n)))
        .collect();
    for _ in 0..BESIDE {
        let next = (0..near.len())
            .map(|i| is_creased[i] || near[i].iter().any(|n| is_creased[*n as usize]));
        is_creased = next.collect();
    }
    for i in mesh.held() {
        is_creased[i as usize] = false;
    }
    is_creased
}

/// Evens out the normals of the surface along sharp creases, where they face two ways.
pub(crate) fn soften(surface: Surface, mesh: &Mesh, normals: &mut [Vec3]) {
    let near = mesh.neighbors();
    let is_creased = creased(surface, mesh, &near, normals, 0);
    let flat = mesh.normals();
    let points: Vec<usize> = (0..normals.len()).filter(|i| is_creased[*i]).collect();
    for i in &points {
        normals[*i] = flat[*i];
    }
    for _ in 0..SOFT {
        let next = points.par_iter().map(|i| {
            let around: Vec3 = near[*i].iter().map(|n| normals[*n as usize]).sum();
            (normals[*i] + around / near[*i].len() as f32).normalize_or(normals[*i])
        });
        for (i, normal) in points.iter().zip(next.collect::<Vec<_>>()) {
            normals[*i] = normal;
        }
    }
}

/// Rounds sharp creases off, by about a quad. Quads that cross one at an angle have their
/// corners on one side or the other in turn, and that would show as a zigzag.
///
/// What is round for the finest mesh may be sharp for a coarse one, which has to look `closer`.
pub(crate) fn round_off(surface: Surface, mesh: &mut Mesh, pins: &[Vec3], closer: usize) {
    let points = mesh.points.par_iter();
    let normals = points.map(|p| surface.gradient(*p).normalize_or_zero());
    let normals: Vec<Vec3> = normals.collect();
    let iron = Iron::new(surface, mesh, pins);
    let mut is_creased = creased(surface, mesh, &iron.near, &normals, closer);
    // Skin folds onto lids by itself, and lids do not come along.
    for i in mesh.beside_lids(&iron.near) {
        is_creased[i] = false;
    }
    let moving = (0..is_creased.len()).filter(|i| is_creased[*i] && iron.free[*i]);
    let moving = moving.map(|i| {
        let near = iron.near[i].iter().map(|n| mesh.points[*n as usize]);
        let longest = near.map(|p| p.distance(mesh.points[i])).fold(0.0, f32::max);
        (i, mesh.points[i], FILL * longest)
    });
    let moving: Vec<(usize, Vec3, f32)> = moving.collect();
    for _ in 0..ROUND {
        let next = moving.par_iter().map(|(i, from, far)| {
            let near = iron.near[*i].iter().map(|n| mesh.points[*n as usize]);
            let middle = near.sum::<Vec3>() / iron.near[*i].len() as f32;
            let way = mesh.points[*i].midpoint(middle) - from;
            *from + way.clamp_length_max(*far)
        });
        for ((i, ..), p) in moving.iter().zip(next.collect::<Vec<_>>()) {
            put(mesh, *i, p);
        }
    }
}

struct Iron<'a> {
    surface: Surface<'a>,
    near: Vec<Vec<u32>>,
    faces: Vec<Vec<usize>>,
    free: Vec<bool>,
    /// How long the edges were at the start.
    edges: Vec<f32>,
}

impl<'a> Iron<'a> {
    fn new(surface: Surface<'a>, mesh: &Mesh, pins: &[Vec3]) -> Self {
        let near = mesh.neighbors();
        let mut faces = vec![Vec::new(); near.len()];
        for (i, quad) in mesh.quads.iter().enumerate() {
            quad.iter()
                .for_each(|corner| faces[*corner as usize].push(i));
        }
        let is_pinned = |p: Vec3| pins.iter().any(|pin| pin.distance_squared(p) < 1e-8);
        let mut free: Vec<bool> = mesh.points.iter().map(|p| !is_pinned(*p)).collect();
        for i in mesh.held() {
            free[i as usize] = false;
        }
        let points = 0..mesh.points.len();
        let edges = points.map(|i| Iron::edge(mesh, &near, i)).collect();
        Iron {
            edges,
            surface,
            near,
            faces,
            free,
        }
    }

    /// How good the worst quad around a point is, from 1 to -1. Below 0 it is folded over
    /// or faces away from what is out there.
    fn worst(&self, mesh: &Mesh, point: usize, out: impl Fn(Vec3) -> Vec3) -> f32 {
        let quads = self.faces[point].iter().map(|quad| {
            let corners = mesh.quads[*quad].map(|i| mesh.points[i as usize]);
            let normal = (corners[2] - corners[0])
                .cross(corners[3] - corners[1])
                .normalize_or_zero();
            let turns = (0..4).map(|k| {
                let [last, p, next] = [corners[(k + 3) % 4], corners[k], corners[(k + 1) % 4]];
                let turn = (next - p)
                    .normalize_or_zero()
                    .cross((last - p).normalize_or_zero());
                turn.dot(normal)
            });
            let flat = turns.fold(1.0, f32::min);
            if flat <= 0.0 {
                return flat;
            }
            let center = corners.iter().sum::<Vec3>() * 0.25;
            flat.min(normal.dot(out(center)))
        });
        quads.fold(1.0, f32::min)
    }

    fn is_folded(&self, mesh: &Mesh, point: usize) -> bool {
        let out = |p| self.surface.gradient(p).normalize_or_zero();
        self.worst(mesh, point, out) <= 0.0
    }

    /// How many pairs of quads next to each other around a point are folded onto each other.
    fn creases(&self, mesh: &Mesh, point: usize) -> usize {
        let faces = &self.faces[point];
        let normal = |quad: usize| {
            let corners = mesh.quads[quad].map(|i| mesh.points[i as usize]);
            let normal = (corners[2] - corners[0]).cross(corners[3] - corners[1]);
            normal.normalize_or_zero()
        };
        let shared = |a: usize, b: usize| {
            let b = mesh.quads[b];
            mesh.quads[a].iter().filter(|i| b.contains(i)).count()
        };
        let pairs = (0..faces.len()).flat_map(|i| (0..i).map(move |j| (faces[i], faces[j])));
        pairs
            .filter(|(a, b)| shared(*a, *b) == 2 && normal(*a).dot(normal(*b)) < FOLDED)
            .count()
    }

    /// Whether an edge goes from here through the air to another limb.
    fn is_in_air(&self, mesh: &Mesh, point: usize) -> bool {
        let p = mesh.points[point];
        let mut near = self.near[point].iter();
        near.any(|n| self.surface.air_between(p, mesh.points[*n as usize]) > 0.0)
    }

    /// How long the edges around a point are, across the limb and not along it, where they
    /// can be longer than it is thick.
    fn edge(mesh: &Mesh, near: &[Vec<u32>], point: usize) -> f32 {
        let around = near[point].iter();
        let p = mesh.points[point];
        let edges = around.map(|n| mesh.points[*n as usize].distance(p));
        let mut edges: Vec<f32> = edges.collect();
        edges.sort_by(f32::total_cmp);
        edges[1]
    }

    /// The points around folds, in groups that do not touch. With two sides, both are in
    /// the same group.
    fn patches(&self, mesh: &Mesh, folded: &[usize], rings: usize) -> Vec<Vec<usize>> {
        let mut is_in = vec![false; self.near.len()];
        let mut edge: Vec<usize> = folded.to_vec();
        for i in folded {
            edge.extend(mesh.twin.get(*i).map(|twin| *twin as usize));
        }
        for _ in 0..=rings {
            edge.retain(|i| !std::mem::replace(&mut is_in[*i], true));
            let next = edge.iter().flat_map(|i| &self.faces[*i]);
            edge = next
                .flat_map(|quad| mesh.quads[*quad].map(|i| i as usize))
                .collect();
        }
        let mut patches = Vec::new();
        for start in 0..is_in.len() {
            let mut patch = Vec::new();
            let mut open = vec![start];
            while let Some(i) = open.pop() {
                if std::mem::replace(&mut is_in[i], false) {
                    patch.push(i);
                    open.extend(self.near[i].iter().map(|n| *n as usize));
                    open.extend(mesh.twin.get(i).map(|twin| *twin as usize));
                }
            }
            if !patch.is_empty() {
                patches.push(patch);
            }
        }
        patches
    }

    /// Where the points of a patch go, if it gets better.
    fn press(&self, mesh: &Mesh, patch: &[usize], rounds: usize) -> Option<Vec<(usize, Vec3)>> {
        let mesh = &mut mesh.clone();
        let old: Vec<Vec3> = patch.iter().map(|i| mesh.points[*i]).collect();
        let edges: Vec<f32> = patch.iter().map(|i| self.edges[*i]).collect();
        let bad = |mesh: &Mesh| {
            let is_bad = |(i, edge): &(&usize, &f32)| {
                let away = self.surface.distance(mesh.points[**i]).abs();
                away > AWAY * **edge || self.is_folded(mesh, **i) || self.is_in_air(mesh, **i)
            };
            patch.iter().zip(&edges).filter(is_bad).count()
        };
        let before = bad(mesh);
        // One of two twins is enough, since the other follows.
        let twin = mesh.twin.clone();
        let leads = |i: usize| twin.get(i).is_none_or(|twin| i <= *twin as usize);
        let moving: Vec<(usize, Vec3, f32)> = (0..patch.len())
            .map(|k| (patch[k], old[k], edges[k]))
            .filter(|(i, ..)| self.free[*i] && leads(*i))
            .collect();
        let middle = |mesh: &Mesh, i: usize| {
            let around = self.near[i].iter().map(|n| mesh.points[*n as usize]);
            around.sum::<Vec3>() / self.near[i].len() as f32
        };
        for _ in 0..rounds {
            for (i, from, edge) in &moving {
                // A whole finger in the patch must not shrink to a thread.
                let way = middle(mesh, *i) - *from;
                put(mesh, *i, *from + way.clamp_length_max(REACH * edge));
            }
        }
        for _ in 0..LAY {
            for (i, ..) in &moving {
                let p = mesh.points[*i];
                let slope = self.surface.gradient(p);
                let up = slope.normalize_or_zero();
                let on = p - slope * (self.surface.distance(p) / slope.length_squared().max(0.25));
                let was = self.worst(mesh, *i, |_| up);
                let slide = (middle(mesh, *i) - p).reject_from_normalized(up);
                for step in [0.5, 0.2] {
                    put(mesh, *i, p + (on - p) * step + slide * 0.3);
                    if self.worst(mesh, *i, |_| up) >= was.min(FINE) {
                        break;
                    }
                    put(mesh, *i, p);
                }
            }
        }
        let is_better = bad(mesh) < before;
        is_better.then(|| patch.iter().map(|i| (*i, mesh.points[*i])).collect())
    }
}

/// Moves a point and its twin.
fn put(mesh: &mut Mesh, i: usize, mut p: Vec3) {
    if let Some(twin) = mesh.twin.get(i).map(|twin| *twin as usize) {
        if twin == i {
            p.x = mesh.middle;
        } else {
            mesh.points[twin] = across(mesh.middle, p);
        }
    }
    mesh.points[i] = p;
}
