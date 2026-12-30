use crate::maps::HashMap;
use flesh_kernel::{PosedEye, Vec3};
use rayon::prelude::*;

use crate::{Surface, cage::Mesh};

/// Quads are cut where the finest mesh would be this far off, relative to the creature.
const OFF: f32 = 1.2e-3;
/// The same, relative to the length of the edges it has then.
const BENT: f32 = 0.08;
/// The first on a head, relative to its length. Nothing is looked at as closely as a face.
const OFF_HEAD: f32 = 1.4e-3;
/// How far around an eye that does not hold, relative to its size.
const AROUND_EYE: f32 = 2.2;
/// The longest edges that quads may have on a head, relative to its length.
const EDGE_HEAD: f32 = 0.1;
/// The same around a mouth, up to so far from it.
const EDGE_MOUTH: [f32; 2] = [0.03, 0.05];
/// The same around an eye, up to so far from its middle, both relative to its size. Lids and
/// lips are sewn in later, and the folds around them need room.
const EDGE_EYE: [f32; 2] = [0.5, 2.0];
/// The same around the end of a limb such as a finger, up to so far from it, both relative to how
/// thick it is there. It would come out chopped off otherwise, and toes would hang together.
const EDGE_TIP: [f32; 2] = [1.0, 2.2];
/// The shortest that makes them, relative to the creature. The points of claws need no more.
const LEAST_TIP: f32 = 6e-3;
/// How deep in the skin a limb may end, relative to the same, to count as one that ends there.
const DEEP: f32 = 1.4;
/// The same where flesh near a head is thin, such as an ear, relative to how thick that is. Its
/// rim would be ragged otherwise. Thicker flesh than this, relative to the head, does not count.
const EDGE_THIN: f32 = 2.0;
const THIN: f32 = 0.04;
/// How far around a head that is, relative to its length.
const BY_HEAD: f32 = 0.3;
/// This many times [`OFF`] shows however large the quad is.
const SEEN: f32 = 3.0;
/// How often a quad may be cut in nine.
pub(crate) const ROUNDS: usize = 2;
/// How many quads there may be after that, next to how many there were.
const MOST: f32 = 2.6;

/// How much more of a quad may be folded over after it was cut.
const CRUMPLED: f32 = 0.12;

/// Points near a corner of a quad, along a side or inside of it, are known by the corner,
/// and by the other end of the side or all corners of the quad.
type Side = (u32, u32);
type Inside = ([u32; 4], u32);

/// Where limbs end in the open, and how thick they are there.
fn tips(surface: Surface) -> Vec<(Vec3, f32)> {
    let Some(field) = surface.field() else {
        return Vec::new();
    };
    let bones = || field.parts().iter().filter(|part| !part.is_muscle);
    let ends = bones().map(|part| (part.posed.end(), part.posed.radii()[1]));
    let ends = ends.filter(|(end, thick)| {
        let goes_on = bones().any(|next| next.posed.start().distance(*end) < 0.1 * thick);
        !goes_on && surface.distance(*end) > -DEEP * thick
    });
    ends.collect()
}

/// How long the edges of a quad may be at a point of a creature with its openings.
fn longest(surface: Surface, tips: &[(Vec3, f32)], p: Vec3) -> f32 {
    let Some(field) = surface.field() else {
        return f32::INFINITY;
    };
    let mut longest = f32::INFINITY;
    if let Some(head) = field.head_at(p) {
        longest = EDGE_HEAD * head.posed.length;
    }
    for head in field.heads().iter().filter(|head| head.mouth.is_some()) {
        let [edge, far] = EDGE_MOUTH;
        let (middle, reach) = head.bounding_sphere();
        if p.distance(middle) < reach && head.from_mouth(p) < far {
            longest = longest.min(edge * head.posed.length);
        }
    }
    let [edge, far] = EDGE_TIP;
    let least = LEAST_TIP * surface.bounds().1;
    for (tip, thick) in tips {
        if p.distance(*tip) < far * thick {
            longest = longest.min((edge * thick).max(least));
        }
    }
    let [edge, far] = EDGE_EYE;
    for eye in field.eyes() {
        if p.distance(eye.center) < far * eye.size {
            longest = longest.min(edge * eye.size);
        }
    }
    longest
}

/// The same where the flesh behind a point is thin, with the way out there.
fn thin(surface: Surface, p: Vec3, out: Vec3) -> f32 {
    let heads = surface.field().map_or(&[][..], |field| field.heads());
    let near = |head: &&flesh_kernel::PosedHead| {
        head.distance(p).value < BY_HEAD * head.posed.length
            && surface.field().is_some_and(|field| {
                !field
                    .eyes()
                    .iter()
                    .any(|eye| eye.center.distance(p) < EDGE_EYE[1] * eye.size)
            })
    };
    let Some(head) = heads.iter().find(near) else {
        return f32::INFINITY;
    };
    let most = THIN * head.posed.length;
    let p = surface.settle(p);
    let mut deep = 0.1 * most;
    while deep < most {
        let inside = -surface.distance(p - out * deep);
        if inside <= 0.0 {
            return EDGE_THIN * deep;
        }
        deep += inside.max(0.05 * most);
    }
    f32::INFINITY
}

impl Mesh {
    /// Cuts quads in nine where the shape is too fine for them, such as in a face. In
    /// between are quads that lead from the small ones to the large ones. `finest` is this
    /// mesh after everything was cut in four `cuts` times and laid on the surface. Nothing
    /// is cut around the points of `spared`. Returns which quad every new one was, or
    /// `None` if there was nothing to do. `whole` still has its eyes and mouths.
    pub(crate) fn refine(
        &mut self,
        surface: Surface,
        finest: &Self,
        cuts: usize,
        spared: &[bool],
        whole: Surface,
    ) -> Option<Vec<usize>> {
        let tips = tips(whole);
        let is_long = |i: &usize| {
            let quad = self.quads[*i];
            if quad.iter().any(|i| spared[*i as usize]) {
                return false;
            }
            let [a, b, c, d] = quad.map(|i| self.points[i as usize]);
            let long = (0.5 * (c - a).cross(d - b).length()).sqrt();
            let middle = (a + b + c + d) * 0.25;
            long > longest(whole, &tips, middle)
                || long > thin(whole, middle, (c - a).cross(d - b).normalize_or_zero())
        };
        let least = |quad: &[u32; 4]| {
            let middle = quad.iter().map(|i| self.points[*i as usize]).sum::<Vec3>() * 0.25;
            let is_eye = |eye: &PosedEye| eye.center.distance(middle) < AROUND_EYE * eye.size;
            // Lids are sewn in with quads of their own, and ears are fine as they are.
            let head = surface.field().and_then(|field| field.head_at(middle));
            let head = head.filter(|_| !surface.eyes().iter().any(is_eye));
            let usual = OFF * surface.bounds().1;
            head.map_or(usual, |head| usual.min(OFF_HEAD * head.posed.length))
        };
        let sheets = Sheets::new(finest, cuts);
        let off = (0..self.quads.len()).into_par_iter().map(|quad| {
            let small = quad * sheets.count()..(quad + 1) * sheets.count();
            let mut most: (f32, f32) = (0.0, 0.0);
            if self.quads[quad].iter().any(|i| spared[*i as usize]) {
                return most;
            }
            for quad in &finest.quads[small] {
                // More quads do not help where they are folded over, they only crumple.
                if finest.is_folded(surface, quad) {
                    return (0.0, 0.0);
                }
                let [a, b, c, d] = quad.map(|i| finest.points[i as usize]);
                // A small bump right on a corner hides between the middles of quads.
                let sides = [a + b, b + c, c + d, d + a].map(|p| 0.5 * p);
                let looks = sides.into_iter().chain([0.25 * (a + b + c + d)]);
                let off = looks.map(|p| surface.distance(p).abs());
                let off = off.fold(0.0, f32::max);
                let size = 0.5 * (c - a).cross(d - b).length();
                // A nose matters more than a thigh that is as far off.
                most = (most.0.max(off), most.1.max(off / size.sqrt().max(1e-9)));
            }
            most
        });
        let off: Vec<(f32, f32)> = off.collect();
        let is_off = |i: &usize| {
            let ((away, bent), least) = (off[*i], least(&self.quads[*i]));
            away > least && (bent > BENT || away > SEEN * least)
        };
        let (long, short): (Vec<usize>, Vec<usize>) = (0..off.len()).partition(is_long);
        let mut worst: Vec<usize> = short.into_iter().filter(is_off).collect();
        worst.sort_by(|a, b| off[*b].1.total_cmp(&off[*a].1));
        let most = (MOST - 1.0) * self.quads.len() as f32 / 9.0;

        worst.truncate(most as usize);
        // A face is small on a whole body, but needs as much as one alone.
        worst.extend(long);
        if worst.is_empty() {
            return None;
        }
        let mut is_fine = vec![false; self.points.len()];
        for quad in worst {
            for corner in self.quads[quad] {
                is_fine[corner as usize] = true;
                if let Some(twin) = self.twin.get(corner as usize) {
                    is_fine[*twin as usize] = true;
                }
            }
        }
        // Where they are on the surface already is a good place for the others to start.
        for (p, finest) in self.points.iter_mut().zip(&finest.points) {
            *p = *finest;
        }
        Some(self.cut_around(&is_fine, &sheets))
    }

    /// The points of this mesh around which `finer` is folded over more than `finest` is.
    /// Both were cut `cuts` times after this one, and `finer` was refined before that, from
    /// these quads.
    pub(crate) fn crumpled(
        &self,
        surface: Surface,
        [finest, finer]: [&Self; 2],
        cuts: usize,
        from: &[usize],
    ) -> Vec<bool> {
        let count = 1 << (2 * cuts);
        // How much of the area of every quad is folded.
        let folded = |mesh: &Self, from: &dyn Fn(usize) -> usize| {
            let is_folded = mesh.quads.par_iter();
            let is_folded = is_folded.map(|quad| mesh.is_folded(surface, quad));
            let is_folded: Vec<bool> = is_folded.collect();
            let mut parts = vec![(0, 0); self.quads.len()];
            for (i, is_folded) in is_folded.into_iter().enumerate() {
                let part = &mut parts[from(i / count)];
                part.0 += usize::from(is_folded);
                part.1 += 1;
            }
            let parts = parts.into_iter();
            let parts = parts.map(|(folded, all)| folded as f32 / all.max(1) as f32);
            parts.collect::<Vec<f32>>()
        };
        let (before, after) = (folded(finest, &|i| i), folded(finer, &|i| from[i]));
        let mut is_crumpled = vec![false; self.points.len()];
        for (quad, (before, after)) in self.quads.iter().zip(before.iter().zip(after)) {
            if after <= before + CRUMPLED {
                continue;
            }
            for corner in quad {
                is_crumpled[*corner as usize] = true;
                if let Some(twin) = self.twin.get(*corner as usize) {
                    is_crumpled[*twin as usize] = true;
                }
            }
        }
        is_crumpled
    }

    /// Cuts every side in three at the ends that are marked, and quads to fit.
    fn cut_around(&mut self, is_fine: &[bool], sheets: &Sheets) -> Vec<usize> {
        let mut from = Vec::new();
        let mut sides: HashMap<Side, u32> = HashMap::default();
        let mut insides: HashMap<Inside, u32> = HashMap::default();
        let old = std::mem::take(&mut self.quads);
        for (which, quad) in old.iter().enumerate() {
            // Those of the quad before are all there.
            from.resize(self.quads.len(), which.saturating_sub(1));
            let marked = quad.map(|i| is_fine[i as usize]);
            let count = marked.iter().filter(|is| **is).count();
            // Starts where the fewest ways to be marked are left.
            let first = match count {
                0 => {
                    self.quads.push(*quad);
                    continue;
                }
                4 => 0,
                2 if marked[0] == marked[2] => usize::from(!marked[0]),
                _ => (0..4)
                    .find(|k| marked[*k] && !marked[(k + 3) % 4])
                    .expect("some are marked and some are not"),
            };
            let [a, b, c, d]: [u32; 4] = std::array::from_fn(|k| quad[(first + k) % 4]);
            let names = name(*quad);
            // So many thirds from `a` to `b`, and from there on toward `c`.
            let at = |u: f32, v: f32| sheets.at(which, first, u / 3.0, v / 3.0);
            let points = &mut self.points;
            let mut side = |from: u32, to: u32| {
                *sides.entry((from, to)).or_insert_with(|| {
                    let [p, q] = [from, to].map(|i| match i {
                        i if i == a => [0.0, 0.0],
                        i if i == b => [3.0, 0.0],
                        i if i == c => [3.0, 3.0],
                        _ => [0.0, 3.0],
                    });
                    let third = |k: usize| p[k] + (q[k] - p[k]) / 3.0;
                    points.push(at(third(0), third(1)));
                    points.len() as u32 - 1
                })
            };
            let (ab, ad) = (side(a, b), side(a, d));
            if count == 1 {
                let p = self.inside(&mut insides, names, a, at(1.0, 1.0));
                self.quads
                    .extend([[a, ab, p, ad], [ab, b, c, p], [p, c, d, ad]]);
                continue;
            }
            if marked[0] == marked[2] && count == 2 {
                let (cb, cd) = (side(c, b), side(c, d));
                let p = self.inside(&mut insides, names, u32::MAX, at(1.5, 1.5));
                self.quads.extend([
                    [a, ab, p, ad],
                    [ab, b, cb, p],
                    [p, cb, c, cd],
                    [ad, p, cd, d],
                ]);
                continue;
            }
            let (ba, bc) = (side(b, a), side(b, c));
            let more = (count > 2).then(|| (side(c, b), side(c, d)));
            let last = (count > 3).then(|| (side(d, c), side(d, a)));
            let p = self.inside(&mut insides, names, a, at(1.0, 1.0));
            let q = self.inside(&mut insides, names, b, at(2.0, 1.0));
            let r = self.inside(&mut insides, names, c, at(2.0, 2.0));
            let s = self.inside(&mut insides, names, d, at(1.0, 2.0));
            self.quads
                .extend([[a, ab, p, ad], [ab, ba, q, p], [ba, b, bc, q], [p, q, r, s]]);
            match more {
                Some((cb, cd)) => {
                    self.quads.extend([[q, bc, cb, r], [r, cb, c, cd]]);
                    match last {
                        Some((dc, da)) => {
                            self.quads
                                .extend([[s, r, cd, dc], [da, s, dc, d], [ad, p, s, da]]);
                        }
                        None => self.quads.extend([[s, r, cd, d], [ad, p, s, d]]),
                    }
                }
                None => {
                    self.quads
                        .extend([[q, bc, c, r], [s, r, c, d], [ad, p, s, d]]);
                }
            }
        }
        from.resize(self.quads.len(), old.len().saturating_sub(1));
        if self.twin.is_empty() {
            return from;
        }
        let twin = |i: u32| self.twin.get(i as usize).copied().unwrap_or(i);
        let mut twins = self.twin.clone();
        twins.resize(self.points.len(), 0);
        for ((from, to), point) in &sides {
            twins[*point as usize] = sides[&(twin(*from), twin(*to))];
        }
        for ((names, near), point) in &insides {
            // Seen from the other side, it goes around the other way.
            let [a, b, c, d] = names.map(twin);
            twins[*point as usize] = insides[&(name([a, d, c, b]), twin(*near))];
        }
        self.twin = twins;
        from
    }

    /// Adds a point inside of a quad.
    fn inside(
        &mut self,
        insides: &mut HashMap<Inside, u32>,
        names: [u32; 4],
        near: u32,
        p: Vec3,
    ) -> u32 {
        self.points.push(p);
        let point = self.points.len() as u32 - 1;
        insides.insert((names, near), point);
        point
    }
}

/// The same for every way to write down a quad.
fn name(mut quad: [u32; 4]) -> [u32; 4] {
    let first = (0..4).min_by_key(|k| quad[*k]).expect("four corners");
    quad.rotate_left(first);
    quad
}

/// Where every quad lies on the surface, as a sheet of many small ones.
struct Sheets<'a> {
    finest: &'a Mesh,
    /// Small quads along each side.
    side: usize,
    /// For each corner of the small quads, row by row, which quad it is in and which corner
    /// of that it is.
    corners: Vec<(usize, usize)>,
}

impl<'a> Sheets<'a> {
    fn new(finest: &'a Mesh, cuts: usize) -> Self {
        let side = 1 << cuts;
        let mut corners = vec![(0, 0); (side + 1) * (side + 1)];
        for small in 0..side * side {
            // Follows the order in which `Mesh::cut` lays out the four parts of a quad.
            let mut square = [[0, 0], [side, 0], [side, side], [0, side]];
            for cut in (0..cuts).rev() {
                let k = small >> (2 * cut) & 3;
                let middle = |a: [usize; 2], b: [usize; 2]| [0, 1].map(|i| (a[i] + b[i]) / 2);
                let (at, after, before) = (square[k], square[(k + 1) % 4], square[(k + 3) % 4]);
                let center = middle(square[0], square[2]);
                square = [at, middle(at, after), center, middle(at, before)];
            }
            for (corner, [x, y]) in square.into_iter().enumerate() {
                corners[y * (side + 1) + x] = (small, corner);
            }
        }
        Self {
            finest,
            side,
            corners,
        }
    }

    /// How many small quads there are for each.
    fn count(&self) -> usize {
        self.side * self.side
    }

    /// The place in a quad that is `u` of the way from the corner `first` to the next one,
    /// and `v` of the way from there to the one after.
    fn at(&self, quad: usize, first: usize, u: f32, v: f32) -> Vec3 {
        let [u, v] = match first {
            0 => [u, v],
            1 => [1.0 - v, u],
            2 => [1.0 - u, 1.0 - v],
            _ => [v, 1.0 - u],
        };
        let [(x, u), (y, v)] = [u, v].map(|t| {
            let t = t * self.side as f32;
            let cell = (t as usize).min(self.side - 1);
            (cell, t - cell as f32)
        });
        let point = |x: usize, y: usize| {
            let (small, corner) = self.corners[y * (self.side + 1) + x];
            let quad = self.finest.quads[quad * self.count() + small];
            self.finest.points[quad[corner] as usize]
        };
        let row = |y: usize| point(x, y).lerp(point(x + 1, y), u);
        row(y).lerp(row(y + 1), v)
    }
}
