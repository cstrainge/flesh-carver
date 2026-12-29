//! Pulling at one segment of a bone that is divided, like a vertebra. It stays one bone: what
//! one segment gets, the ones around it give.

use std::sync::Arc;

use flesh_kernel::{JointId, Vec3, resized};

use super::{
    Studio,
    select::{SHAKE, dot, length, minus},
};
use crate::{OrbitCamera, Tool};

/// The shortest that a segment gets in one drag, for how long it was.
const LEAST: f32 = 0.25;

/// A segment in the hand.
pub(super) struct SegmentGrab {
    /// A joint of its limb, and the limb across that gets the same.
    joint: JointId,
    which: usize,
    lengths: Vec<f32>,
    from: [f32; 2],
    /// Where a drag makes it longer on the image, and how far for once its length.
    way: [f32; 2],
    has_moved: bool,
}

/// The limb that a segment is on, and which one it is there.
fn place(name: &str) -> Option<(&str, usize)> {
    let (limb, which) = name.split_once('/')?;
    Some((limb, which.parse().ok()?))
}

impl Studio {
    /// The segment of a divided bone that is seen along a ray, by its name.
    pub fn segment_under(&self, eye: Vec3, ray: Vec3) -> Option<Arc<str>> {
        if !self.is_in_bones() {
            return None;
        }
        let mut parts = self.flesh.parts().iter();
        // Nothing to look for most of the time.
        parts.find(|part| part.name.contains('/'))?;
        let hit = self.seen().raycast(eye, ray)?;
        if self.flesh.is_hard_at(hit) {
            return None;
        }
        let parts = self.flesh.parts().iter();
        let away = parts.map(|part| (&part.name, part.posed.distance(hit).value));
        let (nearest, _) = away.min_by(|a, b| a.1.total_cmp(&b.1))?;
        nearest.contains('/').then(|| nearest.clone())
    }

    /// The middle line of a segment, to show which it is.
    pub fn segment_line(&self, name: &str) -> Vec<Vec3> {
        let Some((limb, which)) = place(name) else {
            return Vec::new();
        };
        let ends = self.armature.segment_ends(limb, &self.pose);
        ends.get(which).map_or_else(Vec::new, |ends| ends.to_vec())
    }

    /// Takes hold of the segment along a ray. A drag along the bone moves the end of it that
    /// is nearer to where it was taken. Returns false if there is none.
    pub fn segment_press(&mut self, camera: &OrbitCamera, ray: Vec3, at: [f32; 2]) -> bool {
        let Some(name) = self.segment_under(camera.eye(), ray) else {
            return false;
        };
        let (Some((limb, which)), [start, end]) = (place(&name), &self.segment_line(&name)[..])
        else {
            return false;
        };
        let Some(joint) = self.armature.find(&format!("{limb}.0")) else {
            return false;
        };
        let lengths = self.armature.segments(limb).to_vec();
        let ends = [*start, *end].map(|end| camera.locate(end));
        let along = minus(ends[1], ends[0]);
        // One that points at the eye goes by its thickness instead, so that it can't fly off.
        let long = length(along).max(0.01);
        let middle = [0, 1].map(|i| 0.5 * (ends[0][i] + ends[1][i]));
        let is_end = dot(minus(at, middle), along) >= 0.0;
        // Each end goes half of the way, unless there is nothing beyond it.
        let is_outer = which == 0 || which + 1 == lengths.len();
        let rate = if is_outer { 1.0 } else { 2.0 } * if is_end { 1.0 } else { -1.0 };
        let way = along.map(|side| rate * side / (long * long));
        self.take_hold(SegmentGrab {
            joint,
            which,
            lengths,
            from: at,
            way,
            has_moved: false,
        });
        true
    }

    /// Makes the segment in the hand longer or shorter. Returns false if none is.
    pub fn segment_drag(&mut self, at: [f32; 2]) -> bool {
        let Some(mut grab) = self.in_hand.take::<SegmentGrab>() else {
            return false;
        };
        let by = minus(at, grab.from);
        grab.has_moved |= length(by) > SHAKE;
        if grab.has_moved {
            let to = (1.0 + dot(by, grab.way)).max(LEAST);
            let lengths = resized(&grab.lengths, grab.which, to, LEAST);
            self.set_lengths(grab.joint, &lengths);
        }
        self.take_hold(grab);
        true
    }

    /// Lets go of the segment. Returns false if none was in the hand.
    pub fn segment_release(&mut self) -> bool {
        if self.in_hand.take::<SegmentGrab>().is_none() {
            return false;
        }
        self.drop_joint();
        true
    }

    /// Divides the bone of a limb, and of the one across from it with the mirror on, by how
    /// long the segments are next to each other. Returns false if the creature's file keeps it
    /// from changing. Finish with [`drop_joint`](Self::drop_joint).
    pub(super) fn set_lengths(&mut self, joint: JointId, lengths: &[f32]) -> bool {
        if self.grab.is_none() {
            let at = self.armature.joint_at_rest(joint).position;
            self.grab = Some(self.hold(joint, Tool::Stretch, at, Vec3::Z));
        }
        let name = self.armature.name(joint).to_owned();
        let twin = self.other(&name);
        if let Some(document) = &mut self.document {
            if !document.set_segments(&name, lengths) {
                return false;
            }
            if let Some(twin) = &twin {
                document.also(|document| document.set_segments(twin, lengths));
            }
            let Some(armature) = document.build().armature else {
                return false;
            };
            self.armature = armature;
        } else {
            for joint in [Some(name.as_str()), twin.as_deref()].into_iter().flatten() {
                let limb = joint.split('.').next().unwrap_or(joint);
                self.armature.set_segments(limb, lengths);
            }
        }
        if let Some(grab) = &mut self.grab {
            grab.moved = true;
        }
        self.repose();
        true
    }
}

#[cfg(test)]
mod tests {
    use flesh_creature::{Clay, Document};

    use flesh_kernel::segment_name;

    use super::*;
    use crate::Anatomy;

    #[test]
    fn a_bigger_segment_takes_from_the_ones_around_it() {
        let name = format!("flesh-segments-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("spine.flesh");
        let mut studio = Studio::open(Document::create_from(&path, Clay::Torso).unwrap()).unwrap();
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        studio.set_depth(Anatomy::Bones);
        let joint = studio.handles()[0].joint;
        assert!(studio.set_lengths(joint, &[1.0; 20]));
        studio.drop_joint();
        let limb = studio
            .armature
            .name(joint)
            .split('.')
            .next()
            .unwrap()
            .to_owned();
        let all = |studio: &Studio| studio.armature.segments(&limb).to_vec();
        let share = |all: &[f32], i: usize| all[i] / all.iter().sum::<f32>();
        let before = all(&studio);
        let line = studio.segment_line(&segment_name(&limb, 3));
        let at = camera.locate(line[0].lerp(line[1], 0.6));
        let end = camera.locate(line[0].lerp(line[1], 1.0));
        let ray = camera.ray(at[0], at[1]);
        let seen = studio.segment_under(camera.eye(), ray);
        assert_eq!(
            seen,
            Some(segment_name(&limb, 3)),
            "{line:?} {:?}",
            studio.flesh().raycast(camera.eye(), ray)
        );
        assert!(studio.segment_press(&camera, ray, at), "it is seen");
        assert!(studio.segment_drag(end));
        assert!(studio.segment_release());
        let after = all(&studio);
        // The end that was held went about as far as the hand.
        assert!((share(&after, 3) * 20.0 - 1.8).abs() < 0.3, "{after:?}");
        assert!(after[2] < after[1] && after[4] < after[5], "{after:?}");
        studio.undo();
        assert_eq!(all(&studio), before);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
