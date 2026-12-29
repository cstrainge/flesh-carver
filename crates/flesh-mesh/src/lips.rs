//! Rings of quads along the lips, with a palate and a floor behind them.
//!
//! The cage is made of a creature with its jaws open and its mouths full of flesh. The quads
//! over that filling are taken out, the hole is pulled into the shape of the lips, and the
//! inside of the mouth is sewn to it.

use crate::maps::{HashMap, HashSet};
use flesh_kernel::{PosedHead, Vec3};
use rayon::prelude::*;

use crate::{
    Mesh, Surface,
    cage::across,
    lids::{edge, faces, other_quads, push, tidy},
};

/// How far around the edge of the lips the rings are, for [`Rim::settle`]: where the skin
/// starts to turn in, where it is inside, and at the gums.
const OUTSIDE: f32 = 0.0;
const INSIDE: f32 = 1.0;
const GUMS: f32 = 2.2;
/// Points this far around or further stay on the wall of the hollow instead. In a flat face the
/// nearest skin to them may be the outside of a lip.
const HOLLOW: f32 = 1.6;
const DEEPEST: f32 = 3.0;
/// How far behind the front of the gums their middle is at least, relative to half of how wide
/// they are there.
const DEEP: f32 = 0.8;
/// The most steps around the lips, each a fraction of how round they are.
const STEPS: usize = 4000;
const STEP: f32 = 0.7;
/// No mouth has fewer steps around it.
const SHORTEST: usize = 12;
/// How far the hole reaches past the edge of the mouth, relative to how round that is.
const ROOM: f32 = 1.0;
/// Rounds of making the hole one patch.
const ROUNDS: usize = 12;

/// How many points along the hole are tried on each side of the one nearest to a corner.
const NUDGE: usize = 3;

/// A point that stays on the rounded edge of a lip, or inside the mouth.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Lip {
    pub point: u32,
    /// The place of its head among those of the field.
    head: usize,
    over: f32,
}

/// The edge of the lips of one head.
struct Rim<'a> {
    /// The skin with its mouth, and as if it was full.
    skin: Surface<'a>,
    full: Surface<'a>,
    head: &'a PosedHead,
}

impl<'a> Rim<'a> {
    fn new(surface: Surface<'a>, head: usize) -> Self {
        let surface = surface.hollow();
        Self {
            skin: surface,
            full: surface.smooth(),
            head: &surface.heads()[head],
        }
    }

    /// The skin rounds the edge where it is as deep in the flesh as it is in the mouth. This
    /// is above 0 outside of that and below 0 inside, both in units of how round it is.
    fn side(&self, p: Vec3) -> f32 {
        let hollow = self.head.from_mouth(p) * self.head.posed.length;
        (self.full.distance(p) + hollow) / self.head.lip()
    }

    fn slopes(&self, p: Vec3) -> [Vec3; 2] {
        let h = (0.1 * self.head.lip()).min(4e-4);
        let slope = |f: &dyn Fn(Vec3) -> f32| {
            let along = |way: Vec3| (f(p + way * h) - f(p - way * h)) / (2.0 * h);
            Vec3::new(along(Vec3::X), along(Vec3::Y), along(Vec3::Z))
        };
        [slope(&|p| self.skin.distance(p)), slope(&|p| self.side(p))]
    }

    /// Puts a point back where it belongs.
    fn place(&self, p: Vec3, over: f32) -> Vec3 {
        if over < HOLLOW {
            self.settle(p, over)
        } else {
            self.skin.settle(self.hollow(p))
        }
    }

    /// The nearest point of the skin that is `over` of the way around the edge.
    fn settle(&self, mut p: Vec3, over: f32) -> Vec3 {
        let most = 2.0 * self.head.lip();
        for _ in 0..16 {
            let a = self.skin.distance(p);
            let b = self.side(p) - (1.0 - 2.0 * over);
            if a.abs() < 1e-5 && b.abs() < 1e-2 {
                break;
            }
            // The shortest step that solves both, if they were flat.
            let [u, v] = self.slopes(p);
            let (uu, uv, vv) = (u.dot(u), u.dot(v), v.dot(v));
            let det = (uu * vv - uv * uv).max(0.05 * uu * vv).max(1e-9);
            let step = u * ((a * vv - b * uv) / det) + v * ((b * uu - a * uv) / det);
            p -= step.clamp_length_max(most);
        }
        p
    }

    fn hinge(&self) -> Vec3 {
        let hinge = self.head.mouth.map_or(Vec3::ZERO, |mouth| mouth.hinge());
        self.head.posed.outside(hinge)
    }

    /// The nearest point on the wall of the hollow. Behind the lips of a flat face the nearest
    /// skin is the outside of the lip.
    fn hollow(&self, mut p: Vec3) -> Vec3 {
        let long = self.head.posed.length;
        let away = |p: Vec3| self.head.from_mouth(p) * long;
        let h = (0.1 * self.head.lip()).min(4e-4);
        for _ in 0..16 {
            let here = away(p);
            if here.abs() < 1e-5 {
                break;
            }
            let along = |way: Vec3| (away(p + way * h) - away(p - way * h)) / (2.0 * h);
            let slope = Vec3::new(along(Vec3::X), along(Vec3::Y), along(Vec3::Z));
            let step = slope * (here / slope.length_squared().max(0.05));
            p -= step.clamp_length_max(2.0 * self.head.lip());
        }
        p
    }

    /// Points close together all along the edge, or `None` if it is not closed.
    fn trace(&self, from: Vec3) -> Option<Vec<Vec3>> {
        let step = STEP * self.head.lip();
        let mut line = vec![self.settle(from, 0.5)];
        let mut way = Vec3::ZERO;
        for _ in 0..STEPS {
            let p = line[line.len() - 1];
            let [u, v] = self.slopes(p);
            let next = u.cross(v).normalize_or_zero();
            way = if next.dot(way) < 0.0 { -next } else { next };
            line.push(self.settle(p + way * step, 0.5));
            let there = line[line.len() - 1];
            if there.distance(p) < 0.1 * step {
                return None;
            }
            // The first points may have come along something else, so any of them can be where
            // the loop starts.
            let far = line.len().saturating_sub(SHORTEST);
            let is_back = |k: &usize| {
                there.distance(line[*k]) < 0.8 * step
                    && (line[k + 1] - line[*k]).dot(there - p) > 0.0
            };
            if let Some(start) = (0..far).find(is_back) {
                line.pop();
                line.drain(..start);
                return Some(line);
            }
        }
        None
    }
}

/// Puts the points on the lips back where they belong.
pub(crate) fn place(surface: Surface, mesh: &mut Mesh) {
    for lip in &mesh.lips {
        let p = &mut mesh.points[lip.point as usize];
        *p = Rim::new(surface, lip.head).place(*p, lip.over);
    }
}

/// Brings the edges of the lips behind the corners together after a mouth was shut, on the
/// `shut` skin, which goes on there as if there was no mouth.
pub(crate) fn join(heads: &[PosedHead], shut: Surface, mesh: &mut Mesh) {
    for lip in &mesh.lips {
        let head = &heads[lip.head];
        let p = &mut mesh.points[lip.point as usize];
        *p = p.lerp(head.joined_lips(*p), (lip.over / INSIDE).min(1.0));
        if lip.over <= INSIDE {
            *p = p.lerp(shut.settle(*p), head.behind_corners(*p));
        }
    }
}

/// The points on lips after every quad is cut in four. See [`crate::lids::cut`].
pub(crate) fn cut(
    lips: &[Lip],
    middles: &HashMap<(u32, u32), u32>,
    quads: &[[u32; 4]],
    center: impl Fn(usize) -> u32,
) -> Vec<Lip> {
    if lips.is_empty() {
        return Vec::new();
    }
    let known: HashMap<u32, Lip> = lips.iter().map(|lip| (lip.point, *lip)).collect();
    let between = |point: u32, ends: &[u32]| -> Option<Lip> {
        let ends: Option<Vec<Lip>> = ends.iter().map(|i| known.get(i).copied()).collect();
        let ends = ends?;
        let over = ends.iter().map(|lip| lip.over).sum::<f32>() / ends.len() as f32;
        let head = ends[0].head;
        Some(Lip { point, head, over })
    };
    let sides = middles.iter();
    let sides = sides.filter_map(|((a, b), point)| between(*point, &[*a, *b]));
    let centers = quads.iter().enumerate();
    let centers = centers.filter_map(|(i, quad)| between(center(i), quad));
    let mut all: Vec<Lip> = lips.iter().copied().chain(sides).chain(centers).collect();
    all.sort_by_key(|lip| lip.point);
    all
}

/// Opens all mouths. False if one of them does not fit in.
pub(crate) fn sew(surface: Surface, mesh: &mut Mesh) -> bool {
    let heads = surface.heads();
    let mut gone = vec![false; mesh.quads.len()];
    let mut is_done = vec![false; heads.len()];
    let faces = faces(mesh);
    let other_quads = other_quads(mesh);
    for (i, head) in heads.iter().enumerate() {
        if head.mouth.is_none() || is_done[i] {
            continue;
        }
        let middle = |head: &PosedHead| head.bounding_sphere().0;
        let twin = if mesh.twin.is_empty() {
            None
        } else {
            let there = across(mesh.middle, middle(head));
            let is_twin = |other: &PosedHead| {
                other.mouth.is_some() && middle(other).distance(there) < 0.05 * head.posed.length
            };
            let Some(twin) = heads.iter().position(is_twin) else {
                return false;
            };
            Some(twin)
        };
        let is_middle = twin == Some(i);
        let rim = Rim::new(surface, i);
        // With room around the lips, the skin beside them is stretched to them and not folded.
        let cut = |room: f32| hole(mesh, &rim, &faces, &other_quads, is_middle, room);
        let Some((quads, line)) = cut(ROOM).or_else(|| cut(0.0)) else {
            return false;
        };
        let is_free = |quad: &usize| {
            !gone[*quad] && (is_middle || twin.is_none() || !gone[other_quads[*quad]])
        };
        if !quads.iter().all(is_free) {
            return false;
        }
        let twins: Vec<u32> = match twin {
            Some(_) => line.iter().map(|p| mesh.twin[*p as usize]).collect(),
            None => Vec::new(),
        };
        let Some(Lips {
            line,
            places,
            upper,
        }) = shape(mesh, &rim, &quads, line, is_middle)
        else {
            return false;
        };
        let count = line.len();
        let patch = Patch::add(&rim, mesh, i, &line, &places, upper);
        if is_middle {
            // It starts at one corner, and its twin is the other.
            let back = |k: usize| (upper + count - k) % count;
            for ring in &patch.rings {
                for k in 0..count {
                    mesh.twin[ring[k] as usize] = ring[back(k)];
                }
            }
            for [a, b] in &patch.inside {
                (mesh.twin[*a as usize], mesh.twin[*b as usize]) = (*b, *a);
            }
        } else if let Some(j) = twin {
            debug_assert_eq!(twins.len(), count);
            let back = |k: usize| (upper + count - k) % count;
            let line: Vec<u32> = (0..count)
                .map(|k| mesh.twin[line[back(k)] as usize])
                .collect();
            let flipped = |k: usize| across(mesh.middle, places[back(k)]);
            let places: Vec<Vec3> = (0..count).map(flipped).collect();
            let other = Patch::add(&Rim::new(surface, j), mesh, j, &line, &places, upper);
            for (ring, others) in patch.rings.iter().zip(&other.rings) {
                for k in 0..count {
                    let (a, b) = (ring[k], others[back(k)]);
                    (mesh.twin[a as usize], mesh.twin[b as usize]) = (b, a);
                }
            }
            for ([a, _], [b, _]) in patch.inside.iter().zip(&other.inside) {
                (mesh.twin[*a as usize], mesh.twin[*b as usize]) = (*b, *a);
            }
            is_done[j] = true;
            quads
                .iter()
                .for_each(|quad| gone[other_quads[*quad]] = true);
        }
        quads.iter().for_each(|quad| gone[*quad] = true);
    }
    tidy(mesh, &gone);
    true
}

/// The quads over the filling of a mouth, and the points around them, counterclockwise.
fn hole(
    mesh: &Mesh,
    rim: &Rim,
    faces: &[Vec<usize>],
    other_quads: &[usize],
    is_middle: bool,
    room: f32,
) -> Option<(HashSet<usize>, Vec<u32>)> {
    let (middle, reach) = rim.head.bounding_sphere();
    let room = room * rim.head.lip() / rim.head.posed.length;
    let is_over = |p: Vec3| p.distance(middle) < reach && rim.head.from_mouth(p) < room;
    let is_in = |quad: &[u32; 4]| {
        let corners = quad.map(|p| mesh.points[p as usize]);
        let center = rim.full.settle(corners.iter().sum::<Vec3>() * 0.25);
        is_over(center) || room > 0.0 && corners.into_iter().any(is_over)
    };
    let quads = mesh.quads.iter().enumerate();
    let mut quads: HashSet<usize> = quads
        .filter(|(_, quad)| is_in(quad))
        .map(|(i, _)| i)
        .collect();
    if is_middle {
        let others: Vec<usize> = quads.iter().map(|quad| other_quads[*quad]).collect();
        quads.extend(others);
    }
    let beside = |quad: usize| {
        let points = mesh.quads[quad];
        let near = (0..4).filter_map(move |k| {
            let (a, b) = (points[k] as usize, points[(k + 1) % 4] as usize);
            let shared = faces[a].iter().filter(|other| faces[b].contains(other));
            shared.copied().find(|other| *other != quad)
        });
        near.collect::<Vec<usize>>()
    };
    for _ in 0..ROUNDS {
        if let Some(line) = edge(mesh, &quads) {
            return (line.len() >= 6).then_some((quads, line));
        }
        // Fill dents and take off what hardly hangs on.
        let inside = |quad: usize| beside(quad).iter().filter(|q| quads.contains(q)).count();
        let near: HashSet<usize> = quads.iter().flat_map(|quad| beside(*quad)).collect();
        let more = near
            .iter()
            .filter(|q| !quads.contains(q) && inside(**q) >= 3);
        let less: HashSet<usize> = quads.iter().copied().filter(|q| inside(*q) <= 1).collect();
        let next: HashSet<usize> = quads.difference(&less).chain(more).copied().collect();
        if next == quads {
            return None;
        }
        quads = next;
    }
    None
}

struct Lips {
    /// The points around the hole, from one corner of the mouth to the same.
    line: Vec<u32>,
    /// Where they go on the edge of the lips.
    places: Vec<Vec3>,
    /// How many edges lead to the other corner.
    upper: usize,
}

/// Spreads the points around a hole along the lips.
fn shape(
    mesh: &Mesh,
    rim: &Rim,
    quads: &HashSet<usize>,
    line: Vec<u32>,
    is_middle: bool,
) -> Option<Lips> {
    let count = line.len();
    let place = |k: usize| mesh.points[line[k % count] as usize];
    let mut track = rim.trace(place(0))?;
    // The corners are furthest back on each side.
    let corner = |track: &[Vec3], sign: f32| {
        let seen = track.iter().map(|p| rim.head.inside(*p)).enumerate();
        let side = seen.filter(|(_, q)| sign * q.x > 0.0);
        side.min_by(|a, b| a.1.z.total_cmp(&b.1.z)).map(|(i, _)| i)
    };
    let first = corner(&track, 1.0)?;
    track.rotate_left(first);
    let last = corner(&track, -1.0)?;
    let nearest = |p: Vec3| {
        let away = |k: &usize| place(*k).distance_squared(p);
        (0..count).min_by(|a, b| away(a).total_cmp(&away(b)))
    };
    let [near_start, near_end] = [nearest(track[0])?, nearest(track[last])?];
    let mut back = track.clone();
    back[1..].reverse();
    let ways = [(&track, last), (&back, track.len() - last)];
    let slots: HashMap<u32, usize> = line.iter().enumerate().map(|(k, p)| (*p, k)).collect();
    let around: Vec<&[u32; 4]> = (mesh.quads.iter().enumerate())
        .filter(|(i, quad)| !quads.contains(i) && quad.iter().any(|p| slots.contains_key(p)))
        .map(|(_, quad)| quad)
        .collect();
    // From which point on the hole is laid along the lips, so that the skin next to it folds the
    // least. What is nearest to a corner of the mouth is often off by one.
    let tries = (0..=2 * NUDGE).flat_map(|s| (0..=2 * NUDGE).map(move |e| [s, e]));
    let tries = tries.filter_map(|[s, e]| {
        let start = (near_start + count + s - NUDGE) % count;
        let end = if is_middle {
            if e != NUDGE {
                return None;
            }
            let twin = mesh.twin[line[start] as usize];
            line.iter().position(|p| *p == twin)?
        } else {
            (near_end + count + e - NUDGE) % count
        };
        let upper = (end + count - start) % count;
        // Both sides need an even number of edges.
        let fits =
            upper >= 2 && count - upper >= 2 && upper.is_multiple_of(2) && count.is_multiple_of(2);
        fits.then_some((start, upper))
    });
    let tries: Vec<(usize, usize)> = tries.collect();
    let laid = tries.into_par_iter().flat_map_iter(|(start, upper)| {
        let slots = &slots;
        let around = &around;
        ways.into_iter().map(move |(track, last)| {
            let mut round = track.clone();
            round.push(track[0]);
            let mut places = even(&round[..=last], upper);
            places.extend(even(&round[last..], count - upper));
            let moved = |p: u32| match slots.get(&p) {
                Some(k) => places[(k + count - start) % count],
                None => mesh.points[p as usize],
            };
            let folded = around.iter().map(|quad| {
                let corners = quad.map(moved);
                let out = rim.full.gradient(corners.iter().sum::<Vec3>() * 0.25);
                let turned = |k: &usize| {
                    let [p, next, last] = [0, 1, 3].map(|n| corners[(k + n) % 4]);
                    (next - p).cross(last - p).dot(out) <= 0.0
                };
                (0..4).filter(turned).count()
            });
            let folded: usize = folded.sum();
            let far = places.iter().enumerate();
            let far = far.map(|(k, p)| p.distance(place(start + k))).sum::<f32>();
            (folded, far, start, upper, places)
        })
    });
    let best = laid.min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let (_, _, start, upper, places) = best?;
    let mut line = line;
    line.rotate_left(start);
    Some(Lips {
        line,
        places,
        upper,
    })
}

/// So many points, evenly spaced along a line, without the one at its end.
fn even(line: &[Vec3], count: usize) -> Vec<Vec3> {
    let ends = line.windows(2);
    let long: f32 = ends.map(|ends| ends[0].distance(ends[1])).sum();
    let (mut at, mut passed) = (0, 0.0);
    let places = (0..count).map(|k| {
        let goal = long * k as f32 / count as f32;
        while at + 2 < line.len() && passed + line[at].distance(line[at + 1]) < goal {
            passed += line[at].distance(line[at + 1]);
            at += 1;
        }
        let step = line[at].distance(line[at + 1]).max(1e-9);
        line[at].lerp(line[at + 1], ((goal - passed) / step).min(1.0))
    });
    places.collect()
}

/// The inside of a mouth.
struct Patch {
    /// From the inside of the lips to the gums.
    rings: Vec<Vec<u32>>,
    /// Points along the middle of the palate and the floor, twice each.
    inside: Vec<[u32; 2]>,
}

impl Patch {
    /// `line` starts at a corner of the mouth, and the other one is `upper` points on.
    fn add(
        rim: &Rim,
        mesh: &mut Mesh,
        head: usize,
        line: &[u32],
        places: &[Vec3],
        upper: usize,
    ) -> Self {
        let count = line.len();
        for (point, place) in line.iter().zip(places) {
            mesh.points[*point as usize] = rim.settle(*place, OUTSIDE);
            let over = OUTSIDE;
            let point = *point;
            mesh.lips.push(Lip { point, head, over });
        }
        let mut rings: Vec<Vec<u32>> = Vec::new();
        for over in [INSIDE, GUMS] {
            let ring = (0..count).map(|k| {
                let point = push(mesh, rim.settle(places[k], over));
                let over = if over == INSIDE { over } else { DEEPEST };
                mesh.lips.push(Lip { point, head, over });
                point
            });
            let ring: Vec<u32> = ring.collect();
            let outer = rings.last().map_or(line, |ring| ring);
            for k in 0..count {
                let next = (k + 1) % count;
                mesh.quads
                    .push([outer[k], outer[next], ring[next], ring[k]]);
            }
            rings.push(ring);
        }
        let gums = rings[1].clone();
        let mut inside = Vec::new();
        let mut center = |mesh: &mut Mesh, [a, b]: [u32; 2], front: u32| {
            // On from the gums, up or down into the hollow.
            let [a, b, front] = [a, b, front].map(|i| mesh.points[i as usize]);
            let middle = a.midpoint(b);
            // A wide, short mouth needs its palate further back than its corners are, toward
            // the hinge, where both jaws meet.
            let back = rim.hinge() - middle;
            let deep = DEEP * 0.5 * a.distance(b) - middle.distance(front);
            let deep = deep.clamp(0.0, 0.5 * back.length());
            let start = middle.lerp(front, 0.03) + back.normalize_or_zero() * deep;
            let p = rim.place(start, DEEPEST);
            let point = push(mesh, p);
            let over = DEEPEST;
            mesh.lips.push(Lip { point, head, over });
            inside.push([point, point]);
            point
        };
        let back = center(mesh, [gums[0], gums[upper]], gums[upper / 2]);
        for (from, long) in [(0, upper), (upper, count - upper)] {
            let arch: Vec<u32> = (0..=long).map(|k| gums[(from + k) % count]).collect();
            let half = long / 2;
            if half == 1 {
                mesh.quads.push([arch[0], arch[1], arch[2], back]);
                continue;
            }
            let mut last = back;
            for k in 0..half - 1 {
                let next = if k + 2 == half {
                    arch[half]
                } else {
                    center(mesh, [arch[k + 1], arch[long - k - 1]], arch[half])
                };
                mesh.quads.push([arch[k], arch[k + 1], next, last]);
                mesh.quads
                    .push([last, next, arch[long - k - 1], arch[long - k]]);
                last = next;
            }
        }
        Self { rings, inside }
    }
}
