//! The same loops on both sides of a creature, with one that runs down its middle.
//!
//! Only the left half is laid out. Loops in the middle are half ones there, from one point
//! right in the middle to another, always in the direction of a [`Loop`].

use flesh_kernel::Vec3;

use crate::{
    cage::{Fork, Way, Weaver, across, nearest_slice, spread},
    flow::{Flow, Loop},
    limbs::{Kind, Limbs, Tube},
};

/// Where a tube is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Place {
    Left,
    Right,
    Middle,
    /// It is only there because twins that leave the middle at the same height are looked
    /// at one after the other.
    Between,
}

/// Where tubes meet.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Meets {
    /// On the left, or it would be `Nowhere`.
    Aside,
    /// At least one of them is in the middle.
    Middle,
    /// This is done together with its twin.
    Nowhere,
}

pub(crate) struct Sides {
    pub middle: f32,
    pub places: Vec<Place>,
    /// For each end of a tube: the one across from it, or itself.
    twins: Vec<usize>,
}

impl Sides {
    pub fn new(limbs: &Limbs, flow: &Flow, middle: f32) -> Self {
        let dense = flow.dense;
        let twin = |end: usize| {
            let point = dense.twin(limbs.ends[end].point);
            let found = limbs.ends.iter().position(|end| end.point == point);
            found.unwrap_or(end)
        };
        let twins: Vec<usize> = (0..limbs.ends.len()).map(twin).collect();
        let places = limbs.tubes.iter().map(|tube| {
            let [low, high] = tube.ends;
            if twins[low] == high && low != high {
                return Place::Between;
            }
            let (_, crossing) = tube.inside[tube.inside.len() / 2];
            let level = tube.inside[tube.inside.len() / 2].0;
            let line = flow.trace(level, crossing);
            let is_inside = |c: &(u32, u32)| dense.twin(c.0) == c.0 && dense.twin(c.1) == c.1;
            if line.crossings.iter().any(is_inside) {
                return Place::Middle;
            }
            let sum: f32 = line.points.iter().map(|p| p.x - middle).sum();
            if sum > 0.0 { Place::Left } else { Place::Right }
        });
        Self {
            middle,
            places: places.collect(),
            twins,
        }
    }

    pub fn is_needed(&self, tube: usize) -> bool {
        matches!(self.places[tube], Place::Left | Place::Middle)
    }

    pub fn meets(&self, limbs: &Limbs, end: usize) -> Meets {
        let tubes = self.places.iter().zip(&limbs.tubes);
        let mut here = tubes.filter(|(_, tube)| tube.ends.contains(&end));
        if here.clone().all(|(place, _)| *place == Place::Left) {
            return Meets::Aside;
        }
        if here.all(|(place, _)| *place == Place::Right) || self.twins[end] < end {
            return Meets::Nowhere;
        }
        Meets::Middle
    }

    /// What meets in the middle, at an end or at it and its twin.
    pub fn fork(&self, limbs: &Limbs, end: usize) -> Result<Fork, String> {
        let ends = [end, self.twins[end]];
        let (low, high) = if limbs.ends[end].kind == Kind::Split {
            (0, 1)
        } else {
            (1, 0)
        };
        let at = |side: usize, place: Place| {
            let tubes = 0..limbs.tubes.len();
            let mut tubes = tubes
                .filter(|t| self.places[*t] == place && ends.contains(&limbs.tubes[*t].ends[side]));
            [tubes.next(), tubes.next()]
        };
        let trunk = at(high, Place::Middle)[0].ok_or("a fork in the middle has no trunk")?;
        let (tubes, way) = match (at(low, Place::Left), at(low, Place::Middle)) {
            ([Some(a), None], [None, None]) => ([trunk, a, a], Way::Twins),
            ([Some(a), None], [Some(b), None]) => ([trunk, a, b], Way::Both),
            ([None, None], [Some(a), Some(b)]) => ([trunk, a, b], Way::Middle),
            _ => return Err("limbs part in the middle in an odd way".into()),
        };
        Ok(Fork { tubes, way })
    }
}

/// The left half of a loop around the middle.
struct Half<'a> {
    line: &'a Loop,
    from: f32,
    long: f32,
    middle: f32,
}

impl<'a> Half<'a> {
    fn new(line: &'a Loop, flow: &Flow, middle: f32) -> Result<Self, String> {
        let is_inside = |c: &(u32, u32)| flow.dense.twin(c.0) == c.0 && flow.dense.twin(c.1) == c.1;
        let crossings = line.crossings.iter().zip(&line.points);
        let inside: Vec<f32> = crossings
            .filter(|(c, _)| is_inside(c))
            .map(|(_, p)| line.nearest(*p))
            .collect();
        let [a, b] = inside[..] else {
            return Err("a loop does not go around the middle once".into());
        };
        let half = |from: f32, to: f32| Self {
            line,
            from,
            long: (to - from).rem_euclid(line.length),
            middle,
        };
        let one = half(a, b);
        Ok(if one.at(0.5).x > middle {
            one
        } else {
            half(b, a)
        })
    }

    /// From 0 to 1.
    fn at(&self, t: f32) -> Vec3 {
        self.line.at(self.from + self.long * t)
    }

    fn nearest(&self, p: Vec3) -> f32 {
        let at = (self.line.nearest(p) - self.from).rem_euclid(self.line.length) / self.long;
        at.min(1.0)
    }

    /// `count` even steps from one place to another.
    fn arc(&self, from: f32, to: f32, count: i32) -> Vec<Vec3> {
        let at = |i: i32| {
            let t = from + (to - from) * i as f32 / count as f32;
            let mut p = self.at(t);
            if t <= 0.0 || t >= 1.0 {
                p.x = self.middle;
            }
            p
        };
        (0..=count).map(at).collect()
    }
}

impl Weaver<'_> {
    fn middle(&self) -> f32 {
        self.sides.as_ref().map_or(0.0, |sides| sides.middle)
    }

    fn add_all(&mut self, points: &[Vec3]) -> Vec<u32> {
        points.iter().map(|p| self.add(*p)).collect()
    }

    /// Like [`fork`](Self::fork), for tubes that are not all on one side.
    pub fn even_fork(
        &mut self,
        limbs: &Limbs,
        end: usize,
        flow: &Flow,
        up: f64,
    ) -> Result<(), String> {
        let sides = self.sides.as_ref().ok_or("it has no sides")?;
        let Fork { tubes, way } = sides.fork(limbs, end)?;
        let [trunk, a, b] = tubes;
        let middle = sides.middle;
        let ends = [end, sides.twins[end]].map(|end| limbs.ends[end].point);
        let (low, high) = if up > 0.0 { (0, 1) } else { (1, 0) };
        let [x, na, nb] = tubes.map(|t| self.around[t]);
        let seam = match way {
            Way::Twins => na - x / 2,
            Way::Middle => (na + nb - x) / 4,
            _ => (na + nb / 2 - x / 2) / 2,
        };

        // How far down the trunk the seam may start.
        let is_left = |i: &u32| flow.dense.points[*i as usize].x >= middle;
        let saddle = *ends.iter().find(|i| is_left(i)).ok_or("no left saddle")?;
        let height = flow.level(ends[0]).min(flow.level(ends[1]));
        let turned = |level: f64| if up > 0.0 { level } else { flow.flipped(level) };
        let steps = &self.slices[trunk];
        let long = steps[steps.len() - 1].0;
        let spot = if up > 0.0 { 0.45 * long } else { 0.55 * long };
        let floor = turned(nearest_slice(steps, spot).level);
        let steps = &self.slices[a];
        let wide = nearest_slice(steps, 0.5 * steps[steps.len() - 1].0).length / na as f32;
        let rise = if way == Way::Middle {
            seam
        } else {
            (seam + 1) / 2
        };
        let reach = wide.min(self.edge) * rise as f32;
        let mut ways = flow.sides(saddle, false);
        if way == Way::Middle {
            // The other way down is the same on the other side.
            ways.sort_by(|a, b| {
                let x = |i: &u32| flow.dense.points[*i as usize].x;
                x(b).total_cmp(&x(a))
            });
            ways.truncate(1);
        }
        let drop = |way: u32| {
            let path = flow.descend(saddle, way, floor);
            let mut length = 0.0;
            for step in path.windows(2) {
                length += step[0].distance(step[1]);
                if length > reach {
                    let at = flow.dense.nearest(step[0]).0;
                    return flow.level(at).clamp(floor, height);
                }
            }
            floor
        };
        let level = flow.between(drop(ways[0]), drop(ways[ways.len() - 1]));
        let level = (level.floor() + 0.5).min(height - 0.5);
        let paths: Vec<Vec<Vec3>> = ways
            .iter()
            .map(|way| flow.descend(saddle, *way, level))
            .collect();

        let line = {
            let slice = limbs.tubes[trunk].slice(self.flow, turned(level));
            if up > 0.0 {
                slice
            } else {
                let back = |c: &(u32, u32)| (c.1, c.0);
                let crossings = slice.crossings.iter().rev().map(back).collect();
                Loop::new(level, crossings, slice.points.into_iter().rev().collect())
            }
        };
        let half = Half::new(&line, flow, middle)?;
        let foot = |path: &Vec<Vec3>| half.nearest(path[path.len() - 1]);

        let (trunk_rim, rim_a, rim_b) = match way {
            Way::Twins => {
                let arc = half.arc(0.0, 1.0, x / 2);
                let (first, last) = (arc[0], arc[arc.len() - 1]);
                let starts_at = |path: &Vec<Vec3>| path[path.len() - 1].distance_squared(first);
                let is_first = starts_at(&paths[0]) < starts_at(&paths[1]);
                let [to_first, to_last] = if is_first { [0, 1] } else { [1, 0] };
                // From the end of the arc over the saddle to its start.
                let mut over = vec![last];
                over.extend(paths[to_last].iter().rev().skip(1));
                over.extend(&paths[to_first][1..paths[to_first].len() - 1]);
                over.push(first);
                over.iter_mut().for_each(|p| p.x = middle);
                let over = spread(&over, seam);
                let arc = self.add_all(&arc);
                let mut rim = arc.clone();
                rim.extend(self.add_all(&over[1..over.len() - 1]));
                (arc, rim, None)
            }
            Way::Middle => {
                let at = foot(&paths[0]).clamp(0.02, 0.98);
                // Which branch has the start of the half loop.
                let is_in = |tube: usize| {
                    let inside = &limbs.tubes[tube].inside;
                    let start = if up > 0.0 {
                        inside[0]
                    } else {
                        inside[inside.len() - 1]
                    };
                    let turn = |c: (u32, u32)| if up > 0.0 { c } else { (c.1, c.0) };
                    let rim = flow.trace(turned(start.0), turn(start.1));
                    let votes = (0..8).filter(|k| {
                        let p = half.at(at * *k as f32 / 8.0);
                        let away =
                            |c: &(u32, u32)| flow.dense.points[c.1 as usize].distance_squared(p);
                        let crossings = line.crossings.iter();
                        let edge = crossings.min_by(|a, b| away(a).total_cmp(&away(b)));
                        let edge = edge.and_then(|edge| flow.climb(*edge, turned(start.0)));
                        edge.is_some_and(|edge| rim.holds(edge))
                    });
                    votes.count()
                };
                let is_swapped = is_in(a) < is_in(b);
                let [first, last] = if is_swapped { [nb, na] } else { [na, nb] };
                let mut path: Vec<Vec3> = paths[0].iter().rev().copied().collect();
                path[0] = half.at(at);
                let end = path.len() - 1;
                path[end].x = middle;
                let mut over = spread(&path, seam);
                over[seam as usize].x = middle;
                let (near, far) = (first / 2 - seam, last / 2 - seam);
                let near = self.add_all(&half.arc(0.0, at, near));
                let foot = near[near.len() - 1];
                let far = self.add_all(&half.arc(at, 1.0, far)[1..]);
                let over = self.add_all(&over[1..]);
                let trunk = [&near[..], &far[..]].concat();
                let first = [&near[..], &over[..]].concat();
                let mut last: Vec<u32> = over.iter().rev().copied().collect();
                last.push(foot);
                last.extend(&far);
                if is_swapped {
                    (trunk, last, Some(first))
                } else {
                    (trunk, first, Some(last))
                }
            }
            _ => {
                let [f, g] = [foot(&paths[0]), foot(&paths[1])];
                let (to_first, to_last) = if f < g { (0, 1) } else { (1, 0) };
                let (f, g) = (f.min(g).clamp(0.02, 0.9), f.max(g).clamp(0.1, 0.98));
                let g = g.max(f + 0.05);
                let near = na - seam;
                let rest = x / 2 - near;
                let before = (rest as f32 * f / (f + 1.0 - g)).round() as i32;
                let before = before.clamp(1, rest - 1);
                let mut path: Vec<Vec3> = paths[to_last].iter().rev().copied().collect();
                path.extend(&paths[to_first][1..]);
                let end = path.len() - 1;
                (path[0], path[end]) = (half.at(g), half.at(f));
                let over = spread(&path, seam);
                let start = self.add_all(&half.arc(0.0, f, before)[..before as usize]);
                let near = self.add_all(&half.arc(f, g, near));
                let stop = self.add_all(&half.arc(g, 1.0, rest - before)[1..]);
                let over = self.add_all(&over[1..seam as usize]);
                let trunk = [&start[..], &near[..], &stop[..]].concat();
                let side = [&near[..], &over[..]].concat();
                let mut rest = start;
                rest.push(near[0]);
                rest.extend(over.iter().rev());
                rest.push(near[near.len() - 1]);
                rest.extend(stop);
                (trunk, side, Some(rest))
            }
        };
        let mut rims = vec![(trunk, high, trunk_rim), (a, low, rim_a)];
        rims.extend(rim_b.map(|rim| (b, low, rim)));
        for (tube, side, mut rim) in rims {
            let is_half = self
                .sides
                .as_ref()
                .is_some_and(|sides| sides.places[tube] == Place::Middle);
            let wanted = if is_half {
                self.around[tube] / 2 + 1
            } else {
                self.around[tube]
            };
            if rim.len() as i32 != wanted {
                return Err(format!("{} points around a limb of {wanted}", rim.len()));
            }
            if up < 0.0 {
                rim.reverse();
            }
            self.rims[tube][side] = Some(rim);
        }
        Ok(())
    }

    /// Fills in the left half of a tube in the middle.
    pub fn even_sleeve(
        &mut self,
        which: usize,
        tube: &Tube,
        limbs: &Limbs,
        joints: &[(Vec3, f32)],
    ) -> Result<(), String> {
        let slices = std::mem::take(&mut self.slices[which]);
        let rims = std::mem::take(&mut self.rims[which]);
        let levels = self.rows(which, &rims, &slices, joints);
        let rows = levels.len() - 1;
        let first = usize::from(rims[0].is_some());
        let last = if rims[1].is_some() { rows } else { rows + 1 };
        let count = self.around[which] / 2;
        let mut rings: Vec<Vec<u32>> = rims[0].iter().cloned().collect();
        for level in &levels[first..last.max(first)] {
            let line = tube.slice(self.flow, *level);
            let half = Half::new(&line, self.flow, self.middle())?;
            let points = half.arc(0.0, 1.0, count);
            rings.push(self.add_all(&points));
        }
        rings.extend(rims[1].iter().cloned());
        for pair in rings.windows(2) {
            for k in 0..count as usize {
                self.quads
                    .push([pair[0][k], pair[1][k], pair[1][k + 1], pair[0][k + 1]]);
            }
        }
        let tip = |end: usize| self.flow.dense.points[limbs.ends[tube.ends[end]].point as usize];
        let tips = [tip(0), tip(1)];
        if rims[0].is_none() {
            self.even_cap(&rings[0], tips[0], false);
        }
        if rims[1].is_none() {
            self.even_cap(&rings[rings.len() - 1], tips[1], true);
        }
        Ok(())
    }

    /// The left half of a [`cap`](Self::cap), of which the middle line cuts two sides in
    /// half.
    fn even_cap(&mut self, rim: &[u32], tip: Vec3, is_top: bool) {
        self.fixed.extend(rim);
        let half = rim.len() - 1;
        // How many quads there are from the middle to the side, and along that.
        let wide = ((half as f32 / 4.0).round() as usize).max(1);
        let tall = half - 2 * wide;
        let on_rim = |x: usize, y: usize| {
            if y == 0 {
                Some(rim[x])
            } else if x == wide {
                Some(rim[wide + y])
            } else if y == tall {
                Some(rim[half - x])
            } else {
                None
            }
        };
        let middle = self.middle();
        // Negative steps are on the right.
        let at = |x: isize, y: usize| {
            let i = on_rim(x.unsigned_abs(), y).expect("on the rim");
            let p = self.points[i as usize];
            if x < 0 { across(middle, p) } else { p }
        };
        let mut inner = Vec::new();
        let side = wide as isize;
        for y in 1..tall {
            for x in 0..side {
                let u = (x + side) as f32 / (2 * side) as f32;
                let v = y as f32 / tall as f32;
                let flat = at(x, 0).lerp(at(x, tall), v) + at(-side, y).lerp(at(side, y), u)
                    - at(-side, 0)
                        .lerp(at(side, 0), u)
                        .lerp(at(-side, tall).lerp(at(side, tall), u), v);
                let rise = 16.0 * u * (1.0 - u) * v * (1.0 - v);
                let mut p = flat.lerp(tip, 0.8 * rise);
                if x == 0 {
                    p.x = middle;
                }
                inner.push(p);
            }
        }
        let first = self.points.len();
        self.points.extend(inner);
        let id = |x: usize, y: usize| match on_rim(x, y) {
            Some(i) => i,
            None => (first + (y - 1) * wide + x) as u32,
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
