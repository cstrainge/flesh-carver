//! Changing strokes that are in the clay already.

use super::{Brush, Clay, Quat, Scar, Vec3};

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
        let is_pull = matches!(scar.brush(), Some((Brush::Move, _)));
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
        if matches!(scar.brush(), Some((Brush::Move, _)) | None) {
            return resized;
        }
        let course = self.course(scar);
        let Some(first) = course.first() else {
            return resized;
        };
        let spacing = Self::spacing(width);
        let mut points = vec![*first];
        let mut end = *first;
        for next in &course[1..] {
            while end.distance(*next) >= spacing {
                end += (*next - end).normalize() * spacing;
                points.push(end);
            }
        }
        // A dab stays as strong as it was.
        while points.len() < course.len() && end == *first {
            points.push(*first);
        }
        resized.with_points(points.into_iter().map(|q| self.bind(q)).collect())
    }
}
