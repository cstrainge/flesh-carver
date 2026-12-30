//! Bending a bone into a bow by the dot in its middle.
//!
//! It stays one bone. What hangs on it comes along, and so does what is sculpted there.

use flesh_kernel::{BentBone, JointId, Vec2, Vec3};

use super::{
    Studio,
    select::{SHAKE, height_at, length, minus},
};
use crate::{OrbitCamera, Tool};

/// The furthest that the middle of a bone goes off the straight line, for how long it is.
const MOST: f32 = 0.25;

/// The dot in the middle of a bone.
#[derive(Clone, Copy, Debug)]
pub struct BowDot {
    /// The joint that the bone ends at.
    pub end: usize,
    pub at: Vec3,
    pub is_bent: bool,
}

/// A bone in the hand, by its middle.
pub(super) struct BowGrab {
    joint: JointId,
    bone: BentBone,
    from: [f32; 2],
    /// How far a drag goes in the world, to the right and up.
    axes: [Vec3; 2],
    /// Closer to the straight line than this, it is straight, for how long the bone is.
    snap: f32,
    has_moved: bool,
}

impl Studio {
    /// The dots that bend the bones of the limb of a joint. `reach` is how big a dot is on the
    /// image. Bones with no room for one are left out.
    pub fn bow_dots(&self, handle: usize, camera: &OrbitCamera, reach: f32) -> Vec<BowDot> {
        let limb = self.handle_name(handle).rsplit_once('.');
        let Some((limb, _)) = limb.filter(|_| self.document.is_some()) else {
            return Vec::new();
        };
        let ends = (1..).map_while(|i| self.handle_named(&format!("{limb}.{i}")));
        let ends: Vec<usize> = ends.collect();
        // A curve has joints between its points, and bends at those.
        let is_curve = self.armature.find(&format!("{limb}.0.1")).is_some();
        if is_curve {
            return Vec::new();
        }
        let joints: Vec<JointId> = ends.iter().map(|end| self.handles[*end].joint).collect();
        let bones = self.armature.bent_bones(&joints, &self.pose);
        let dots = ends.into_iter().zip(bones).filter_map(|(end, bone)| {
            let bone = bone?;
            let to = self.handles[end].position;
            let half = camera.locate(bone.straight);
            let long = 2.0 * length(minus(camera.locate(to), half));
            (long > 4.0 * reach).then(|| BowDot {
                end,
                at: bone.middle,
                is_bent: bone.bow().length() > 1e-3,
            })
        });
        dots.collect()
    }

    /// The bone whose dot is at a point of the image, by the joint it ends at.
    pub fn bow_dot_near(
        &self,
        handle: usize,
        camera: &OrbitCamera,
        at: [f32; 2],
        reach: f32,
    ) -> Option<usize> {
        let away = |dot: &BowDot| length(minus(camera.locate(dot.at), at));
        let dots = self.bow_dots(handle, camera, reach).into_iter();
        let near = dots.filter(|dot| away(dot) < reach);
        let near = near.min_by(|a, b| away(a).total_cmp(&away(b)));
        near.map(|dot| dot.end)
    }

    /// Takes hold of the middle of the bone that ends at a joint.
    pub fn bow_press(
        &mut self,
        end: usize,
        camera: &OrbitCamera,
        at: [f32; 2],
        reach: f32,
    ) -> bool {
        let joint = self.handles[end].joint;
        let bones = self.armature.bent_bones(&[joint], &self.pose);
        let Some(bone) = bones.into_iter().next().flatten() else {
            return false;
        };
        let [right, up, _] = camera.axes();
        let high = height_at(camera, bone.middle);
        self.take_hold(BowGrab {
            joint,
            bone,
            from: at,
            axes: [right * high, up * high],
            snap: 0.5 * reach * high / bone.length.max(1e-6),
            has_moved: false,
        });
        true
    }

    /// Bends the bone in the hand. `None` if none is, or else whether the creature's file lets
    /// it bend.
    pub fn bow_drag(&mut self, at: [f32; 2]) -> Option<bool> {
        let mut grab = self.in_hand.take::<BowGrab>()?;
        let [x, y] = minus(at, grab.from);
        grab.has_moved |= length([x, y]) > SHAKE;
        let (joint, bone, snap, has_moved) = (grab.joint, grab.bone, grab.snap, grab.has_moved);
        let by = (grab.axes[0] * x + grab.axes[1] * y) / bone.length.max(1e-6);
        self.take_hold(grab);
        if !has_moved {
            return Some(true);
        }
        let mut goal = bone.bow() + Vec2::from(bone.ways.map(|way| by.dot(way)));
        if goal.length() < snap {
            goal = Vec2::ZERO;
        }
        Some(self.bend_to(joint, goal))
    }

    /// Lets go of the bone. Returns false if none was in the hand.
    pub fn bow_release(&mut self) -> bool {
        if self.in_hand.take::<BowGrab>().is_none() {
            return false;
        }
        self.drop_joint();
        true
    }

    /// Bends a bone until its middle is this far off the straight line.
    fn bend_to(&mut self, joint: JointId, goal: Vec2) -> bool {
        let start = self.armature.parent_of(joint);
        let is_split = start.is_some_and(|start| self.armature.is_belly(start));
        let is_curved = self.armature.bone(joint).is_some_and(|bone| bone.is_curved);
        let mut bow = goal.clamp_length_max(MOST);
        if is_curved && !is_split && goal != Vec2::ZERO {
            // The bones beside it have a say in how it bends.
            let mut trial = self.armature.clone();
            for _ in 0..6 {
                trial.set_bow(joint, bow);
                let now = trial.bent_bones(&[joint], &self.pose);
                let now = now[0].map_or(goal, |bone| bone.bow());
                bow = (bow + goal - now).clamp_length_max(MOST);
            }
        }
        let name = self.armature.name(joint).to_owned();
        // In the middle of the body it can only bend within the plane between the sides.
        if self.mirror && self.armature.is_in_middle(joint) && self.has_even_front(joint) {
            bow.x = 0.0;
        }
        self.set_bows(joint, &[(name, bow)])
    }

    /// Whether the front of a bone is the same on both sides of the body.
    fn has_even_front(&self, joint: JointId) -> bool {
        let bone = self.armature.bone(joint);
        bone.is_some_and(|bone| bone.front.x.abs() < 1e-3)
    }

    /// Finish with [`drop_joint`](Self::drop_joint).
    fn set_bows(&mut self, joint: JointId, bows: &[(String, Vec2)]) -> bool {
        self.hold_to_bend(joint);
        let round = |bow: Vec2| bow.to_array().map(|n| (n * 1e3).round() / 1e3 + 0.0);
        let own = bows.iter().map(|(name, bow)| (name.clone(), round(*bow)));
        let mut own: Vec<_> = own.collect();
        let across = bows.iter().filter_map(|(name, bow)| {
            let twin = self.other(name)?;
            Some((twin.to_string(), round(Vec2::new(-bow.x, bow.y))))
        });
        let across: Vec<_> = across.collect();
        own.extend(across);
        let Some(document) = &mut self.document else {
            return false;
        };
        let own: Vec<_> = own.iter().map(|(name, bow)| (&**name, *bow)).collect();
        document.set_bows(&own) && self.rebuilt()
    }

    fn hold_to_bend(&mut self, joint: JointId) {
        if self.grab.is_none() {
            let at = self.armature.joint_at_rest(joint).position;
            self.grab = Some(self.hold(joint, Tool::Stretch, at, Vec3::Z));
        }
    }

    /// Takes the creature from its file again after a change in the hand.
    fn rebuilt(&mut self) -> bool {
        let built = self.document.as_ref().map(flesh_creature::Document::build);
        let Some(armature) = built.and_then(|built| built.armature) else {
            return false;
        };
        self.armature = armature;
        if let Some(grab) = &mut self.grab {
            grab.moved = true;
        }
        self.repose();
        true
    }

    /// Whether the limb of a joint runs through its joints as one smooth curve. `None` if it
    /// has no two bones in a row that could.
    pub fn is_curved(&self, handle: usize) -> Option<bool> {
        self.document.as_ref()?;
        let (limb, _) = self.handle_name(handle).rsplit_once('.')?;
        if self.armature.find(&format!("{limb}.0.1")).is_some() {
            return None;
        }
        self.armature.find(&format!("{limb}.2"))?;
        let bone = self.armature.find(&format!("{limb}.1"))?;
        if self.armature.is_solid(bone) {
            return None;
        }
        Some(self.armature.bone(bone)?.is_curved)
    }

    /// Makes the limb of a joint one smooth curve, or lets it bend at its joints, in one step
    /// to undo. Returns false if the creature's file keeps it from changing.
    pub fn set_curved(&mut self, handle: usize, is_curved: bool) -> bool {
        let joint = self.handles[handle].joint;
        self.hold_to_bend(joint);
        let name = self.armature.name(joint).to_owned();
        let twin = self.other(&name);
        let mut changed = false;
        if let Some(document) = &mut self.document {
            changed = document.set_curved(&name, is_curved);
            if let Some(twin) = twin.filter(|_| changed) {
                document.also(|document| document.set_curved(&twin, is_curved));
            }
        }
        changed &= self.rebuilt();
        self.drop_joint();
        changed
    }

    /// Whether any bone of the limb of a joint has a bow.
    pub fn has_bow(&self, handle: usize) -> bool {
        !self.bows_of(handle).is_empty()
    }

    fn bows_of(&self, handle: usize) -> Vec<String> {
        let Some((limb, _)) = self.handle_name(handle).rsplit_once('.') else {
            return Vec::new();
        };
        let joints = (1..).map_while(|i| self.armature.find(&format!("{limb}.{i}")));
        let bent = joints.filter(|joint| {
            let bone = self.armature.bone(*joint);
            bone.is_some_and(|bone| bone.bow != [Vec2::ZERO; 2])
        });
        bent.map(|joint| self.armature.name(joint).to_owned())
            .collect()
    }

    /// Makes all bones of the limb of a joint straight again, or only the one that ends there,
    /// in one step to undo. Returns false if the creature's file keeps them from changing.
    pub fn straighten(&mut self, handle: usize, is_whole: bool) -> bool {
        let joint = self.handles[handle].joint;
        let mut bent = self.bows_of(handle);
        if !is_whole {
            bent.retain(|name| *name == *self.armature.name(joint));
        }
        if bent.is_empty() {
            return true;
        }
        let bows: Vec<_> = bent.into_iter().map(|name| (name, Vec2::ZERO)).collect();
        let changed = self.set_bows(joint, &bows);
        self.drop_joint();
        changed
    }
}

#[cfg(test)]
mod tests {
    use flesh_creature::Document;
    use flesh_kernel::Quat;

    use super::*;

    const BODY: &str = "
    bone body {
      points = [(0, 0, 0), (0, 0.5, 0), (0, 1, 0), (0, 1.5, 0)]
      radius = 0.12
    }
    bone arm_right {
      parent = body.points[2]
      points = [(0.1, 0, 0), (0.6, 0, 0), (1.1, -0.1, 0), (1.5, -0.1, 0)]
      radius = 0.06
      MORE
    }
    bone arm_left {
      parent = body.points[2]
      points = [(-0.1, 0, 0), (-0.6, 0, 0), (-1.1, -0.1, 0), (-1.5, -0.1, 0)]
      radius = 0.06
      MORE
    }";

    fn studio(name: &str, more: &str) -> (Studio, OrbitCamera) {
        let folder = std::env::temp_dir().join(format!("flesh-bows-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join(format!("{name}.flesh"));
        let (more, parts) = more.split_once("PLATE").unwrap_or((more, ""));
        let body = BODY.replace("MORE", more) + parts;
        std::fs::write(
            &path,
            format!("creature beast {{\n  anatomy {{{body}\n  }}\n}}\n"),
        )
        .unwrap();
        let studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        (studio, camera)
    }

    fn dot(studio: &Studio, camera: &OrbitCamera, joint: &str) -> BowDot {
        let end = studio.handle_named(joint).unwrap();
        let dots = studio.bow_dots(end, camera, 0.01);
        *dots.iter().find(|dot| dot.end == end).unwrap()
    }

    fn pull(studio: &mut Studio, camera: &OrbitCamera, joint: &str, by: [f32; 2]) -> [f32; 2] {
        let from = camera.locate(dot(studio, camera, joint).at);
        let to = [from[0] + by[0], from[1] + by[1]];
        let end = studio.handle_named(joint).unwrap();
        assert_eq!(studio.bow_dot_near(end, camera, from, 0.02), Some(end));
        assert!(studio.bow_press(end, camera, from, 0.02));
        assert_eq!(studio.bow_drag(to), Some(true));
        assert!(studio.bow_release());
        to
    }

    #[test]
    fn the_middle_of_a_bone_goes_with_the_hand() {
        for (i, more) in [
            "",
            "curved = true",
            "muscle = [1, 1.4, 1]",
            "curved = true\n      muscle = [1, 1.4, 1]",
            "front = (0.3, 1, 0.4)",
        ]
        .iter()
        .enumerate()
        {
            let (mut studio, camera) = studio(&format!("hand{i}"), more);
            for angle in [0.0, 0.7] {
                let elbow = studio.armature.find("arm_right.1").unwrap();
                studio.pose.bend(elbow, Quat::from_rotation_z(angle));
                studio.repose();
                let before = studio.contents();
                let ends: Vec<_> = studio.handles().iter().map(|h| h.position).collect();
                let to = pull(&mut studio, &camera, "arm_right.2", [0.01, 0.025]);
                let bent = dot(&studio, &camera, "arm_right.2");
                // It only goes to the side, not along the bone.
                let [from, end] = ["arm_right.1", "arm_right.2"]
                    .map(|name| camera.locate(ends[studio.handle_named(name).unwrap()]));
                let (way, off) = (minus(end, from), minus(camera.locate(bent.at), to));
                let missed = (way[0] * off[1] - way[1] * off[0]).abs() / length(way);
                assert!(bent.is_bent && missed < 0.003, "{more} {angle}: {missed}");
                for (old, new) in ends.iter().zip(studio.handles()) {
                    assert!(old.distance(new.position) < 1e-4, "{more}");
                }
                studio.undo();
                assert_eq!(studio.contents(), before, "{more}");
            }
        }
    }

    #[test]
    fn the_other_side_bends_the_other_way() {
        let (mut studio, camera) = studio("twins", "front = (0.2, 0.3, 1)");
        // Not the same front on both sides on purpose: only their own mirror image counts.
        studio.mirror = true;
        pull(&mut studio, &camera, "arm_right.1", [0.0, 0.06]);
        let [right, left] = ["arm_right.1", "arm_left.1"];
        let right = dot(&studio, &camera, right).at;
        let left = dot(&studio, &camera, left).at;
        assert!((right.y - 1.0) > 0.03, "{right}");
        assert!(studio.contents().unwrap()[0].matches("bow = ").count() == 2);
        assert!((left.y - 1.0).abs() > 0.02, "{left}");
    }

    #[test]
    fn the_middle_of_the_body_stays_in_the_middle() {
        let (mut studio, camera) = studio("middle", "");
        studio.mirror = true;
        pull(&mut studio, &camera, "body.2", [0.1, 0.0]);
        assert!(dot(&studio, &camera, "body.2").at.x.abs() < 1e-4);
        studio.mirror = false;
        pull(&mut studio, &camera, "body.2", [0.05, 0.0]);
        assert!(dot(&studio, &camera, "body.2").at.x > 0.02);
    }

    #[test]
    fn close_to_straight_is_straight() {
        let (mut studio, camera) = studio("straight", "");
        let plain = studio.contents().unwrap();
        pull(&mut studio, &camera, "arm_right.1", [0.0, 0.04]);
        assert!(studio.has_bow(studio.handle_named("arm_right.3").unwrap()));
        pull(&mut studio, &camera, "arm_right.1", [0.0, -0.037]);
        assert!(!studio.has_bow(studio.handle_named("arm_right.3").unwrap()));
        pull(&mut studio, &camera, "arm_right.1", [0.0, 0.04]);
        pull(&mut studio, &camera, "arm_right.2", [0.0, 0.04]);
        let bent = studio.contents().unwrap();
        let end = studio.handle_named("arm_right.2").unwrap();
        assert!(studio.straighten(end, false));
        assert!(studio.has_bow(end), "the other one still is");
        assert!(studio.straighten(end, true));
        assert!(!studio.has_bow(end));
        studio.undo();
        studio.undo();
        assert_eq!(studio.contents().unwrap(), bent);
        for _ in 0..4 {
            studio.undo();
        }
        assert_eq!(studio.contents().unwrap(), plain);
    }

    #[test]
    fn a_new_joint_lands_on_the_curve() {
        let (mut studio, camera) = studio("joint", "curved = true");
        pull(&mut studio, &camera, "arm_right.2", [0.0, 0.05]);
        let middle = dot(&studio, &camera, "arm_right.2").at;
        let end = studio.handle_named("arm_right.2").unwrap();
        let on_skin = |studio: &Studio, x: f32| {
            let from = Vec3::new(x, 3.0, middle.z);
            studio.flesh().raycast(from, Vec3::NEG_Y).unwrap().y
        };
        let places = [0.5, 0.7, 0.85, 1.0, 1.2];
        let before = places.map(|x| on_skin(&studio, x));
        let new = studio.split(end).unwrap();
        assert!(studio.handles()[new].position.distance(middle) < 1e-3);
        for (x, before) in places.into_iter().zip(before) {
            let now = on_skin(&studio, x);
            assert!((now - before).abs() < 0.012, "at {x}: {before} to {now}");
        }
    }

    #[test]
    fn a_smooth_curve_is_one_step_and_goes_across() {
        let (mut studio, _) = studio("smooth", "");
        studio.mirror = true;
        let before = studio.contents();
        let arm = studio.handle_named("arm_right.1").unwrap();
        assert_eq!(studio.is_curved(arm), Some(false));
        assert!(studio.set_curved(arm, true));
        assert_eq!(studio.is_curved(arm), Some(true));
        let twin = studio.handle_named("arm_left.2").unwrap();
        assert_eq!(studio.is_curved(twin), Some(true));
        studio.undo();
        assert_eq!(studio.contents(), before);
    }

    /// How far the skin is from where the bare limb would have it, in rings around a bone.
    fn heights(studio: &Studio, bone: &str) -> Vec<f32> {
        let bone = &studio.flesh().part(bone).unwrap().posed;
        let spots = (7..=15).flat_map(|i| (0..16).map(move |k| (i as f32 / 20.0, k)));
        let spots = spots.map(|(t, k)| {
            let around = std::f32::consts::TAU * k as f32 / 16.0;
            // Straight through the skin to where it is.
            let (skin, _) = bone.skin_at(t, around);
            let out = (skin - bone.middle(t)).normalize();
            let from = skin + 0.2 * out;
            let hit = studio.flesh().raycast(from, -out).unwrap();
            hit.distance(from) - 0.2
        });
        spots.collect()
    }

    #[test]
    fn what_is_sculpted_on_a_bone_and_what_sits_there_go_with_it() {
        let plate = "
    plate shield {
      parent = arm_right.points[1.5]
      outline = [(-0.03, -0.05, 0.05), (0.03, -0.05, 0.05), (0.03, 0.05, 0.05), (-0.03, 0.05, 0.05)]
      thickness = 0.01
    }";
        let (mut studio, camera) = studio("riding", &format!("PLATE{plate}"));
        let from = camera.locate(Vec3::new(0.72, 0.98, 0.0));
        let to = camera.locate(Vec3::new(1.0, 0.92, 0.0));
        assert!(studio.sculpt_press(&camera, camera.ray(from[0], from[1]), false, false));
        for i in 1..=8 {
            let share = i as f32 / 8.0;
            let at = [0, 1].map(|k| from[k] + (to[k] - from[k]) * share);
            studio.sculpt_drag(camera.eye(), camera.ray(at[0], at[1]));
        }
        studio.sculpt_release();
        studio.finish_clay();
        let before = heights(&studio, "arm_right.2");
        let highest = before.iter().copied().fold(f32::INFINITY, f32::min);
        assert!(highest < -0.003, "there is clay: {highest}");
        let away = |studio: &Studio| {
            let shield = &studio.flesh().plates()[0];
            studio.flesh().distance(shield.center).value
        };
        let sat = away(&studio);
        let was = studio.flesh().plates()[0].center;
        pull(&mut studio, &camera, "arm_right.2", [0.0, 0.03]);
        studio.finish_clay();
        let now = studio.flesh().plates()[0].center;
        assert!((now.y - was.y) > 0.05, "{was} to {now}");
        assert!(
            (away(&studio) - sat).abs() < 0.005,
            "{sat} {}",
            away(&studio)
        );
        let after = heights(&studio, "arm_right.2");
        // Along its middle. The steep edges move a little.
        for (a, b) in before.iter().zip(&after).step_by(16) {
            assert!((a - b).abs() < 0.007, "{before:.3?}\n{after:.3?}");
        }
        let end = studio.handle_named("arm_right.2").unwrap();
        assert!(studio.straighten(end, true));
        studio.finish_clay();
        for (a, b) in before.iter().zip(heights(&studio, "arm_right.2")) {
            assert!((a - b).abs() < 5e-4, "{a} {b}");
        }
    }

    #[test]
    fn the_line_around_a_limb_follows_its_bends() {
        let (mut studio, camera) = studio("outline", "");
        pull(&mut studio, &camera, "arm_right.2", [0.0, 0.03]);
        let first = studio.armature.find("arm_right.0").unwrap();
        let line = studio.limb_outline(first, &camera);
        let middle = dot(&studio, &camera, "arm_right.2").at;
        let near = line.iter().map(|p| p.distance(middle));
        let near = near.fold(f32::INFINITY, f32::min);
        assert!((0.055..0.1).contains(&near), "{near}");
    }
}
