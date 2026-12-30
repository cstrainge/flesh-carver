//! Solid limbs: claws, horns, blades and whatever else the artist makes of the same dials.
//!
//! There are no kinds of them here. Any limb can be made solid from a joint on, and then
//! has more to tune. See [`Form`].

use flesh_kernel::{Armature, Form, JointId, Quat, Vec3, mirrored};

use super::{Handle, Studio};
use crate::{Dial, Tool};

/// The shortest hook. It keeps which way a solid limb is turned when that does not bend.
const LEAST_HOOK: f32 = 0.01;

/// How much the flesh bulges around what has just been made solid.
const FIRST_BULGE: f32 = 0.4;

/// How open the gap around it is then, if it comes out of something hard.
const FIRST_SEAT: f32 = 0.7;

/// What a dial of a solid limb changes, in the order that they are shown.
const DIALS: [(&str, [f32; 2]); 15] = [
    ("Solid", [0.0, 1.0]),
    ("Skin over it", [0.0, 1.0]),
    ("Bulge around it", [0.0, 1.0]),
    ("Sharp", [0.0, 1.0]),
    ("Full", [0.0, 1.0]),
    ("Hook", [0.0, 1.0]),
    ("Turn", [-180.0, 180.0]),
    ("Width", [0.1, 3.0]),
    ("Hollow", [0.0, 1.0]),
    ("Ridges", [0.0, 1.0]),
    ("Rings", [2.0, 40.0]),
    ("Second color", [0.0, 1.0]),
    ("Mottling", [0.0, 1.0]),
    ("Shine", [0.0, 1.0]),
    ("Gap around it", [0.0, 1.0]),
];

impl Studio {
    /// How solid the bone is that ends at a handle, and what the limb is like. `None` for
    /// the joint that everything starts from, and for a bone with a muscle on it.
    pub fn solid(&self, handle: usize) -> Option<(f32, Form)> {
        let Handle { joint, .. } = *self.handles.get(handle)?;
        let before = self.armature.parent_of(joint)?;
        if self.armature.is_belly(before) {
            return None;
        }
        // Where the first bone of a piece only leads out of the body, it speaks for all.
        let first = self.armature.solid_root(joint).unwrap_or(joint);
        let bone = self.armature.bone(first)?;
        Some((bone.solid, bone.form))
    }

    /// Everything that can be tuned about the limb at a handle. What is solid has no muscle,
    /// and what has a muscle stays at 0, where it is shown so that no dial moves while the
    /// muscle grows.
    pub fn limb_dials(&self, handle: usize) -> Vec<Dial> {
        let mut dials = self.solid_dials(handle);
        if dials.len() < 2 {
            let muscle = self.limb_muscle_dial(handle);
            if dials.is_empty() && muscle.is_some() {
                let (label, range) = DIALS[0];
                dials.push(Dial {
                    label: label.to_owned(),
                    value: 0.0,
                    range,
                });
            }
            dials.extend(muscle);
        }
        dials
    }

    /// Turns one of those. Returns why not if it cannot be changed. Finish with
    /// [`release_muscle`](Self::release_muscle) and [`drop_joint`](Self::drop_joint).
    pub fn set_limb_dial(
        &mut self,
        handle: usize,
        index: usize,
        value: f32,
    ) -> Result<(), &'static str> {
        if index == 1 && self.solid_dials(handle).len() < 2 {
            self.set_limb_muscle(handle, value);
            return Ok(());
        }
        if self.solid(handle).is_none() {
            return Err("This bone has a muscle on it. Turn that down to 0 to make it solid.");
        }
        match self.set_solid_dial(handle, index, value) {
            true => Ok(()),
            false => Err("Something else in the creature's file sets what this limb is like."),
        }
    }

    /// What can be tuned about a limb at a handle: how solid it is, and more if it is.
    pub fn solid_dials(&self, handle: usize) -> Vec<Dial> {
        let Some((solid, form)) = self.solid(handle) else {
            return Vec::new();
        };
        let turn = self.hook_turn(handle, form.hook);
        let values = [
            solid,
            form.cover,
            form.bulge,
            form.sharp,
            form.full,
            form.hook.length().min(1.0),
            turn.to_degrees(),
            form.width,
            form.hollow,
            form.ridges,
            form.rings,
            form.fade,
            form.mottle,
            form.shine,
            form.seat,
        ];
        let shown = if solid > 0.0 { DIALS.len() } else { 1 };
        let dials = DIALS.into_iter().zip(values).take(shown);
        let dials = dials.map(|((label, range), value)| Dial {
            label: label.to_owned(),
            value: value.clamp(range[0], range[1]),
            range,
        });
        dials.collect()
    }

    /// Turns a dial of a limb. Returns false if the creature's file keeps it from changing.
    /// Finish with [`drop_joint`](Self::drop_joint).
    pub fn set_solid_dial(&mut self, handle: usize, index: usize, value: f32) -> bool {
        let Some((mut solid, mut form)) = self.solid(handle) else {
            return false;
        };
        let Some((_, [low, high])) = DIALS.get(index) else {
            return false;
        };
        let value = value.clamp(*low, *high);
        let way = self.hook_way(handle, form.hook);
        match index {
            0 => {
                // What was flesh starts out with some flesh around its root.
                if solid == 0.0 && form == Form::default() {
                    match self.comes_out_of_hard(handle) {
                        true => form.seat = FIRST_SEAT,
                        false => form.bulge = FIRST_BULGE,
                    }
                }
                solid = value;
            }
            1 => form.cover = value,
            2 => form.bulge = value,
            3 => form.sharp = value,
            4 => form.full = value,
            5 => form.hook = way * value.max(LEAST_HOOK),
            6 => {
                let (axis, down) = self.hook_frame(handle);
                let turned = Quat::from_axis_angle(axis, value.to_radians()) * down;
                form.hook = turned * form.hook.length().max(LEAST_HOOK);
            }
            7 => form.width = value,
            8 => form.hollow = value,
            9 => form.ridges = value,
            10 => form.rings = value.round(),
            11 => form.fade = value,
            12 => form.mottle = value,
            13 => form.shine = value,
            _ => form.seat = value,
        }
        self.set_solid(handle, solid, form)
    }

    /// Whether a limb starts inside of something hard that is not the limb itself.
    fn comes_out_of_hard(&self, handle: usize) -> bool {
        let joint = self.handles[handle].joint;
        let before = std::iter::successors(Some(joint), |joint| self.armature.parent_of(*joint));
        let Some(root) = before
            .into_iter()
            .find(|joint| self.armature.is_sprout(*joint))
        else {
            return false;
        };
        let mut joints = self.armature.joints(&self.pose).into_iter();
        let Some((_, at)) = joints.find(|(joint, _)| *joint == root) else {
            return false;
        };
        let is_own = |name: &str| {
            let first = self.armature.find(name);
            let mut before = std::iter::successors(first, |joint| self.armature.parent_of(*joint));
            before.any(|joint| joint == root)
        };
        let mut plates = self.flesh().plates().iter();
        plates.any(|plate| plate.distance(at) < 0.0 && !is_own(&plate.name))
    }

    /// Makes a limb solid from the bone that ends at a handle, or turns the solid piece
    /// there back into flesh at 0. The other side goes along if the mirror is on. Returns
    /// false if the creature's file keeps it from changing. Finish with
    /// [`drop_joint`](Self::drop_joint).
    pub fn set_solid(&mut self, handle: usize, solid: f32, mut form: Form) -> bool {
        let Handle { joint, position } = self.handles[handle];
        if joint == Armature::ROOT {
            return false;
        }
        if self.grab.is_none() {
            self.grab = Some(self.hold(joint, Tool::Stretch, position, Vec3::Z));
        }
        // What is in the middle and stays there cannot hook to one side.
        if self.is_mirrored() && self.armature.is_in_middle(joint) {
            form.hook.x = 0.0;
        }
        let twin = self.other(self.armature.name(joint));
        if let Some(document) = &mut self.document {
            if !document.set_solid(self.armature.name(joint), solid, &form) {
                return false;
            }
            if let Some(twin) = twin {
                let form = Form {
                    hook: mirrored(form.hook),
                    ..form
                };
                document.also(|document| document.set_solid(&twin, solid, &form));
            }
            let Some(armature) = document.build().armature else {
                return false;
            };
            self.armature = armature;
        } else {
            let first = self.armature.solid_root(joint).unwrap_or(joint);
            for bone in self.limb_from(first) {
                self.armature.set_solid(bone, solid, form);
            }
        }
        if let Some(grab) = &mut self.grab {
            grab.moved = true;
        }
        self.repose();
        true
    }

    /// The handle at the end of the solid piece under a ray, if that is what shows there.
    pub fn solid_under(&self, origin: Vec3, ray: Vec3) -> Option<usize> {
        let hit = self.seen().raycast(origin, ray)?;
        let plate = self.flesh().plate_at(hit).filter(|plate| plate.is_limb)?;
        let first = self.armature.find(&plate.name)?;
        let piece = self.armature.solid_piece(first);
        let handles = self.handles.iter().enumerate();
        let handles = handles.filter(|(_, handle)| piece.contains(&handle.joint));
        let away = |handle: &Handle| (handle.position - origin).normalize().distance(ray);
        let nearest = handles.min_by(|a, b| away(a.1).total_cmp(&away(b.1)));
        nearest.map(|(i, _)| i)
    }

    /// A joint and those that carry on its limb.
    pub(super) fn limb_from(&self, first: JointId) -> Vec<JointId> {
        let mut limb = vec![first];
        for (joint, _) in self.armature.joints(&self.pose) {
            let parent = self.armature.parent_of(joint);
            if parent.is_some_and(|parent| limb.contains(&parent))
                && !self.armature.is_sprout(joint)
            {
                limb.push(joint);
            }
        }
        limb
    }

    /// The way that the limb goes at rest from where it is solid, and which way counts as
    /// straight down from there. That is ahead for what points down itself.
    fn hook_frame(&self, handle: usize) -> (Vec3, Vec3) {
        let joint = self.handles[handle].joint;
        let first = self.armature.solid_root(joint).unwrap_or(joint);
        let at = |joint: JointId| self.armature.joint_at_rest(joint).position;
        let from = match self.armature.parent_of(first) {
            Some(before) if !self.armature.is_sprout(first) => at(before),
            _ => at(first),
        };
        let end = self.limb_from(first).last().map_or(from, |tip| at(*tip));
        let axis = (end - from).normalize_or(Vec3::Y);
        let down = Vec3::new(0.0, -1.0, 0.25).reject_from_normalized(axis);
        let down = down.try_normalize();
        (axis, down.unwrap_or_else(|| axis.any_orthonormal_vector()))
    }

    /// Which way it hooks, or would if it does not yet.
    fn hook_way(&self, handle: usize, hook: Vec3) -> Vec3 {
        let (axis, down) = self.hook_frame(handle);
        hook.reject_from_normalized(axis).normalize_or(down)
    }

    /// The angle from straight down to there.
    fn hook_turn(&self, handle: usize, hook: Vec3) -> f32 {
        let (axis, down) = self.hook_frame(handle);
        let way = self.hook_way(handle, hook);
        down.cross(way).dot(axis).atan2(down.dot(way))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OrbitCamera;
    use flesh_creature::Document;

    const BODY: &str = "creature beast {
  anatomy {
    bone trunk {
      points = [(0, 1, 0), (0, 1.5, 0)]
      radius = 0.2
    }
    bone toe_left {
      parent = trunk.points[1]
      points = [(0.1, 0, 0.1), (0.3, 0, 0.1), (0.5, 0, 0.1)]
      radius = 0.05
    }
    bone toe_right {
      parent = trunk.points[1]
      points = [(-0.1, 0, 0.1), (-0.3, 0, 0.1), (-0.5, 0, 0.1)]
      radius = 0.05
    }
  }
}
";

    fn dial(studio: &mut Studio, handle: usize, label: &str, value: f32) {
        let dials = studio.solid_dials(handle);
        let index = dials.iter().position(|dial| dial.label == label);
        assert!(studio.set_solid_dial(handle, index.unwrap(), value));
        studio.drop_joint();
        let now = studio.solid_dials(handle)[index.unwrap()].value;
        assert!(
            (now - value).abs() < 0.02 * value.abs().max(1.0),
            "{label} is {now}"
        );
    }

    #[test]
    fn a_hard_limb_opens_a_gap_in_what_it_comes_out_of() {
        let folder = std::env::temp_dir().join(format!("flesh-seats-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("crab.flesh");
        let crab = "creature crab { anatomy {
            bone body { points = [(0, 0, -0.3), (0, 0, 0), (0, 0, 0.3)]
             
              radius = 0.15
              solid = [0, 1, 1] }
            bone leg_left { parent = body.points[1]
              points = [(0.12, 0, 0), (0.4, 0.05, 0)]
              radius = [0.05, 0.03] }
            bone leg_right { parent = body.points[1]
              points = [(-0.12, 0, 0), (-0.4, 0.05, 0)]
              radius = [0.05, 0.03] }
        } }";
        std::fs::write(&path, crab).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        studio.set_mirror(true);
        let leg = studio.handle_named("leg_left.1").unwrap();
        let count = |studio: &Studio| {
            let body = studio
                .flesh()
                .plates()
                .iter()
                .find(|p| p.name.starts_with("body"));
            body.unwrap().windows.len()
        };
        assert_eq!(count(&studio), 0);
        dial(&mut studio, leg, "Solid", 1.0);
        assert_eq!(count(&studio), 2, "one for each leg");
        // Its soft skin is clay until somebody paints it, and then on both sides.
        let paints = |studio: &Studio| {
            let plates = studio.flesh().plates().iter();
            let windows = plates.flat_map(|plate| &plate.windows);
            windows.filter_map(|window| window.paint()).count()
        };
        assert_eq!(paints(&studio), 0);
        let (solid, form) = studio.solid(leg).unwrap();
        let green = Form {
            seat_color: Vec3::new(0.4, 0.6, 0.2),
            ..form
        };
        studio.set_solid(leg, solid, green);
        assert_eq!(paints(&studio), 2);
        assert!(
            studio
                .flesh()
                .plate("leg_left.0")
                .is_some_and(|leg| leg.windows.is_empty())
        );
        // It stays off once it is turned off, and does not come back by itself.
        dial(&mut studio, leg, "Gap around it", 0.0);
        assert_eq!(count(&studio), 0);
        dial(&mut studio, leg, "Solid", 0.8);
        assert_eq!(count(&studio), 0);
    }

    #[test]
    fn dials_make_a_claw_on_both_sides() {
        let folder = std::env::temp_dir().join(format!("flesh-solids-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("beast.flesh");
        std::fs::write(&path, BODY).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        studio.set_mirror(true);
        let toe = studio.handle_named("toe_left.2").unwrap();
        assert_eq!(studio.solid_dials(toe).len(), 1);
        assert!(studio.solid_dials(0).is_empty(), "the root has no bone");

        dial(&mut studio, toe, "Solid", 1.0);
        dial(&mut studio, toe, "Hook", 0.5);
        // Down unless it is turned.
        let hook = studio.solid(toe).unwrap().1.hook;
        assert!(hook.y < -0.4, "{hook}");
        dial(&mut studio, toe, "Turn", 90.0);
        dial(&mut studio, toe, "Sharp", 1.0);
        let names: Vec<_> = studio.flesh().plates().iter().map(|p| &*p.name).collect();
        assert_eq!(names, ["toe_left.2", "toe_right.2"]);
        let other = studio.handle_named("toe_right.2").unwrap();
        let [a, b] = [toe, other].map(|toe| studio.solid(toe).unwrap().1);
        assert!(mirrored(a.hook).distance(b.hook) < 1e-3);
        assert_eq!(a.sharp, b.sharp);

        // A click on the claw finds its joint, and no tool for plates takes it.
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        let plate = &studio.flesh().plates()[0];
        let at = camera.locate(plate.outside(plate.path[4]));
        let ray = camera.ray(at[0], at[1]);
        assert_eq!(studio.solid_under(camera.eye(), ray), Some(toe));
        assert_eq!(studio.handle_under(camera.eye(), ray, true), Some(toe));
        assert_eq!(studio.plate_near(&camera, at), None);

        for _ in 0..4 {
            studio.undo();
        }
        assert!(studio.flesh().plates().is_empty() && !studio.can_undo());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_demo_arm_can_be_solid_too() {
        let mut studio = Studio::new(crate::clawed_arm());
        let tip = studio.handles().len() - 1;
        assert!(studio.set_solid(tip, 1.0, Form::default()));
        studio.drop_joint();
        assert_eq!(studio.flesh().plates().len(), 1);
        studio.undo();
        assert!(studio.flesh().plates().is_empty());
    }
}
