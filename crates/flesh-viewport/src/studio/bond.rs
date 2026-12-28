//! Ties the ends of limbs together, so that they move as one.

use std::sync::Arc;

use flesh_kernel::{JointId, Pose, Vec3};

use super::{Change, Part, Studio};

impl Studio {
    /// The two limbs of the two joints that are selected, if their ends can be tied together.
    fn limbs_to_tie(&self) -> Option<[Arc<str>; 2]> {
        let [Part::Joint(a), Part::Joint(b)] = &self.group[..] else {
            return None;
        };
        let limb = |name: &str| -> Option<Arc<str>> { Some(name.split('.').next()?.into()) };
        let limbs = [limb(a)?, limb(b)?];
        self.armature
            .can_bond(&limbs[0], &limbs[1])
            .then_some(limbs)
    }

    /// Whether the ends of the two selected limbs are tied together. `None` if there are not
    /// two that could be.
    pub fn is_tied(&self) -> Option<bool> {
        let [a, b] = self.limbs_to_tie()?;
        Some(self.armature.is_bonded(&a, &b))
    }

    /// Ties the ends of the two selected limbs together, or lets them go. Returns false if
    /// the creature's file inherits that they are.
    pub fn tie(&mut self, ties: bool) -> bool {
        let Some([a, b]) = self.limbs_to_tie() else {
            return true;
        };
        self.drop_joint();
        let before = self.body();
        let twin = self.armature.twin_fuse([&a, &b]).filter(|_| self.mirror);
        let mut is_rounded = false;
        if let Some(document) = &mut self.document {
            if !document.set_bonded(&a, &b, ties) {
                document.cancel();
                return false;
            }
            if let Some([a, b]) = &twin {
                document.also(|document| document.set_bonded(a, b, ties));
            }
            is_rounded = document.release();
        }
        for [a, b] in [Some([a, b]), twin].into_iter().flatten() {
            self.armature.set_bonded(&a, &b, ties);
        }
        let pose = self.armature.closed(&self.pose, None);
        let pose = std::mem::replace(&mut self.pose, pose);
        let strokes = self.strokes.clone();
        self.changes
            .push((self.strokes.len(), Change::Bones(before, pose, strokes)));
        self.undone.clear();
        if is_rounded {
            self.rebuild();
        } else {
            self.repose();
        }
        true
    }

    /// Lines between the ends that are tied together.
    pub fn bonds(&self) -> Vec<[Vec3; 2]> {
        let at = self.armature.joints(&self.pose);
        let place = |limb: &str| {
            let end = self.armature.end_of_limb(limb)?;
            at.iter()
                .find(|(joint, _)| *joint == end)
                .map(|(_, at)| *at)
        };
        let bonds = self.armature.bonds().iter();
        let bonds = bonds.filter_map(|[a, b]| Some([place(a)?, place(b)?]));
        bonds.collect()
    }

    /// Whether a joint is on a limb that is tied to its own twin. Then the other side goes
    /// along anyway, and turning it the other way around would tear at the tie.
    pub(super) fn is_tied_across(&self, joint: JointId) -> bool {
        let bond = self.armature.bond_beyond(joint);
        bond.is_some_and(|[a, b]| flesh_kernel::twin_name(a).as_deref() == Some(&**b))
    }

    /// Brings the other side and everything that is tied along after a joint was moved.
    pub(super) fn pose_along(&mut self, before: &Pose, moved: JointId, turned: bool) {
        if !self.is_tied_across(moved) {
            self.mirror_pose(before);
        }
        let held = turned.then_some(moved);
        self.pose = self.armature.closed(&self.pose, held);
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use flesh_creature::Document;
    use flesh_kernel::Follow;

    use super::*;
    use crate::{OrbitCamera, Tool, TurnGrip};

    const HUG: &str = "\
creature hug {
  anatomy {
    bone body {
      points = [(0, 0, 0), (0, 0.5, 0), (0, 0.7, 0)]
      radius = 0.12
    }
    bone arm_left {
      parent = body.points[1]
      points = [(0.16, 0, 0), (0.3, -0.25, 0.08), (0.2, -0.3, 0.3), (0.05, -0.3, 0.36)]
      radius = 0.05
    }
    bone arm_right {
      parent = body.points[1]
      points = [(-0.16, 0, 0), (-0.3, -0.25, 0.08), (-0.2, -0.3, 0.3), (-0.05, -0.3, 0.36)]
      radius = 0.05
    }
  }
}
";

    fn reopen(path: &Path) -> Studio {
        Studio::open(Document::open(path).unwrap()).unwrap()
    }

    fn place(studio: &Studio, name: &str) -> Vec3 {
        studio.handles()[studio.handle_named(name).unwrap()].position
    }

    fn pull(studio: &mut Studio, camera: &OrbitCamera, name: &str, by: Vec3) {
        let (at, handle) = (place(studio, name), studio.handle_named(name).unwrap());
        let ray = |p: Vec3| (p - camera.eye()).normalize();
        studio.grab(handle, camera, ray(at), Tool::Pose);
        for i in 1..=6 {
            studio.pull(camera.eye(), ray(at + by * i as f32 / 6.0), Follow::Limb);
        }
        studio.drop_joint();
    }

    #[test]
    fn hands_that_are_tied_move_as_one() {
        let folder = std::env::temp_dir().join(format!("flesh-bond-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("hug.flesh");
        std::fs::write(&path, HUG).unwrap();
        let mut studio = reopen(&path);
        studio.set_mirror(true);
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        let pick = |studio: &mut Studio, names: &[&str]| {
            let parts = names.iter().map(|name| Part::Joint((*name).into()));
            studio.group = parts.collect();
        };
        let apart = |studio: &Studio| studio.armature.bonds_apart(&studio.pose);

        // Any joint of the two limbs will do, but not two of the same one.
        pick(&mut studio, &["arm_left.1", "arm_left.3"]);
        assert_eq!(studio.is_tied(), None);
        pick(&mut studio, &["arm_left.2", "arm_right.3"]);
        assert_eq!(studio.is_tied(), Some(false));
        assert!(studio.tie(true));
        assert_eq!(studio.is_tied(), Some(true));
        assert_eq!(studio.bonds().len(), 1);

        // Mirror is on, and still both go to the same side.
        let names = ["arm_left.3", "arm_right.3"];
        let before = names.map(|name| place(&studio, name));
        pull(
            &mut studio,
            &camera,
            "arm_left.3",
            Vec3::new(0.12, 0.1, 0.0),
        );
        let after = names.map(|name| place(&studio, name));
        for (before, after) in before.into_iter().zip(after) {
            let moved = after - before;
            assert!(moved.x > 0.09 && moved.y > 0.07, "{moved}");
        }
        assert!(apart(&studio) < 3e-3, "{}", apart(&studio));

        // So does turning a joint with its handles.
        let shoulder = studio.handle_named("arm_right.0").unwrap();
        (camera.yaw, camera.pitch) = (0.7, 0.3);
        let grips = studio.turn_dial(shoulder, &camera).unwrap().grips;
        let (_, at) = *grips.iter().find(|(g, _)| *g == TurnGrip::Nod).unwrap();
        assert!(studio.turn_press(shoulder, &camera, at, 0.014));
        for i in 1..=5 {
            let at = [at[0] + 0.012 * i as f32, at[1] + 0.012 * i as f32];
            assert!(studio.turn_drag(&camera, at));
            assert!(apart(&studio) < 3e-3, "{}", apart(&studio));
        }
        assert!(studio.turn_release());
        assert!(names.map(|name| place(&studio, name)) != after);

        // And all the way between rest and the pose.
        studio.save().unwrap();
        let mut reopened = reopen(&path);
        assert!(apart(&reopened) < 3e-3 && reopened.is_posed());
        assert_eq!(reopened.bonds().len(), 1);
        for i in 0..40 {
            reopened.play(i as f32 / 39.0, i as f32 * 0.1);
            assert!(apart(&reopened) < 3e-3, "{}", apart(&reopened));
        }

        // Undo takes it all back, and cutting an arm off leaves no tie behind.
        let tied = studio.contents().unwrap();
        for _ in 0..3 {
            studio.undo();
        }
        assert!(studio.bonds().is_empty() && !studio.is_posed());
        assert_eq!(studio.contents().unwrap()[0], HUG);
        for _ in 0..3 {
            studio.redo();
        }
        assert_eq!(studio.contents().unwrap(), tied);
        assert!(studio.delete(studio.handle_named("arm_left.0").unwrap()));
        assert!(!studio.contents().unwrap()[0].contains("bond"));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
