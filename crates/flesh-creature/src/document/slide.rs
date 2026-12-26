//! Moving a whole limb to another place on the body.

use std::collections::HashMap;

use flesh_kernel::{Armature, Quat, Vec3};

use super::{Document, Drag, shift};

/// How far anything may land from where it should, in meters.
const SLACK: f32 = 1e-3;

/// Where a limb goes, with everything that hangs from it.
#[derive(Debug, Clone, Copy)]
pub struct Slide<'a> {
    /// The first joint of the limb.
    pub limb: &'a str,
    /// The bone that it is on from now, and how far along, from 0 to 1.
    pub home: &'a str,
    pub along: f32,
    /// A point at rest that moves with the limb, and where that goes.
    pub from: Vec3,
    pub to: Vec3,
    /// How the limb turns around that point.
    pub turn: Quat,
}

impl Slide<'_> {
    fn moved(&self, p: Vec3) -> Vec3 {
        self.to + self.turn * (p - self.from)
    }
}

impl Document {
    /// Moves a limb. Call this for every move of the pointer, as with
    /// [`drag`](Self::drag): each starts over from before the first. Returns false, and
    /// leaves the creature as it was before the drag, if this file cannot do that.
    pub fn slide(&mut self, slide: &Slide<'_>) -> bool {
        let drag = self.start(slide.limb);
        self.set_tree(drag.before.clone());
        let is_done = self.try_slide(&drag, slide).is_some();
        if !is_done {
            self.set_tree(drag.before.clone());
        }
        self.drag = Some(drag);
        is_done
    }

    fn try_slide(&mut self, drag: &Drag, slide: &Slide<'_>) -> Option<()> {
        let before = self.build().armature?;
        let first = drag.points.iter().find(|h| h.joint == slide.limb)?;
        let root = before.find(slide.limb)?;
        if first.index != 0 || root == Armature::ROOT {
            return None;
        }
        let depth = |joint: &str| {
            let above = std::iter::successors(before.find(joint), |joint| before.parent_of(*joint));
            above.take_while(|joint| *joint != root).count()
        };
        let is_moving = |joint: &str| {
            let above = std::iter::successors(before.find(joint), |joint| before.parent_of(*joint));
            above.into_iter().any(|joint| joint == root)
        };
        if is_moving(slide.home) {
            return None;
        }
        // Each limb that comes along, and the one it is on before it.
        let starts = drag.points.iter().filter(|h| h.index == 0);
        let mut limbs: Vec<_> = starts.filter(|h| is_moving(&h.joint)).collect();
        limbs.sort_by_key(|h| depth(&h.joint));

        let (parent, _, _) = self.seat(drag, slide.home, slide.along)?;
        self.write_lines(&first.kind, &first.spline, Some(vec![("parent", parent)]))
            .then_some(())?;
        let goals: HashMap<_, _> = drag
            .points
            .iter()
            .map(|h| {
                let goal = match is_moving(&h.joint) {
                    true => slide.moved(h.position),
                    false => h.position,
                };
                (&*h.joint, goal)
            })
            .collect();
        for limb in limbs {
            let points = self.build().points;
            let own: Vec<_> = points.iter().filter(|h| h.spline == limb.spline).collect();
            let by = own
                .iter()
                .map(|h| Some(*goals.get(&*h.joint)? - h.position));
            let by = by.collect::<Option<Vec<_>>>()?;
            self.set_tree(shift(self.tree(), &self.name, own.first()?, &by)?);
        }
        let body = self.build();
        let is_there = |h: &crate::Handle| {
            let goal = goals.get(&*h.joint);
            goal.is_some_and(|goal| goal.distance(h.position) < SLACK)
        };
        if body.points.len() != drag.points.len() || !body.points.iter().all(is_there) {
            return None;
        }
        self.bring_along(&before, &body.armature?, slide, &is_moving)
    }

    /// Puts what is on the limb where it was on it. The bones may have turned another
    /// way around their own length.
    fn bring_along(
        &mut self,
        before: &Armature,
        after: &Armature,
        slide: &Slide<'_>,
        is_moving: &dyn Fn(&str) -> bool,
    ) -> Option<()> {
        let flesh = [before.compile().ok()?, after.compile().ok()?];
        let on = |home: &str, along: f32, p: Vec3| {
            let from = before.seat_at_rest(&flesh[0], home, along)?;
            let to = after.seat_at_rest(&flesh[1], home, along)?;
            Some(to.inside(slide.moved(from.outside(p))))
        };
        let mut plates = Vec::new();
        for plate in before.plates().iter().filter(|p| is_moving(&p.home)) {
            let mut plate = plate.clone();
            for corner in &mut plate.outline {
                *corner = on(&plate.home, plate.along, *corner)?;
            }
            plates.push(plate);
        }
        if !plates.is_empty() {
            self.also(|document| document.set_plates(&plates))
                .then_some(())?;
        }
        for strap in before.straps() {
            let mut strap = strap.clone();
            let mut comes = false;
            for end in strap.ends.iter_mut().filter(|end| is_moving(&end.home)) {
                end.offset = on(&end.home, end.along, end.offset)?;
                comes = true;
            }
            if comes {
                self.also(|document| document.set_strap(&strap))
                    .then_some(())?;
            }
        }
        Some(())
    }
}
