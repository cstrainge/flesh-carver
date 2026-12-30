//! Taking joints out of the middle of limbs, and putting new ones in.

use flesh_creature::{Document, Renumbered};
use flesh_kernel::{Armature, Field, Pose, Quat, Scar, Stance, Vec3};

use super::{Body, Studio, own_points};
use crate::OrbitCamera;

impl Studio {
    /// Takes a joint out and lets the limb close up. At the end of a limb that makes it
    /// shorter, and at the start all of the limb goes. Returns false if the joint has to
    /// stay.
    pub fn dissolve(&mut self, handle: usize) -> bool {
        let name = self.handle_name(handle).to_owned();
        self.renumber(&name, |document, joint| document.dissolve(joint))
            || (self.is_end(handle) && self.delete(handle))
    }

    /// The places for a new joint on the limb of a joint, halfway along its bones, each
    /// with the joint that the bone ends at. `reach` is how big a dot is on the image.
    /// Bones with no room for one are left out.
    pub fn joint_places(
        &self,
        handle: usize,
        camera: &OrbitCamera,
        reach: f32,
    ) -> Vec<(usize, Vec3)> {
        let limb = self.handle_name(handle).rsplit_once('.');
        let Some((limb, _)) = limb.filter(|_| self.document.is_some()) else {
            return Vec::new();
        };
        let point = |i: usize| self.handle_named(&format!("{limb}.{i}"));
        let bones = (1..).map_while(|i| Some([point(i - 1)?, point(i)?]));
        let places = bones.filter_map(|[from, to]| {
            let ends = [from, to].map(|end| self.handles[end].position);
            let [a, b] = ends.map(|end| camera.locate(end));
            let long = (a[0] - b[0]).hypot(a[1] - b[1]);
            (long > 4.0 * reach).then(|| {
                (
                    to,
                    self.middle_of_bone(to).unwrap_or(ends[0].midpoint(ends[1])),
                )
            })
        });
        places.collect()
    }

    /// The middle of the bone that ends at a handle, on its curve.
    fn middle_of_bone(&self, end: usize) -> Option<Vec3> {
        let joint = self.handles[end].joint;
        let bone = self.armature.bent_bones(&[joint], &self.pose);
        Some(bone[0]?.middle)
    }

    /// The bone, by the joint it ends at, whose place for a new joint is at a point of
    /// the image.
    pub fn joint_place_near(
        &self,
        handle: usize,
        camera: &OrbitCamera,
        at: [f32; 2],
        reach: f32,
    ) -> Option<usize> {
        let mut places = self.joint_places(handle, camera, reach).into_iter();
        let place = places.find(|(_, place)| {
            let [x, y] = camera.locate(*place);
            (x - at[0]).hypot(y - at[1]) < reach
        });
        place.map(|(end, _)| end)
    }

    /// Puts a joint in the middle of the bone that ends at a joint. The limb keeps its
    /// shape. Returns the new one, or `None` if the creature's file cannot do that.
    pub fn split(&mut self, handle: usize) -> Option<usize> {
        let name = self.handle_name(handle).to_owned();
        let is_split = self.renumber(&name, |document, joint| document.split(joint, 0.5));
        // It has the place of the old one now, and so the name.
        is_split.then(|| self.handle_named(&name)).flatten()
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
    /// and the scars stay with the joints that they were on. Returns whether it changed.
    fn renumber(
        &mut self,
        joint: &str,
        edit: impl Fn(&mut Document, &str) -> Option<Renumbered>,
    ) -> bool {
        if self.grab.is_some() {
            return false;
        }
        let before = self.body();
        let twin = self.other(joint);
        let Some(document) = &mut self.document else {
            return false;
        };
        let Some(change) = edit(document, joint) else {
            return false;
        };
        let mut changes = vec![change];
        if let Some(twin) = twin {
            changes.extend(document.also(|document| edit(document, &twin)));
        }
        let built = document.build();
        let points = own_points(&built);
        let Some(armature) = built.armature else {
            document.cancel();
            return false;
        };
        let is_rounded = document.release();
        let pose = carried(&self.pose, [&before.armature, &armature], &changes);
        let pose = std::mem::replace(&mut self.pose, pose);
        let strokes = self.strokes.clone();
        if let (Ok(old), Ok(new)) = (before.armature.compile(), armature.compile()) {
            let still = Pose::default();
            let bones = [
                before.armature.compile_bones(&still, &old),
                armature.compile_bones(&still, &new),
            ];
            for stroke in &mut self.strokes {
                let scars = stroke.iter().flat_map(|scar| {
                    let [old, new] = match scar.is_in_bone() {
                        true => [&bones[0], &bones[1]],
                        false => [&old, &new],
                    };
                    relaid(scar, [old, new], &changes)
                });
                *stroke = scars.collect();
            }
        }
        self.remember_bones(before, pose, strokes);
        self.fit_moves(|stance| follow(stance, &changes));
        self.set_body(Body { armature, points });
        if is_rounded {
            self.rebuild();
        } else {
            self.repose();
        }
        true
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

/// The same for a pose in one of the creature's moves.
fn follow(stance: &mut Stance, changes: &[Renumbered]) {
    let gone = changes.iter().filter(|change| change.is_gone());
    let gone: Vec<(String, Quat)> = gone
        .filter_map(|change| {
            let mut turns = stance.turns.iter();
            turns.find(|(name, _)| *name == change.joint()).cloned()
        })
        .collect();
    stance.rename(|name| {
        let change = changes.iter().find(|change| change.is_on(name));
        change.map_or(Some(name.to_owned()), |change| change.name(name))
    });
    for (name, turn) in gone {
        match stance.turns.iter_mut().find(|(next, _)| *next == name) {
            Some((_, own)) => *own = turn * *own,
            None => stance.turns.push((name, turn)),
        }
    }
}

/// A scar or some sculpting on a changed limb, on its new bones where it was at rest.
fn relaid(scar: &Scar, [old, new]: [&Field; 2], changes: &[Renumbered]) -> Vec<Scar> {
    let mut anchors = scar.points().iter().flatten();
    if !anchors.any(|anchor| changes.iter().any(|change| change.is_on(&anchor.bone))) {
        return vec![scar.clone()];
    }
    if scar.brush().is_some() {
        return scar.moved_over(old, new);
    }
    let mut moved = Scar::new(scar.width());
    for point in scar.strand(old).points() {
        moved.push(new, point.position);
    }
    vec![moved]
}

#[cfg(test)]
mod tests {
    use super::*;
    use flesh_kernel::Quat;

    const ARMS: &str = "creature arms {
    anatomy {
        bone body {
            points = [(0, 0, 0), (0, 0.4, 0)]
            radius = 0.1
        }
        bone arm_left {
            parent = body.points[0.5]
            points = [(0.1, 0, 0), (0.3, 0, 0), (0.4, 0, 0), (0.6, 0, 0)]
            radius = 0.05
        }
        bone arm_right {
            parent = body.points[0.5]
            points = [(-0.1, 0, 0), (-0.3, 0, 0), (-0.4, 0, 0), (-0.6, 0, 0)]
            radius = 0.05
        }
    }
}";

    #[test]
    fn a_new_joint_changes_nothing_until_it_is_moved() {
        let folder = std::env::temp_dir().join(format!("flesh-split-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("arms.flesh");
        std::fs::write(&path, ARMS).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        studio.set_mirror(true);
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        let turn = Quat::from_rotation_z(0.4);
        let elbow = studio.armature.find("arm_left.1").unwrap();
        studio.pose.bend(elbow, turn);
        studio.repose();
        let place = |studio: &Studio, name: &str| {
            studio.handles()[studio.handle_named(name).unwrap()].position
        };
        let old = ["arm_left.2", "arm_left.3", "arm_right.3"].map(|name| place(&studio, name));

        let any = studio.handle_named("arm_left.0").unwrap();
        let places = studio.joint_places(any, &camera, 0.01);
        assert_eq!(places.len(), 3);
        let (end, middle) = places[2];
        let at = camera.locate(middle);
        assert_eq!(studio.joint_place_near(any, &camera, at, 0.01), Some(end));
        let new = studio.split(end).unwrap();
        assert_eq!(studio.handles().len(), 12);
        assert!(studio.handles()[new].position.distance(middle) < 1e-3);
        for (name, old) in ["arm_left.2", "arm_left.4", "arm_right.4"].iter().zip(old) {
            assert!(place(&studio, name).distance(old) < 1e-3, "{name}");
        }
        studio.undo();
        assert_eq!(studio.handles().len(), 10);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_joint_goes_from_both_arms_and_the_rest_stays() {
        let folder = std::env::temp_dir().join(format!("flesh-joints-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("arms.flesh");
        std::fs::write(&path, ARMS).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        studio.set_mirror(true);
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        // Along the arm, over the joints that go and stay.
        let ray = |i: usize| {
            let [x, y] = camera.locate(Vec3::new(0.25 + 0.002 * i as f32, 0.2, 0.05));
            camera.ray(x, y)
        };
        assert!(studio.press(camera.eye(), ray(0)));
        (1..130).for_each(|i| studio.drag(camera.eye(), ray(i)));
        studio.release();
        let turn = Quat::from_rotation_z(0.3);
        let wrist = studio.armature.find("arm_left.2").unwrap();
        studio.pose.bend(wrist, turn);
        studio.repose();
        let line = |studio: &Studio| studio.scars().points().len();
        let before = line(&studio);

        let handle = studio.handle_named("arm_left.2").unwrap();
        assert!(studio.dissolve(handle));
        assert_eq!(studio.handles().len(), 8);
        // The rest of the arm is still turned as it was.
        let hand = studio.armature.find("arm_left.2").unwrap();
        assert!(studio.pose.rotation(hand).angle_between(turn) < 1e-3);
        assert!(line(&studio) + 12 > before, "{} of {before}", line(&studio));
        studio.undo();
        assert_eq!((studio.handles().len(), line(&studio)), (10, before));
        studio.redo();
        assert_eq!(studio.handles().len(), 8);

        // The end only makes it shorter, and the start takes all of it.
        let handle = studio.handle_named("arm_right.2").unwrap();
        assert!(studio.dissolve(handle));
        assert_eq!(studio.handles().len(), 6);
        let handle = studio.handle_named("arm_right.0").unwrap();
        assert!(studio.dissolve(handle));
        assert_eq!(studio.handles().len(), 2);
        let handle = studio.handle_named("body.0").unwrap();
        assert!(!studio.dissolve(handle));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
