//! Making two plates of one, and one of two.

use std::sync::Arc;

use flesh_kernel::{Field, Pattern, Plate, Scar};

use super::{Body, Change, Studio, group::Part};

impl Studio {
    /// The two plates that are selected together, if that is all there is.
    fn pair(&self) -> Option<[&Plate; 2]> {
        let [Part::Plate(one), Part::Plate(other)] = self.group() else {
            return None;
        };
        let pair = [self.plate_named(one)?, self.plate_named(other)?];
        pair.iter().all(|plate| !plate.is_rod).then_some(pair)
    }

    /// Whether [`join`](Self::join) has two plates to work on.
    pub fn can_join(&self) -> bool {
        self.pair().is_some()
    }

    /// Makes one plate of the two that are selected. It keeps the looks of the first.
    /// Returns false if they are too far apart, or if the creature's file inherits one.
    pub fn join(&mut self) -> bool {
        let Some([one, other]) = self.pair() else {
            return false;
        };
        let lifted = [one, other].map(|plate| Pattern::of(&self.armature, self.flesh(), plate));
        let [Some(pattern), Some(added)] = lifted else {
            return false;
        };
        let (kept, gone) = (one.name.clone(), other.name.clone());
        let joined = pattern.joined(self.flesh(), &added);
        let Some(joined) = joined.and_then(|joined| self.seated(&joined)) else {
            return false;
        };
        let before = self.body();
        // Two halves of the creature that become one have no twin any more.
        let twins = self.other(&gone).filter(|twin| *twin != kept);
        let gone: Vec<_> = [gone].into_iter().chain(twins).collect();
        self.set_plate(&joined);
        if let Some(document) = &mut self.document {
            let is_gone = |name: &Arc<str>| document.also(|document| document.delete_plate(name));
            if !gone.iter().all(is_gone) {
                document.cancel();
                self.set_body(before);
                self.repose();
                return false;
            }
            if let Some(armature) = document.build().armature {
                self.armature = armature;
            }
        } else {
            for name in &gone {
                self.armature.remove_plate(name);
            }
        }
        self.ungroup();
        self.pick_plate(kept);
        self.keep_with_scars(before);
        true
    }

    /// Cuts a plate in two and selects the first part. `before` is the body from before
    /// the drag that did it.
    pub(super) fn split_plate(&mut self, before: Body, halves: [Plate; 2]) {
        let [first, second] = halves;
        self.set_plate(&first);
        if self.add_plate_too(second).is_none() {
            if let Some(document) = &mut self.document {
                document.cancel();
            }
            self.set_body(before);
            self.repose();
            return;
        }
        self.keep_with_scars(before);
    }

    /// The plate of a pattern, on the bone that is nearest to its own middle.
    pub(super) fn seated(&self, pattern: &Pattern) -> Option<Plate> {
        let plate = pattern.laid(&self.armature, self.flesh())?;
        let pattern = Pattern::of(&self.armature, self.flesh(), &plate)?;
        pattern.laid(&self.armature, self.flesh())
    }

    /// Makes what happened to plates one step to undo. Scars in plates that changed stay
    /// where they are on the creature.
    fn keep_with_scars(&mut self, before: Body) {
        if let Some(document) = &mut self.document {
            document.release();
        }
        let strokes = self.strokes.clone();
        let compiled = [&before.armature, &self.armature].map(|body| body.compile());
        if let [Ok(old), Ok(new)] = compiled {
            let plates = before.armature.plates().iter();
            let changed = plates.filter(|plate| self.plate_named(&plate.name) != Some(plate));
            let changed: Vec<_> = changed.map(|plate| plate.name.clone()).collect();
            for stroke in &mut self.strokes {
                let scars = stroke
                    .iter()
                    .flat_map(|scar| relaid(scar, [&old, &new], &changed));
                *stroke = scars.collect();
            }
        }
        let change = Change::Bones(before, self.pose.clone(), strokes);
        self.changes.push((self.strokes.len(), change));
        self.undone.clear();
        self.repose();
    }
}

/// A scar on the new plates, in as many pieces as it takes.
fn relaid(scar: &Scar, [old, new]: [&Field; 2], changed: &[Arc<str>]) -> Vec<Scar> {
    let mut anchors = scar.points().iter().flatten();
    if !anchors.any(|anchor| changed.contains(&anchor.bone)) {
        return vec![scar.clone()];
    }
    if scar.brush().is_some() {
        return scar.moved_over(old, new);
    }
    let mut pieces = vec![Scar::new(scar.width())];
    for point in scar.strand(old).points() {
        // What was in the plate where the cut is now, falls onto the skin.
        if !pieces
            .last_mut()
            .is_some_and(|last| last.push(new, point.position))
        {
            let mut next = Scar::new(scar.width());
            next.push(new, point.position);
            pieces.push(next);
        }
    }
    pieces.retain(Scar::is_visible);
    pieces
}

#[cfg(test)]
mod tests {
    use flesh_creature::Document;
    use flesh_kernel::Vec3;

    use super::*;
    use crate::OrbitCamera;

    const REACH: f32 = 0.013;
    const SHELLS: &str = "creature beast { anatomy {
        bone body {
            points = [(0, 0, 0), (0, 0.6, 0)]
            radius = 0.2
        }
        plate shell_left {
            parent = body.points[0.5]
            outline = [(0.04, -0.12, 0.19), (0.14, -0.12, 0.14), (0.15, 0, 0.13), (0.14, 0.12, 0.14), (0.04, 0.12, 0.19), (0.03, 0, 0.19)]
            thickness = 0.005
        }
        plate shell_right {
            parent = body.points[0.5]
            outline = [(-0.04, -0.12, 0.19), (-0.14, -0.12, 0.14), (-0.15, 0, 0.13), (-0.14, 0.12, 0.14), (-0.04, 0.12, 0.19), (-0.03, 0, 0.19)]
            thickness = 0.005
        }
    } }";

    fn beast(name: &str, mirror: bool) -> (Studio, OrbitCamera) {
        let file = format!("flesh-join-{name}-{}.flesh", std::process::id());
        let path = std::env::temp_dir().join(file);
        std::fs::write(&path, SHELLS).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        std::fs::remove_file(&path).unwrap();
        studio.set_mirror(mirror);
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        (studio, camera)
    }

    fn names(studio: &Studio) -> Vec<String> {
        let plates = studio.armature.plates().iter();
        let mut names: Vec<_> = plates.map(|plate| plate.name.to_string()).collect();
        names.sort();
        names
    }

    fn hard(studio: &Studio, p: Vec3) -> Option<Arc<str>> {
        let hit = studio.flesh.raycast(p.with_z(2.0), -Vec3::Z)?;
        let plates = studio.flesh.plates().iter();
        let near = plates.filter(|plate| plate.distance(hit) < 1e-3);
        near.map(|plate| plate.name.clone()).next()
    }

    /// Drops a corner of the left shell on the one across from it.
    fn cut(studio: &mut Studio, camera: &OrbitCamera) {
        studio.pick_plate("shell_left".into());
        let corners = studio.flesh.plate("shell_left").unwrap().corners()[0].clone();
        let [from, to] = [corners[2], corners[5]].map(|corner| camera.locate(corner));
        assert!(studio.corner_press(camera, from, REACH));
        for i in 1..=20 {
            let t = i as f32 / 20.0;
            let at = [0, 1].map(|k| from[k] + (to[k] - from[k]) * t);
            studio.select_drag(camera, at);
        }
        assert!(studio.cut_in_hand().is_some());
        // Nothing has moved yet.
        let now = &studio.flesh.plate("shell_left").unwrap().corners()[0];
        assert!(now[2].distance(corners[2]) < 1e-3);
        studio.select_release();
    }

    #[test]
    fn a_plate_is_cut_in_two_and_joined_again() {
        let (mut studio, camera) = beast("cut", false);
        let flesh = studio.armature.compile().unwrap();
        let mut scar = Scar::new(0.01);
        for i in 0..=20 {
            let from = Vec3::new(0.09, 0.22 + 0.008 * i as f32, 2.0);
            assert!(scar.push(&flesh, flesh.raycast(from, -Vec3::Z).unwrap()));
        }
        studio.strokes.push(vec![scar]);
        let text = studio.document.as_ref().unwrap().text();
        cut(&mut studio, &camera);
        assert_eq!(names(&studio), ["plate1", "shell_left", "shell_right"]);
        let [low, high] = [0.22, 0.38].map(|y| hard(&studio, Vec3::new(0.09, y, 0.0)));
        assert!(low.is_some() && high.is_some() && low != high);
        assert!(studio.strokes[0].len() >= 2, "a piece in each");
        let split = studio.document.as_ref().unwrap().text();

        studio.group = ["shell_left", "plate1"]
            .map(|name| Part::Plate(name.into()))
            .to_vec();
        assert!(studio.can_join() && studio.join());
        assert_eq!(names(&studio), ["shell_left", "shell_right"]);
        let plate = studio.plate_named("shell_left").unwrap();
        assert_eq!((plate.outline.len(), plate.sharp.len()), (6, 0));
        for y in [0.2, 0.3, 0.4] {
            assert!(hard(&studio, Vec3::new(0.09, y, 0.0)).is_some());
        }
        studio.undo();
        assert_eq!(studio.document.as_ref().unwrap().text(), split);
        studio.undo();
        assert_eq!(studio.document.as_ref().unwrap().text(), text);
        assert_eq!((names(&studio).len(), studio.strokes[0].len()), (2, 1));
    }

    #[test]
    fn both_sides_are_cut_and_two_sides_become_one() {
        let (mut studio, camera) = beast("mirror", true);
        cut(&mut studio, &camera);
        let all = names(&studio);
        assert_eq!(
            all,
            ["plate1_left", "plate1_right", "shell_left", "shell_right"]
        );
        studio.undo();
        assert_eq!(names(&studio).len(), 2);

        let shells = ["shell_left", "shell_right"];
        studio.group = shells.map(|name| Part::Plate(name.into())).to_vec();
        assert!(studio.join());
        assert_eq!(names(&studio), ["shell_left"]);
        for x in [-0.09, 0.0, 0.09] {
            assert!(hard(&studio, Vec3::new(x, 0.3, 0.0)).is_some(), "{x}");
        }
    }

    #[test]
    fn plates_that_overlap_become_one_outline() {
        let (mut studio, _) = beast("overlap", false);
        let mut pattern = {
            let plate = studio.plate_named("shell_right").unwrap();
            Pattern::of(&studio.armature, &studio.flesh, plate).unwrap()
        };
        pattern.walk(&studio.flesh, Vec3::new(0.1, 0.05, 0.0));
        let moved = pattern.laid(&studio.armature, &studio.flesh).unwrap();
        let before = studio.body();
        studio.set_plate(&moved);
        studio.keep_plates(before);
        let shells = ["shell_left", "shell_right"];
        studio.group = shells.map(|name| Part::Plate(name.into())).to_vec();
        let spots = [(-0.02, 0.35), (0.05, 0.32), (0.1, 0.2)];
        let is_hard =
            |studio: &Studio| spots.map(|(x, y)| hard(studio, Vec3::new(x, y, 0.0)).is_some());
        assert_eq!(is_hard(&studio), [true; 3]);
        assert!(studio.join());
        assert_eq!(names(&studio), ["shell_left"]);
        assert_eq!(is_hard(&studio), [true; 3]);
    }
}
