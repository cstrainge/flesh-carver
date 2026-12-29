//! The gizmo of a limb that is solid all along: a claw, a horn, a tooth, a blade.
//!
//! It is one rigid thing that sits in the flesh. Each handle does one thing to all of it, so
//! that nobody has to take hold of its joints: the middle moves it over the skin, the arrow
//! slides it in and out along its own length, the ring turns it in its socket, and there is a
//! dot each for where its tip is, how thick it is and how far it hooks.

use std::sync::Arc;

use flesh_kernel::{Form, JointId, Vec3};

use super::{
    Studio,
    select::{ARROW, Gizmo, Grip, SHAKE, dot, height_at, length, minus, plus},
    whole_limb::LimbRoot,
};
use crate::OrbitCamera;

/// How big the ring is, in window heights.
const RING: f32 = 0.085;
/// The dots stay this far from the middle, also on a small one: that for how it hooks, that
/// for how thick it is, and the one for the tip, which is outside of the ring.
const HOOK_ROOM: f32 = 0.045;
const THICK_ROOM: f32 = 0.05;
const TIP_ROOM: f32 = 0.125;
/// How far along it the dot for the thickness is.
const THICK_AT: f32 = 0.3;
/// The thickest root, for its length. Any thicker is a lump.
const STOUT: f32 = 0.5;
/// How much thicker or thinner one drag makes it.
const SIZES: [f32; 2] = [0.1, 10.0];
/// The least that a hook bends, which keeps which way it is turned.
const LEAST_HOOK: f32 = 0.01;

/// A solid limb in the hand, by one of its dots.
pub(super) struct SolidGrab {
    first: JointId,
    from: [f32; 2],
    has_moved: bool,
    work: SolidWork,
}

enum SolidWork {
    Thick {
        /// Where its middle line is on the image, and which way is across it.
        middle: [f32; 2],
        across: [f32; 2],
        /// How thick it was, as its dial says, and at most now.
        thick: f32,
        most: f32,
    },
    Hook {
        form: Form,
        /// How far a drag goes in the resting body, for how far a hook of 1 bends it.
        axes: [Vec3; 2],
        /// Its own length, at rest.
        axis: Vec3,
    },
}

impl Studio {
    /// Whether all of a limb is solid, by its first joint.
    pub fn is_solid_limb(&self, first: JointId) -> bool {
        self.armature.solid_root(first) == Some(first)
    }

    /// The first and the last joint at rest, if all of the limb is solid.
    pub(super) fn solid_ends(&self, first: JointId) -> Option<[Vec3; 2]> {
        let line = self.limb_line(first);
        let tip = line.last().filter(|_| self.is_solid_limb(first))?.0;
        Some([first, tip].map(|joint| self.armature.joint_at_rest(joint).position))
    }

    /// The solid limb that a joint is on, if all of that is solid and can be moved.
    pub fn solid_limb(&self, handle: usize) -> Option<JointId> {
        self.whole_limb(handle)
            .filter(|first| self.is_solid_limb(*first))
    }

    /// Lets the joints of this solid limb show and be grabbed, by any of its joints. All
    /// others go as one piece.
    pub fn open_solid(&mut self, handle: Option<usize>) {
        let first = handle.and_then(|handle| self.solid_limb(handle));
        self.open_solid = first.map(|first| self.armature.name(first).into());
    }

    /// Whether a joint neither shows nor can be grabbed, because its limb goes as one piece.
    pub fn is_tucked(&self, handle: usize) -> bool {
        self.solid_limb(handle).is_some_and(|first| {
            let name = self.armature.name(first);
            self.open_solid.as_ref().is_none_or(|open| **open != *name)
        })
    }

    /// A handle that is on a limb, by its first joint.
    fn handle_on(&self, first: JointId) -> Option<usize> {
        let limb = self.limb_line(first);
        let is_on = |joint| limb.iter().any(|(other, _)| *other == joint);
        self.handles.iter().position(|handle| is_on(handle.joint))
    }

    /// The gizmo, if all of the limb is solid.
    pub(super) fn solid_gizmo(
        &self,
        first: JointId,
        root: &LimbRoot,
        camera: &OrbitCamera,
    ) -> Option<Gizmo> {
        if !self.is_solid_limb(first) {
            return None;
        }
        let line = self.limb_line(first);
        let (start, tip) = (line.first()?.1, line.last()?.1);
        let form = self.armature.bone(first)?.form;
        let long = start.distance(tip);
        let bend = root.turn
            * form
                .hook
                .reject_from_normalized(root.turn.inverse() * root.aim);
        let bent = 0.5 * (start + tip) - bend * Form::HOOKED * long;
        let middle = camera.locate(root.middle);
        let on_image = |p: Vec3| minus(camera.locate(p), middle);
        // Which way it goes on the image. One that points at the eye goes up.
        let way = on_image(tip);
        let far = length(way);
        let way = match far > 0.01 {
            true => way.map(|side| side / far),
            false => [0.0, 1.0],
        };
        let across = [way[1], -way[0]];
        let on_way = |along: f32| way.map(|side| side * along);
        let away = |p: [f32; 2], least: f32| {
            let short = least - dot(p, way);
            plus(p, on_way(short.max(0.0)))
        };
        let tip_dot = away(on_image(tip), TIP_ROOM);
        let hook_dot = away(on_image(bent), HOOK_ROOM);
        let thick = self.armature.joint_at_rest(first).radius / height_at(camera, start);
        // Across from the one for the hook.
        let is_there = dot(hook_dot, across) > 0.0;
        let side = (1.3 * thick).max(THICK_ROOM) * if is_there { -1.0 } else { 1.0 };
        let thick_dot = plus(
            on_way(THICK_AT * dot(tip_dot, way)),
            across.map(|part| part * side),
        );
        // Out of the body is on beyond the tip, and in is back through the root.
        let arrow = on_way(-ARROW * 1.5);
        let knob = plus(on_way(-0.5 * RING), across.map(|part| -0.87 * RING * part));
        let place = |p: [f32; 2]| plus(middle, p);
        Some(Gizmo {
            middle,
            arrows: vec![(Grip::Out, vec![middle, place(arrow)])],
            ring: Some(RING),
            knob: place(knob),
            aim: Some(place(tip_dot)),
            dots: vec![
                (Grip::Hook, place(hook_dot)),
                (Grip::Thick, place(thick_dot)),
            ],
        })
    }

    /// Takes hold of a solid limb by one of its dots.
    pub(super) fn solid_press(
        &mut self,
        first: JointId,
        grip: Grip,
        camera: &OrbitCamera,
        at: [f32; 2],
    ) -> bool {
        let (Some(ends), Some(root)) = (self.solid_ends(first), self.limb_root(first)) else {
            return false;
        };
        let axis = ends[1] - ends[0];
        let work = if grip == Grip::Thick {
            let Some(gizmo) = self.limb_gizmo(first, camera) else {
                return false;
            };
            let way = gizmo.aim.map_or([0.0, 1.0], |aim| minus(aim, gizmo.middle));
            let far = length(way).max(1e-6);
            let joints = self.limb_line(first);
            let radii = joints
                .iter()
                .map(|(joint, _)| self.armature.joint_at_rest(*joint).radius);
            let thickest = radii.fold(0.0, f32::max).max(1e-6);
            let held = self.hold_limb(first, at).and_then(|grab| grab.seat);
            let held = held.map_or(1.0, |seat| seat.most());
            SolidWork::Thick {
                middle: gizmo.middle,
                across: {
                    let across = [way[1] / far, -way[0] / far];
                    let is_there = dot(minus(at, gizmo.middle), across) >= 0.0;
                    across.map(|side| if is_there { side } else { -side })
                },
                thick: self.whole_limb_dials(first)[1].value,
                most: (STOUT * axis.length() / thickest)
                    .clamp(1.0, SIZES[1])
                    .min(held),
            }
        } else {
            let Some((_, form)) = self.handle_on(first).and_then(|handle| self.solid(handle))
            else {
                return false;
            };
            let [right, up, _] = camera.axes();
            let rate = height_at(camera, root.middle) / (Form::HOOKED * axis.length()).max(1e-6);
            SolidWork::Hook {
                form,
                axes: [right, up].map(|way| root.turn.inverse() * way * rate),
                axis: axis.normalize_or(Vec3::Y),
            }
        };
        self.take_hold(SolidGrab {
            first,
            from: at,
            has_moved: false,
            work,
        });
        true
    }

    /// Takes hold of a solid limb anywhere, to move it over the skin.
    pub fn solid_move_press(&mut self, first: JointId, camera: &OrbitCamera, at: [f32; 2]) -> bool {
        self.limb_grip = Some(Grip::Middle);
        self.limb_press_at(first, camera, at)
    }

    /// Takes hold of a solid limb by one of its joints: the first one moves it, and the others
    /// are its tip.
    pub fn solid_stretch_press(
        &mut self,
        first: JointId,
        handle: usize,
        camera: &OrbitCamera,
        at: [f32; 2],
    ) -> bool {
        if self.handles[handle].joint == first {
            return self.solid_move_press(first, camera, at);
        }
        self.limb_grip = Some(Grip::Aim);
        self.limb_grip_take(first, Grip::Aim, camera, at)
    }

    /// Does what a dot is held for. Returns false if none is.
    pub(super) fn solid_drag(&mut self, _camera: &OrbitCamera, at: [f32; 2]) -> bool {
        let Some(mut grab) = self.in_hand.take::<SolidGrab>() else {
            return false;
        };
        let by = minus(at, grab.from);
        grab.has_moved |= length(by) > SHAKE;
        if grab.has_moved {
            match &grab.work {
                SolidWork::Thick {
                    middle,
                    across,
                    thick,
                    most,
                } => {
                    let [now, old] = [at, grab.from].map(|p| dot(minus(p, *middle), *across));
                    let factor = (now / old.max(1e-3)).clamp(SIZES[0], *most);
                    self.set_whole_limb_dial(grab.first, 1, thick * factor);
                }
                SolidWork::Hook {
                    form,
                    axes: [right, up],
                    axis,
                } => {
                    let bent = form.hook - (*right * by[0] + *up * by[1]);
                    let bent = bent.reject_from_normalized(*axis);
                    let old = form.hook.reject_from_normalized(*axis).normalize_or_zero();
                    let way = bent.normalize_or(old);
                    let form = Form {
                        hook: way * bent.length().clamp(LEAST_HOOK, 1.0),
                        ..*form
                    };
                    if let Some(handle) = self.handle_on(grab.first)
                        && let Some((solid, _)) = self.solid(handle)
                    {
                        self.set_solid(handle, solid, form);
                    }
                }
            }
        }
        self.take_hold(grab);
        true
    }
}

/// The solid limb whose joints show.
pub(super) type OpenSolid = Option<Arc<str>>;

#[cfg(test)]
mod tests {
    use super::super::beating::Dice;
    use super::*;
    use crate::Tool;
    use flesh_creature::Document;
    use std::f32::consts::FRAC_PI_2;

    /// A finger with a claw on top of its last joint.
    const FINGER: &str = "creature beast {
  anatomy {
    bone finger {
      points = [(0.1, 1, 0), (0.1, 1, 0.05), (0.1, 1, 0.09)]
      radius = [0.012, 0.011, 0.01]
    }
    bone claw {
      parent = finger.points[2]
      points = [(0, 0.003, 0.002), (0, 0.01, 0.05)]
      radius = [0.008, 0.005]
      turns = lock
      solid = 1
      sharp = 0.97
      hook = (0, -0.5, 0.05)
      bulge = 0.5
      ridges = 0.2
    }
  }
}
";
    const GRIPS: [Grip; 7] = [
        Grip::Middle,
        Grip::Out,
        Grip::Turn,
        Grip::Aim,
        Grip::Thick,
        Grip::Hook,
        Grip::Size,
    ];

    fn finger(name: &str) -> (Studio, JointId, std::path::PathBuf) {
        let folder = std::env::temp_dir().join(format!("flesh-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("beast.flesh");
        std::fs::write(&path, FINGER).unwrap();
        let studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        let first = studio.armature.find("claw.0").unwrap();
        (studio, first, folder)
    }

    fn text(studio: &Studio) -> String {
        studio.document.as_ref().unwrap().text()
    }

    fn pull(studio: &mut Studio, camera: &OrbitCamera, grip: Grip, by: [f32; 2]) {
        let first = studio.armature.find("claw.0").unwrap();
        let from = studio.limb_gizmo(first, camera).unwrap();
        let from = from.place(grip).unwrap();
        assert!(studio.limb_grip_take(first, grip, camera, from));
        assert_eq!(studio.limb_grip_in_hand(), Some(grip));
        for i in 1..=4 {
            let to = plus(from, by.map(|side| side * i as f32 / 4.0));
            studio.limb_drag(camera, to);
        }
        assert!(studio.limb_release());
    }

    /// What is wrong with the claw, if anything.
    fn flaw(studio: &Studio) -> Option<String> {
        let first = studio.armature.find("claw.0")?;
        let [root, tip] = studio.solid_ends(first)?;
        let skin = studio.skin_without(first)?;
        let radius = studio.armature.joint_at_rest(first).radius;
        let depth = skin.body_at_rest(root) / radius;
        if depth > -0.1 {
            return Some(format!("the root is {depth} radii out of the flesh"));
        }
        if skin.body_at_rest(tip) < 0.0 {
            return Some("the tip is in the flesh".into());
        }
        let long = root.distance(tip) / radius;
        if long < 1.7 {
            return Some(format!("it is only {long} radii long"));
        }
        let hook = studio.armature.bone(first)?.form.hook;
        let lean = hook.normalize().dot((tip - root).normalize());
        if lean.abs() > 0.2 {
            return Some(format!("the hook leans by {lean}"));
        }
        // The first piece only leads up to the root.
        let plate = studio.flesh.plate("claw.0")?;
        for ends in plate.path[1..].windows(3) {
            let bend = (ends[1] - ends[0]).angle_between(ends[2] - ends[1]);
            if bend.to_degrees() > 50.0 {
                return Some(format!("it has a kink of {} degrees", bend.to_degrees()));
            }
        }
        None
    }

    #[test]
    fn a_claw_stays_a_claw_whatever_gets_dragged() {
        for seed in 0..150 {
            let (mut studio, _, folder) = finger(&format!("claw-{seed}"));
            assert_eq!(flaw(&studio), None);
            let mut dice = Dice(seed);
            let mut texts = vec![text(&studio)];
            for step in 0..20 {
                let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
                (camera.yaw, camera.pitch) = (dice.between(-3.0, 3.0), dice.between(-1.2, 1.2));
                let grip = dice.pick(&GRIPS).unwrap();
                let by = [0, 1].map(|_| dice.between(-0.25, 0.25));
                pull(&mut studio, &camera, grip, by);
                let flaw = flaw(&studio);
                assert_eq!(flaw, None, "seed {seed}, step {step}, {grip:?} by {by:?}");
                if text(&studio) != texts[texts.len() - 1] {
                    texts.push(text(&studio));
                }
            }
            for old in texts.iter().rev().skip(1) {
                studio.undo();
                assert_eq!(text(&studio), *old);
            }
            std::fs::remove_dir_all(folder).unwrap();
        }
    }

    #[test]
    fn each_handle_does_one_thing() {
        let (mut studio, first, folder) = finger("claw-handles");
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (camera.yaw, camera.pitch) = (1.4, 0.2);
        let seen = |studio: &Studio| {
            let [root, tip] = studio.solid_ends(first).unwrap();
            let hook = studio.armature.bone(first).unwrap().form.hook;
            (root, tip, hook, studio.armature.joint_at_rest(first).radius)
        };
        let old = seen(&studio);
        let gizmo = studio.limb_gizmo(first, &camera).unwrap();
        let way = minus(gizmo.aim.unwrap(), gizmo.middle);
        let along = |by: f32| way.map(|side| side * by / length(way));

        let from = gizmo.place(Grip::Turn).unwrap();
        let out = minus(from, gizmo.middle);
        assert!(studio.limb_grip_take(first, Grip::Turn, &camera, from));
        for i in 1..=4 {
            let (sin, cos) = (FRAC_PI_2 * i as f32 / 4.0).sin_cos();
            let out = [out[0] * cos - out[1] * sin, out[1] * cos + out[0] * sin];
            studio.limb_drag(&camera, plus(gizmo.middle, out));
        }
        assert!(studio.limb_release());
        let new = seen(&studio);
        assert!(new.0.distance(old.0) < 1e-4 && new.1.distance(old.1) < 1e-4);
        assert!((new.2.angle_between(old.2).to_degrees() - 90.0).abs() < 8.0);
        studio.undo();

        pull(&mut studio, &camera, Grip::Out, along(-0.02));
        let new = seen(&studio);
        let [went, tip] = [new.0 - old.0, new.1 - old.1];
        assert!(went.distance(tip) < 1e-4 && went.length() > 1e-3);
        assert!(went.normalize().dot((old.1 - old.0).normalize()) < -0.99);
        studio.undo();

        pull(&mut studio, &camera, Grip::Aim, along(0.1));
        let new = seen(&studio);
        assert!(new.0.distance(old.0) < 1e-4 && (new.3 - old.3).abs() < 1e-5);
        assert!(new.0.distance(new.1) > 1.1 * old.0.distance(old.1));
        studio.undo();

        pull(&mut studio, &camera, Grip::Hook, [0.0, 0.03]);
        let new = seen(&studio);
        assert!(new.0 == old.0 && new.1 == old.1 && new.2.distance(old.2) > 0.05);
        studio.undo();

        // Away from the line between the middle and the tip.
        let across = [way[1], -way[0]].map(|side| side / length(way));
        let dot_at = minus(gizmo.place(Grip::Thick).unwrap(), gizmo.middle);
        let side = across.map(|side| 0.04 * side * dot(dot_at, across).signum());
        pull(&mut studio, &camera, Grip::Thick, side);
        let new = seen(&studio);
        assert!(new.0 == old.0 && new.1 == old.1 && new.3 > 1.2 * old.3);
        studio.undo();
        assert_eq!(text(&studio), FINGER);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn its_points_only_show_when_asked_for() {
        let (mut studio, first, folder) = finger("claw-points");
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        let tip = studio.handle_named("claw.1").unwrap();
        let at = camera.locate(studio.handles()[tip].position);
        assert_eq!(studio.solid_limb(tip), Some(first));
        assert!(studio.is_tucked(tip));
        assert_ne!(studio.handle_near(&camera, at, 0.01), Some(tip));
        studio.open_solid(Some(tip));
        assert_eq!(studio.handle_near(&camera, at, 0.01), Some(tip));

        // Also a joint by itself takes the hook along.
        let hook = |studio: &Studio| studio.armature.bone(first).unwrap().form.hook;
        let old = hook(&studio);
        studio.grab(tip, &camera, camera.ray(at[0], at[1]), Tool::Stretch);
        let ray = camera.ray(at[0] + 0.1, at[1] + 0.2);
        studio.pull(camera.eye(), ray, flesh_kernel::Follow::Nothing);
        studio.drop_joint();
        assert!(hook(&studio).distance(old) > 0.05);
        assert_eq!(flaw(&studio), None);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
