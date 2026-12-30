//! Changing strokes that are in the clay already.

use std::borrow::Cow;

use super::{Anchor, Brush, Clay, Mold, Quat, SPACING, Scar, Vec3};
use crate::alike::thickness;

/// A limb that is thicker or thinner by less than this part is still as thick.
const SAME: f32 = 0.005;

impl Clay {
    /// Where a stroke runs, in the frame that the clay is in. Points whose bones are gone
    /// are left out.
    pub fn course(&self, scar: &Scar) -> Vec<Vec3> {
        let points = scar.points().iter();
        points
            .filter_map(|anchors| self.mold.place(anchors))
            .collect()
    }

    /// The nearest place on the surface and the way out of it, evened out over `span`.
    pub fn surface(&self, q: Vec3, span: f32) -> (Vec3, Vec3) {
        self.land(q, span.max(self.voxel))
    }

    /// A stroke pushed over the surface, so that what was `from` ends up at `to`. It keeps its
    /// shape as well as the surface there allows, and stays as straight.
    pub fn slide(&self, scar: &Scar, from: Vec3, to: Vec3) -> Scar {
        let course = self.course(scar);
        let span = scar.width().max(3.0 * self.voxel);
        let out = |q: Vec3| self.surface(q, span).1;
        let turn = Quat::from_rotation_arc(out(from), out(to));
        if matches!(scar.brush(), Some((Brush::Trim, _))) {
            // A cut stays as straight as it was.
            let points = course.iter().map(|q| self.bind(to + turn * (*q - from)));
            return scar.with_points(points.collect());
        }
        let is_pull = scar.grabs();
        if let ([a, b], true) = (&course[..], is_pull) {
            let (start, up) = self.surface(to + turn * (*a - from), span);
            let turn = Quat::from_rotation_arc(out(*a), up);
            let points = [start, start + turn * (*b - *a)];
            return scar.with_points(points.map(|q| self.bind(q)).to_vec());
        }
        let away = |i: &usize| course[*i].distance_squared(from);
        let Some(nearest) = (0..course.len()).min_by(|a, b| away(a).total_cmp(&away(b))) else {
            return scar.clone();
        };
        // From the hand outward, each point next to the one before.
        let mut moved = course.clone();
        let step = |last: (Vec3, Vec3, Quat), next: Vec3| {
            let (old, new, turn) = last;
            let (at, up) = self.surface(new + turn * (next - old), span);
            let turn = Quat::from_rotation_arc((turn * out(next)).normalize(), up) * turn;
            (next, at, turn.normalize())
        };
        let first = step((from, to, turn), course[nearest]);
        moved[nearest] = first.1;
        let mut last = first;
        for i in nearest + 1..course.len() {
            last = step(last, course[i]);
            moved[i] = last.1;
        }
        last = first;
        for i in (0..nearest).rev() {
            last = step(last, course[i]);
            moved[i] = last.1;
        }
        scar.with_points(moved.into_iter().map(|q| self.bind(q)).collect())
    }

    /// The same stroke with a wider or narrower brush, and as many points as that needs.
    pub fn resized(&self, scar: &Scar, width: f32) -> Scar {
        let resized = scar.with_width(width);
        if scar.is_whole_only() || scar.brush().is_none() {
            return resized;
        }
        let course = self.course(scar);
        let Some(first) = course.first() else {
            return resized;
        };
        // How hard the pen pressed, unless the points are no longer the same ones.
        let press = |i: usize| match course.len() == scar.points().len() {
            true => scar.press(i),
            false => 1.0,
        };
        let numbers = |i: usize| scar.numbers(i * scar.points().len() / course.len());
        let (mut end, mut now) = (*first, press(0));
        let mut points = vec![end];
        let mut dense = resized.with_points(Vec::new());
        dense.extend_with(self.bind(end), now, numbers(0));
        for (i, next) in course.iter().enumerate().skip(1) {
            loop {
                let spacing = Self::spacing_for(&resized, now);
                let far = end.distance(*next);
                if far < spacing {
                    break;
                }
                now += (press(i) - now) * (spacing / far);
                end += (*next - end).normalize() * spacing;
                points.push(end);
                dense.extend_with(self.bind(end), now, numbers(i));
            }
        }
        // What is shorter than the brush is wide stays as strong as it was.
        let least = course.len().min((2.0 / SPACING).ceil() as usize);
        if points.len() >= least {
            return dense;
        }
        points = evenly(&course, least);
        resized.with_points(points.into_iter().map(|q| self.bind(q)).collect())
    }

    /// How thick the bones are that hold a stroke, on the whole, or the solid limb that it is on.
    /// `None` on a plate that was drawn.
    fn girth(&self, scar: &Scar) -> Option<f32> {
        let body = match &*self.mold {
            Mold::Body(body) => body,
            Mold::Plate(plate) => {
                let on_it = scar.points().iter().flatten();
                let on_it: Vec<_> = on_it.filter(|a| a.bone == plate.name).collect();
                let thick = on_it.iter().map(|a| plate.thickness_at(a.coords.t));
                let count = on_it.len() as f32;
                return (plate.is_limb && count > 0.0).then(|| thick.sum::<f32>() / count);
            }
        };
        let anchors = scar.points().iter().flatten();
        let held = anchors.filter_map(|anchor| {
            let part = body.part(&anchor.bone)?;
            let thick = thickness(&part.rest, anchor.coords.t);
            Some((thick * anchor.weight, anchor.weight))
        });
        let (sum, all) = held.fold((0.0, 0.0), |(a, b), (c, d)| (a + c, b + d));
        (all > 0.0).then(|| sum / all)
    }

    /// The same stroke, which from now on goes by how thick the limb is here.
    pub fn measured(&self, scar: &Scar) -> Scar {
        scar.with_girth(self.girth(scar).filter(|_| scar.brush().is_some()))
    }

    /// A stroke as big as it is now, on a limb that may have become thicker or thinner since it
    /// was made. So details keep their proportions.
    pub fn fitted<'a>(&self, scar: &'a Scar) -> Cow<'a, Scar> {
        let now = scar.girth().and_then(|_| self.girth(scar));
        let (Some(then), Some(now)) = (scar.girth(), now) else {
            return Cow::Borrowed(scar);
        };
        let bigger = now / then;
        let on_plate = self.plate().is_some();
        if (bigger - 1.0).abs() < SAME {
            return Cow::Borrowed(scar);
        }
        let scar = scar.with_girth(Some(now));
        let width = scar.width() * bigger;
        let grow = |anchors: &Vec<_>| {
            let mut anchors: Vec<Anchor> = anchors.clone();
            for anchor in &mut anchors {
                anchor.coords.height *= bigger;
            }
            self.mold.place(&anchors)
        };
        if matches!(scar.brush(), Some((Brush::Trim, _))) && !on_plate {
            let points = scar.points().iter().filter_map(grow);
            let points = points.map(|q| self.bind(q)).collect();
            return Cow::Owned(scar.with_width(width).with_points(points));
        }
        let ([start, end], true) = (scar.points(), scar.grabs()) else {
            return Cow::Owned(self.resized(&scar, width));
        };
        if on_plate {
            // What holds on to a solid limb goes by how thick that is already.
            return Cow::Owned(scar.with_width(width));
        }
        // Everything around the bones is bigger, and so is the way that a lump was pulled.
        let grown = [start, end].map(grow);
        let [Some(from), Some(to)] = grown else {
            return Cow::Owned(scar.with_width(width));
        };
        let start = self.surface(from, 0.0).0;
        let points = [start, start + to - from].map(|q| self.bind(q));
        Cow::Owned(scar.with_width(width).with_points(points.to_vec()))
    }
}

/// This many points along a line, all as far apart.
fn evenly(line: &[Vec3], count: usize) -> Vec<Vec3> {
    let mut stops = vec![0.0];
    for ends in line.windows(2) {
        stops.push(stops[stops.len() - 1] + ends[0].distance(ends[1]));
    }
    let long = stops[stops.len() - 1];
    let points = (0..count).map(|i| {
        let at = long * i as f32 / (count - 1).max(1) as f32;
        let next = stops.partition_point(|stop| *stop < at);
        let next = next.clamp(1, line.len().max(2) - 1);
        let (Some(a), Some(b)) = (line.get(next - 1), line.get(next)) else {
            return line[0];
        };
        let [from, to] = [stops[next - 1], stops[next]];
        a.lerp(*b, ((at - from) / (to - from).max(1e-12)).clamp(0.0, 1.0))
    });
    points.collect()
}
