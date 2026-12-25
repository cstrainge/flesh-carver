use flesh_kernel::{Armature, Field, Pose, Quat, Scar, ScarRelief, Strand, Vec3};

use crate::Hinge;

/// A creature on the table: its pose, its scars, and the brush that makes them.
pub struct Studio {
    armature: Armature,
    hinge: Option<Hinge>,
    bend: f32,
    flesh: Field,
    /// One entry per stroke. A stroke that slips off the flesh and lands
    /// elsewhere leaves several scars.
    strokes: Vec<Vec<Scar>>,
    undone: Vec<Vec<Scar>>,
    /// The strokes in the current pose.
    strands: Vec<Vec<Strand>>,
    scars: ScarRelief,
    brush: f32,
    /// Where the pointer last touched the flesh, and the smoothed tip behind it.
    touch: Option<(Vec3, Vec3)>,
}

impl Studio {
    const BRUSH: f32 = 0.0065;

    /// # Panics
    ///
    /// If the armature is not valid.
    pub fn new(armature: Armature, hinge: Option<Hinge>) -> Self {
        let flesh = armature.compile().expect("the armature is valid");
        Self {
            armature,
            hinge,
            bend: 0.0,
            flesh,
            strokes: Vec::new(),
            undone: Vec::new(),
            strands: Vec::new(),
            scars: ScarRelief::default(),
            brush: Self::BRUSH,
            touch: None,
        }
    }

    /// The creature in its current pose, without scars.
    pub fn flesh(&self) -> &Field {
        &self.flesh
    }

    pub fn scars(&self) -> &ScarRelief {
        &self.scars
    }

    pub fn bend(&self) -> f32 {
        self.bend
    }

    /// Bends the hinge to an angle from rest, as far as it goes. Does nothing to
    /// a creature without one.
    pub fn set_bend(&mut self, angle: f32) {
        let Some(hinge) = self.hinge else {
            return;
        };
        let [open, closed] = hinge.range;
        self.bend = angle.clamp(open, closed);
        let turn = Quat::from_axis_angle(hinge.axis, self.bend);
        self.flesh = self
            .armature
            .compile_posed(Pose::default().bend(hinge.joint, turn))
            .expect("the armature was valid at rest");
        self.strands = self.strokes.iter().map(|s| self.trace(s)).collect();
        self.settle();
    }

    /// Bends the hinge to a point in its range: 0 is open and 1 is closed.
    pub fn set_flex(&mut self, amount: f32) {
        if let Some(hinge) = self.hinge {
            let [open, closed] = hinge.range;
            self.set_bend(open + (closed - open) * amount);
        }
    }

    /// Where the hinge is in its range: 0 is open and 1 is closed.
    pub fn flex(&self) -> f32 {
        self.hinge.map_or(0.0, |hinge| {
            let [open, closed] = hinge.range;
            (self.bend - open) / (closed - open)
        })
    }

    /// Makes the next stroke wider or narrower.
    pub fn resize_brush(&mut self, factor: f32) {
        self.brush = (self.brush * factor).clamp(0.002, 0.02);
    }

    /// Puts the brush down. Returns false if the ray misses the flesh.
    pub fn press(&mut self, origin: Vec3, ray: Vec3) -> bool {
        let Some(hit) = self.flesh.raycast(origin, ray) else {
            return false;
        };
        self.strokes.push(Vec::new());
        self.strands.push(Vec::new());
        self.land(hit);
        true
    }

    /// Drags the brush to where a ray meets the flesh. Call it every few pixels
    /// of pointer travel, so the scar follows the surface in between.
    pub fn drag(&mut self, origin: Vec3, ray: Vec3) {
        if self.strokes.is_empty() {
            return;
        }
        let Some(hit) = self.flesh.raycast(origin, ray) else {
            self.lift();
            return;
        };
        match self.touch {
            // A leap means the brush slid past an edge onto something behind it.
            Some((last, tip)) if last.distance(hit) < 4.0 * self.brush => {
                // Trailing behind the pointer takes the shake out of the hand.
                let tip = tip.lerp(hit, 0.35);
                self.touch = Some((hit, tip));
                self.draw_to(tip);
            }
            Some(_) => {
                self.lift();
                self.land(hit);
            }
            None => self.land(hit),
        }
    }

    /// Finishes the stroke. One that never left its first spot leaves no scar.
    pub fn release(&mut self) {
        self.lift();
        if let Some(stroke) = self.strokes.last_mut() {
            stroke.retain(Scar::is_visible);
            if stroke.is_empty() {
                self.strokes.pop();
            } else {
                self.undone.clear();
            }
        }
        self.strands = self.strokes.iter().map(|s| self.trace(s)).collect();
        self.settle();
    }

    pub fn undo(&mut self) {
        if let Some(stroke) = self.strokes.pop() {
            self.undone.push(stroke);
            self.strands.pop();
            self.settle();
        }
    }

    pub fn redo(&mut self) {
        if let Some(stroke) = self.undone.pop() {
            self.strands.push(self.trace(&stroke));
            self.strokes.push(stroke);
            self.settle();
        }
    }

    fn land(&mut self, hit: Vec3) {
        self.touch = Some((hit, hit));
        let mut scar = Scar::new(self.brush);
        scar.push(&self.flesh, hit);
        if let Some(stroke) = self.strokes.last_mut() {
            stroke.push(scar);
        }
        self.retrace();
    }

    /// Lets the tip catch up with the pointer and leaves the surface.
    fn lift(&mut self) {
        let Some((hit, tip)) = self.touch.take() else {
            return;
        };
        let steps = (tip.distance(hit) / Scar::spacing(self.brush)).ceil();
        for i in 1..=steps as usize {
            self.draw_to(tip.lerp(hit, i as f32 / steps));
        }
    }

    fn draw_to(&mut self, p: Vec3) {
        let spacing = Scar::spacing(self.brush);
        let (Some(stroke), Some(strands)) = (self.strokes.last_mut(), self.strands.last()) else {
            return;
        };
        let end = strands
            .last()
            .and_then(|strand| strand.points().last())
            .map(|point| point.position);
        if let (Some(scar), Some(end)) = (stroke.last_mut(), end)
            && end.distance(p) >= spacing
        {
            scar.push(&self.flesh, p);
            self.retrace();
        }
    }

    fn trace(&self, stroke: &[Scar]) -> Vec<Strand> {
        stroke.iter().map(|scar| scar.strand(&self.flesh)).collect()
    }

    /// Updates the scar being painted, leaving the others alone.
    fn retrace(&mut self) {
        let (Some(stroke), Some(strands)) = (self.strokes.last(), self.strands.last_mut()) else {
            return;
        };
        if let Some(scar) = stroke.last() {
            strands.truncate(stroke.len() - 1);
            strands.push(scar.strand(&self.flesh));
        }
        self.settle();
    }

    fn settle(&mut self) {
        self.scars = ScarRelief::new(self.strands.iter().flatten());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{OrbitCamera, clawed_arm};

    /// Drags in a straight line across the image, in window heights from its
    /// center.
    fn stroke(studio: &mut Studio, from: [f32; 2], to: [f32; 2]) -> bool {
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        let ray = |t: f32| {
            camera.ray(
                from[0] + (to[0] - from[0]) * t,
                from[1] + (to[1] - from[1]) * t,
            )
        };
        if !studio.press(camera.eye(), ray(0.0)) {
            return false;
        }
        for i in 1..=100 {
            studio.drag(camera.eye(), ray(i as f32 / 100.0));
        }
        studio.release();
        true
    }

    fn studio() -> Studio {
        let (arm, hinge) = clawed_arm();
        Studio::new(arm, Some(hinge))
    }

    /// A stroke that runs through the elbow in the opening view.
    fn over_the_elbow(studio: &mut Studio) -> bool {
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        let [x, y] = camera.locate(Vec3::new(-0.06, -0.10, 0.0));
        stroke(studio, [x - 0.09, y + 0.02], [x + 0.09, y + 0.02])
    }

    #[test]
    fn a_drag_leaves_a_scar_that_survives_bending() {
        let mut studio = studio();
        assert!(over_the_elbow(&mut studio));
        let painted = studio.scars().points().len();
        assert!(painted > 15, "{painted} points");
        for flex in [0.0, 0.3, 0.7, 1.0] {
            studio.set_flex(flex);
            let widest = studio.strands[0][0]
                .points()
                .windows(2)
                .map(|link| link[0].position.distance(link[1].position))
                .fold(0.0, f32::max);
            assert!(widest < 0.012, "{widest} apart at {flex}");
        }
    }

    #[test]
    fn undo_and_redo_go_stroke_by_stroke() {
        let mut studio = studio();
        assert!(over_the_elbow(&mut studio));
        let scars = studio.scars().points().to_vec();
        studio.undo();
        assert!(studio.scars().points().is_empty());
        studio.undo();
        studio.redo();
        assert_eq!(studio.scars().points(), scars);
        studio.redo();
        assert_eq!(studio.scars().points(), scars);
    }

    #[test]
    fn clicks_and_misses_leave_nothing() {
        let mut studio = studio();
        assert!(!stroke(&mut studio, [-0.49, 0.49], [0.0, 0.0]));
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        let [x, y] = camera.locate(Vec3::new(-0.06, -0.10, 0.0));
        assert!(studio.press(camera.eye(), camera.ray(x, y)));
        studio.release();
        assert!(studio.scars().points().is_empty());
        assert!(studio.strokes.is_empty());
    }
}
