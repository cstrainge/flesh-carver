//! Moves joints along one arrow at a time.

use std::f32::consts::FRAC_1_SQRT_2;

use flesh_kernel::{Follow, Vec3};

use super::{
    Studio,
    select::{
        ARROW, FLATTEST, Gizmo, Grip, SHAKE, dot, height_at, length, minus, plus, pull_along,
    },
};
use crate::{OrbitCamera, Tool};

/// How far the knob that sizes is from the joint, in window heights.
const KNOB: f32 = 0.06;
/// How much thicker or thinner one drag makes a joint.
const SIZES: [f32; 2] = [0.1, 10.0];

/// A joint in the hand, by its gizmo.
pub(super) struct JointGrab {
    grip: Grip,
    from: [f32; 2],
    /// Where the joint was, in the world and on the image.
    start: Vec3,
    middle: [f32; 2],
    /// A unit vector, and how many meters a drag goes along it.
    way: Vec3,
    pull: [f32; 2],
    has_moved: bool,
}

impl Studio {
    /// Along the bone that ends at a joint, sideways, and out of its front.
    fn joint_ways(&self, handle: usize) -> [(Grip, Vec3); 3] {
        let bone = self.flesh().part(self.handle_name(handle));
        let bone = bone.filter(|bone| bone.posed.length() > 1e-6);
        let [side, along, out] = match bone {
            Some(bone) => bone.posed.frame(),
            None => [Vec3::X, Vec3::Y, Vec3::Z],
        };
        [(Grip::Along, along), (Grip::Around, side), (Grip::Out, out)]
    }

    /// The gizmo of a joint. It has no ring, because Pose turns joints.
    pub fn joint_gizmo(&self, handle: usize, camera: &OrbitCamera) -> Gizmo {
        let at = self.handles[handle].position;
        let middle = camera.locate(at);
        let long = ARROW * height_at(camera, at);
        let arrows = self.joint_ways(handle).into_iter().map(|(grip, way)| {
            let to = minus(camera.locate(at + way * long), middle);
            // Seen from the end it would only be a dot.
            let to = if length(to) < FLATTEST * ARROW {
                [ARROW * FRAC_1_SQRT_2; 2]
            } else {
                to
            };
            (grip, vec![middle, plus(middle, to)])
        });
        let side = KNOB * FRAC_1_SQRT_2;
        Gizmo {
            middle,
            arrows: arrows.collect(),
            ring: None,
            knob: plus(middle, [side, -side]),
            aim: None,
            dots: Vec::new(),
        }
    }

    pub fn joint_grip_near(
        &self,
        handle: usize,
        camera: &OrbitCamera,
        at: [f32; 2],
        reach: f32,
    ) -> Option<Grip> {
        self.joint_gizmo(handle, camera).grip_near(at, reach)
    }

    /// Takes hold of a joint's gizmo. Returns false if it is not here.
    pub fn joint_grip_press(
        &mut self,
        handle: usize,
        camera: &OrbitCamera,
        at: [f32; 2],
        reach: f32,
    ) -> bool {
        let gizmo = self.joint_gizmo(handle, camera);
        let Some(grip) = gizmo.grip_near(at, reach) else {
            return false;
        };
        let start = self.handles[handle].position;
        let ways = self.joint_ways(handle).into_iter();
        let way = ways
            .zip(&gizmo.arrows)
            .find(|((other, _), _)| *other == grip);
        let (way, pull) = way.map_or((Vec3::ZERO, [0.0; 2]), |((_, way), (_, line))| {
            (way, pull_along(camera, start, line))
        });
        self.take_hold(JointGrab {
            grip,
            from: at,
            start,
            middle: gizmo.middle,
            way,
            pull,
            has_moved: false,
        });
        let joint = self.handles[handle].joint;
        self.grab = Some(self.hold(joint, Tool::Stretch, start, camera.axes()[2]));
        true
    }

    /// Moves or sizes the joint. Returns false if no gizmo of a joint is in hand.
    pub fn joint_grip_drag(&mut self, at: [f32; 2], follow: Follow) -> bool {
        let Some(held) = self.in_hand.get_mut::<JointGrab>() else {
            return false;
        };
        held.has_moved |= length(minus(at, held.from)) > SHAKE;
        let Some(grab) = self.grab.as_mut().filter(|_| held.has_moved) else {
            return true;
        };
        if held.grip == Grip::Size {
            let [now, first] = [at, held.from].map(|at| length(minus(at, held.middle)));
            grab.thicker = 1.0;
            let factor = (now / first.max(1e-3)).clamp(SIZES[0], SIZES[1]);
            self.thicken(factor);
        } else {
            grab.to = held.start + held.way * dot(minus(at, held.from), held.pull);
            grab.follow = follow;
            self.carry_on();
        }
        true
    }

    /// Lets go. Returns false if no gizmo of a joint was in hand.
    pub fn joint_grip_release(&mut self) -> bool {
        let was_held = self.in_hand.take::<JointGrab>().is_some();
        if was_held {
            self.drop_joint();
        }
        was_held
    }

    pub fn joint_grip_in_hand(&self) -> Option<Grip> {
        self.in_hand.get::<JointGrab>().map(|grab| grab.grip)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clawed_arm;

    const REACH: f32 = 0.013;

    #[test]
    fn every_arrow_moves_a_joint_one_way() {
        let arm = clawed_arm();
        let mut studio = Studio::new(arm);
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        camera.distance *= 0.6;
        let joint = studio.armature.find("index.tip").unwrap();
        let handle = studio
            .handles()
            .iter()
            .position(|h| h.joint == joint)
            .unwrap();
        camera.target = studio.handles()[handle].position;
        // From where no arrow points at the eye.
        camera.yaw += 0.6;
        camera.pitch = 0.5;
        let old = studio.handles()[handle].position;
        let gizmo = studio.joint_gizmo(handle, &camera);
        for ((_, way), (grip, line)) in studio.joint_ways(handle).iter().zip(&gizmo.arrows) {
            let tip = line[1];
            assert_eq!(
                studio.joint_grip_near(handle, &camera, tip, REACH),
                Some(*grip)
            );
            assert!(studio.joint_grip_press(handle, &camera, tip, REACH));
            let by = minus(tip, gizmo.middle).map(|side| 0.3 * side);
            assert!(studio.joint_grip_drag(plus(tip, by), Follow::Limb));
            assert!(studio.joint_grip_release());
            let went = studio.handles()[handle].position - old;
            assert!(
                went.length() > 1e-3 && went.dot(*way) > 0.999 * went.length(),
                "{grip:?}"
            );
            studio.undo();
            assert!(studio.handles()[handle].position.distance(old) < 1e-5);
        }
        let thick = studio.thickness(handle);
        assert!(studio.joint_grip_press(handle, &camera, gizmo.knob, REACH));
        let far = plus(gizmo.knob, minus(gizmo.knob, gizmo.middle));
        studio.joint_grip_drag(far, Follow::Limb);
        studio.joint_grip_release();
        assert!((studio.thickness(handle) / thick - 2.0).abs() < 0.01);
        assert!(!studio.joint_grip_release());
    }
}
