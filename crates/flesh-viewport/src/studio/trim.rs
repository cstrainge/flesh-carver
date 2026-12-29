//! Slicing something off with a line drawn over it.

use flesh_kernel::{Brush, Scar, Vec3};

use super::Studio;
use crate::OrbitCamera;

/// How many places along the line are looked at.
const RAYS: usize = 96;

/// What came of a line that was drawn to cut with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trimmed {
    Fine,
    /// There is no skin under it, or only a spot.
    Missed,
}

impl Studio {
    /// Which way what comes off lies from a line over the picture, given by the rays through its
    /// ends. That is the side with less of the creature, or the one with more for `is_other`.
    /// `None` for a line without any length.
    pub fn trim_side(&self, camera: &OrbitCamera, ends: [Vec3; 2], is_other: bool) -> Option<Vec3> {
        let out = ends[0].cross(ends[1]).try_normalize()?;
        let eye = camera.eye();
        let bones = self.seen().parts().iter().filter(|part| !part.is_muscle);
        let sides = bones.flat_map(|part| {
            const SPOTS: usize = 8;
            let bone = &part.posed;
            let [a, b] = [bone.start(), bone.end()];
            let [from, to] = bone.radii();
            (0..SPOTS).map(move |i| {
                let t = (i as f32 + 0.5) / SPOTS as f32;
                let thick = from + (to - from) * t;
                let most = thick * thick * (a.distance(b) + thick);
                most * (a.lerp(b, t) - eye).dot(out).signum()
            })
        });
        let is_less = sides.sum::<f32>() < 0.0;
        Some(if is_less != is_other { out } else { -out })
    }

    /// Slices off what hangs past a line over the picture, see [`trim_side`](Self::trim_side).
    /// It goes through what the line crosses, and not through what is behind that.
    pub fn trim(&mut self, camera: &OrbitCamera, ends: [Vec3; 2], is_other: bool) -> Trimmed {
        let Some(out) = self.trim_side(camera, ends, is_other) else {
            return Trimmed::Missed;
        };
        let Some([a, b, deep]) = self.under_line(camera, ends) else {
            return Trimmed::Missed;
        };
        self.finish_plates();
        self.ready_clay();
        if self.in_background && self.on_mold(None, None, a).is_none() {
            // On a limb that the old clay knows nothing of.
            self.finish_clay();
        }
        let place = |p: Vec3| self.on_mold(None, None, p);
        // The way out is turned as much as the skin is there.
        let aside = a.lerp(b, 0.5) + out * 0.02 * self.size;
        let (Some(qa), Some(qb), Some(qd)) = (place(a), place(b), place(deep)) else {
            return Trimmed::Missed;
        };
        let normal = (b - a).cross(deep - a);
        let normal_there = (qb - qa).cross(qd - qa).normalize_or_zero();
        let is_along = normal.dot(aside - a) > 0.0;
        let gone =
            qa.lerp(qb, 0.5) + normal_there * if is_along { 0.02 } else { -0.02 } * self.size;

        let in_hand = self.sheet_in_hand();
        if let Some(name) = &in_hand {
            self.ready_sheet(name, true);
        }
        let mut cut = Scar::sculpting(Brush::Trim, qa.distance(qb), 1.0).on_slider(in_hand);
        cut = cut.put_in_bone(self.is_in_bones());
        for q in [qa, qb, qd, gone] {
            cut.extend(self.clay.bind(q));
        }
        let copies = self.copies_from(qa.lerp(qb, 0.5));
        let copies = copies.into_iter().filter_map(|mut copy| {
            let cut = copy.pull(&self.clay, &cut, None).into_iter().next();
            cut.filter(Scar::is_visible)
        });
        let cuts: Vec<_> = std::iter::once(cut.clone()).chain(copies).collect();
        let from = self.strokes.len();
        for cut in cuts {
            let mut stroke = vec![cut];
            stroke.extend(self.twin_scars(&stroke));
            for scar in &mut stroke {
                *scar = self.clay.measured(scar);
            }
            self.strokes.push(stroke);
        }
        self.bundle(from);
        self.undone.clear();
        self.repose();
        Trimmed::Fine
    }

    /// Where a line over the picture begins and ends on the skin, and the deepest place that it
    /// comes out at the back of what it crosses.
    fn under_line(&self, camera: &OrbitCamera, ends: [Vec3; 2]) -> Option<[Vec3; 3]> {
        let (seen, eye) = (self.seen(), camera.eye());
        let [_, _, forward] = camera.axes();
        let far = |p: Vec3| (p - eye).dot(forward);
        let hits = (0..RAYS).filter_map(|i| {
            let ray = ends[0].lerp(ends[1], i as f32 / (RAYS - 1) as f32);
            let ray = ray.normalize();
            let front = seen.raycast(eye, ray)?;
            if seen.is_hard_at(front) || self.sculpted_plate(front).is_some() {
                return None;
            }
            // Through the flesh, up to where it ends.
            let step = 0.002 * self.size;
            let mut back = front + ray * step;
            for _ in 0..2000 {
                let away = seen.distance(back).step();
                if away > 0.0 {
                    break;
                }
                back += ray * (-away).max(step);
            }
            Some([front, back])
        });
        let hits: Vec<_> = hits.collect();
        // What is closest, and all that is no further behind it than it is thick.
        let first = hits.iter().min_by(|a, b| far(a[0]).total_cmp(&far(b[0])))?;
        let mut last = far(first[1]);
        let mut by_depth: Vec<_> = hits.iter().collect();
        by_depth.sort_by(|a, b| far(a[0]).total_cmp(&far(b[0])));
        for [front, back] in by_depth {
            if far(*front) <= last {
                last = last.max(far(*back));
            }
        }
        let crossed: Vec<_> = hits.iter().filter(|hit| far(hit[0]) <= last).collect();
        let deep = crossed
            .iter()
            .max_by(|a, b| far(a[1]).total_cmp(&far(b[1])))?;
        let [start, .., end] = &crossed[..] else {
            return None;
        };
        Some([start[0], end[0], deep[1]])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shelf::Creature;

    /// Looks at a finger from above, and draws a line across it halfway between two joints.
    fn cut(studio: &mut Studio, is_other: bool) -> [Vec3; 2] {
        let joint = |i: usize| {
            let bone = studio.flesh().part(&format!("index.{i}")).unwrap();
            (bone.posed.start(), bone.posed.radii()[0])
        };
        let ([a, thick], b) = ([joint(3).0, Vec3::splat(joint(3).1)], joint(3 - 1).0);
        let middle = a.lerp(b, 0.5);
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        camera.target = middle;
        let [_, _, forward] = camera.axes();
        let across = (a - b).cross(forward).normalize() * 1.6 * thick.x;
        let ends = [middle - across, middle + across].map(|p| (p - camera.eye()).normalize());
        assert_eq!(studio.trim(&camera, ends, is_other), Trimmed::Fine);
        studio.finish_clay();
        [a, b]
    }

    fn is_flesh(studio: &Studio, p: Vec3) -> bool {
        studio.flesh().distance(p).value < 0.0
    }

    #[test]
    fn a_line_across_a_finger_takes_its_tip_off() {
        let mut studio = Creature::demo().studio;
        let count = studio.strokes().len();
        let bones = ["thumb", "middle", "ring"].map(|name| format!("{name}.3"));
        let others = bones.map(|name| studio.flesh().part(&name).unwrap().posed.start());
        let plates = |studio: &Studio| {
            let plates = studio.flesh().plates().iter();
            plates.map(|plate| plate.name.clone()).collect::<Vec<_>>()
        };
        let all = plates(&studio);
        let [gone, kept] = cut(&mut studio, false);
        // Its claw had nothing left to sit on.
        assert_eq!(plates(&studio).len(), all.len() - 1);
        assert!(!is_flesh(&studio, gone) && is_flesh(&studio, kept));
        assert!(others.iter().all(|p| is_flesh(&studio, *p)));
        assert_eq!(studio.strokes().len(), count + 1);
        studio.undo();
        studio.finish_clay();
        assert!(is_flesh(&studio, gone));
        assert_eq!(plates(&studio), all);
        // Off with everything but the tip, and it hangs together up to the shoulder.
        let [kept, gone] = cut(&mut studio, true);
        assert!(!is_flesh(&studio, gone) && is_flesh(&studio, kept));
        // Tips of longer fingers are on this side of the cut, and keep their claws.
        assert!(!is_flesh(&studio, others[0]));
        assert!(!plates(&studio).iter().any(|name| name.contains("thumb")));
        assert!(plates(&studio).iter().any(|name| name.contains("index")));
    }

    #[test]
    fn a_bone_is_sliced_and_not_the_flesh_on_it() {
        let mut studio = Creature::demo().studio;
        let before = studio.contents();
        studio.set_depth(crate::Anatomy::Bones);
        studio.finish_clay();
        let [gone, kept] = cut(&mut studio, false);
        assert!(studio.strokes().last().unwrap()[0].is_in_bone());
        assert!(!is_flesh(&studio, gone) && is_flesh(&studio, kept));
        studio.set_depth(crate::Anatomy::Clothes);
        studio.finish_clay();
        assert!(is_flesh(&studio, gone) && is_flesh(&studio, kept));
        studio.undo();
        assert_eq!(studio.contents(), before);
    }
}
