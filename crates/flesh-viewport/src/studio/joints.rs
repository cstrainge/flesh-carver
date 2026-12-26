//! Taking joints out of the middle of limbs, and putting new ones in.

use flesh_creature::{Document, Renumbered, SaveError};
use flesh_kernel::{Armature, Field, Pose, Scar};

use super::{Body, Studio, own_points};

impl Studio {
    /// Takes a joint out and lets the limb close up. At the end of a limb that makes it
    /// shorter, and at the start all of the limb goes. Returns false if the joint has to
    /// stay.
    pub fn dissolve(&mut self, handle: usize) -> Result<bool, SaveError> {
        let name = self.handle_name(handle).to_owned();
        match self.renumber(&name, |document, joint| document.dissolve(joint)) {
            Some(saved) => saved.map(|()| true),
            None if self.is_end(handle) => self.delete(handle),
            None => Ok(false),
        }
    }

    /// Whether a joint is the first or the last of its limb.
    fn is_end(&self, handle: usize) -> bool {
        let name = self.handle_name(handle);
        let Some((limb, point)) = name.rsplit_once('.') else {
            return self.armature.is_tip(self.handles[handle].joint);
        };
        let point = point.parse::<usize>().unwrap_or_default();
        point == 0
            || self
                .handle_named(&format!("{limb}.{}", point + 1))
                .is_none()
    }

    /// Changes how many joints a limb has, on both sides if the mirror is on. The pose
    /// and the scars stay with the joints that they were on.
    fn renumber(
        &mut self,
        joint: &str,
        edit: impl Fn(&mut Document, &str) -> Option<Renumbered>,
    ) -> Option<Result<(), SaveError>> {
        if self.grab.is_some() {
            return None;
        }
        let before = self.body();
        let twin = self.other(joint);
        let document = self.document.as_mut()?;
        let mut changes = vec![edit(document, joint)?];
        if let Some(twin) = twin {
            changes.extend(document.also(|document| edit(document, &twin)));
        }
        let built = document.build();
        let points = own_points(&built);
        let Some(armature) = built.armature else {
            document.cancel();
            return None;
        };
        let saved = document.release();
        let pose = carried(&self.pose, [&before.armature, &armature], &changes);
        let pose = std::mem::replace(&mut self.pose, pose);
        let strokes = self.strokes.clone();
        if let (Ok(old), Ok(new)) = (before.armature.compile(), armature.compile()) {
            for scar in self.strokes.iter_mut().flatten() {
                relay(scar, [&old, &new], &changes);
            }
        }
        self.remember_bones(before, pose, strokes);
        self.set_body(Body {
            armature,
            points,
            joints: Default::default(),
        });
        self.repose();
        Some(saved.and(self.save_carving()))
    }
}

/// The same pose, with new names for the joints. What is beyond a joint that is gone
/// stays turned the way it was.
fn carried(pose: &Pose, [from, to]: [&Armature; 2], changes: &[Renumbered]) -> Pose {
    let rename = |name: &str| {
        let change = changes.iter().find(|change| change.is_on(name));
        change.map_or(Some(name.to_owned()), |change| change.name(name))
    };
    let mut carried = pose.carried_over(from, to, rename);
    for change in changes {
        // The joint after the one that is gone has its name now.
        let gone = from.find(&change.joint());
        if let (true, Some(gone), Some(next)) = (change.is_gone(), gone, to.find(&change.joint())) {
            let turn = pose.rotation(gone) * carried.rotation(next);
            carried.bend(next, turn);
        }
    }
    carried
}

/// Lays a scar on a changed limb onto its new bones, where it was at rest.
fn relay(scar: &mut Scar, [old, new]: [&Field; 2], changes: &[Renumbered]) {
    let mut anchors = scar.points().iter().flatten();
    if !anchors.any(|anchor| changes.iter().any(|change| change.is_on(&anchor.bone))) {
        return;
    }
    let mut moved = Scar::new(scar.width());
    for point in scar.strand(old).points() {
        moved.push(new, point.position);
    }
    *scar = moved;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OrbitCamera;
    use flesh_kernel::{Quat, Vec3};

    const ARMS: &str = "creature arms {
    anatomy {
        bone body {
            points = [(0, 0, 0), (0, 0.4, 0)]
            radius = 0.1
        }
        bone arm_right {
            parent = body.points[0.5]
            points = [(0.1, 0, 0), (0.3, 0, 0), (0.4, 0, 0), (0.6, 0, 0)]
            radius = 0.05
        }
        bone arm_left {
            parent = body.points[0.5]
            points = [(-0.1, 0, 0), (-0.3, 0, 0), (-0.4, 0, 0), (-0.6, 0, 0)]
            radius = 0.05
        }
    }
}";

    #[test]
    fn a_joint_goes_from_both_arms_and_the_rest_stays() {
        let folder = std::env::temp_dir().join(format!("flesh-joints-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("arms.flesh");
        std::fs::write(&path, ARMS).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        studio.set_mirror(true).unwrap();
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        // Along the arm, over the joints that go and stay.
        let ray = |i: usize| {
            let [x, y] = camera.locate(Vec3::new(0.25 + 0.002 * i as f32, 0.2, 0.05));
            camera.ray(x, y)
        };
        assert!(studio.press(camera.eye(), ray(0)));
        (1..130).for_each(|i| studio.drag(camera.eye(), ray(i)));
        studio.release().unwrap();
        let turn = Quat::from_rotation_z(0.3);
        let wrist = studio.armature.find("arm_right.2").unwrap();
        studio.pose.bend(wrist, turn);
        studio.repose();
        let line = |studio: &Studio| studio.scars().points().len();
        let before = line(&studio);

        let handle = studio.handle_named("arm_right.2").unwrap();
        assert!(studio.dissolve(handle).unwrap());
        assert_eq!(studio.handles().len(), 8);
        // The rest of the arm is still turned as it was.
        let hand = studio.armature.find("arm_right.2").unwrap();
        assert!(studio.pose.rotation(hand).angle_between(turn) < 1e-3);
        assert!(line(&studio) + 12 > before, "{} of {before}", line(&studio));
        studio.undo().unwrap();
        assert_eq!((studio.handles().len(), line(&studio)), (10, before));
        studio.redo().unwrap();
        assert_eq!(studio.handles().len(), 8);

        // The end only makes it shorter, and the start takes all of it.
        let handle = studio.handle_named("arm_left.2").unwrap();
        assert!(studio.dissolve(handle).unwrap());
        assert_eq!(studio.handles().len(), 6);
        let handle = studio.handle_named("arm_left.0").unwrap();
        assert!(studio.dissolve(handle).unwrap());
        assert_eq!(studio.handles().len(), 2);
        let handle = studio.handle_named("body.0").unwrap();
        assert!(!studio.dissolve(handle).unwrap());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
