//! Making a creature's expressions by posing it, and pulling at its skin for them.

use std::sync::Arc;

use flesh_creature::Called;
use flesh_kernel::{Armature, Expression, Field, Pose, Quat, Side, Tug, Vec3, twin_name};

use super::{Body, Change, Studio, faces::FaceGrab};
use crate::OrbitCamera;

/// How near the middle a pull has to be to be the only one, relative to how far it reaches.
const MIDDLE: f32 = 0.2;
/// How far a pull reaches at least and at most, relative to a new one.
const REACHES: [f32; 2] = [0.2, 4.0];
/// This far from the line where they meet, relative to the length of the head, a drag takes
/// the lower lip and not the jaw.
const LIP: f32 = 0.06;
/// The same relative to how deep the jaw is there.
const LIP_SHARE: f32 = 0.25;

/// A pull at the skin in the hand.
pub(crate) struct TugGrab {
    before: Body,
    /// The body when it was grabbed. Every move starts over from there.
    flesh: Field,
    hit: Vec3,
    facing: Vec3,
    tug: Tug,
    /// How far the pointer has moved it.
    by: Vec3,
    /// How far a new one there reaches.
    usual: f32,
    is_new: bool,
}

impl Studio {
    /// Whether it can have expressions. The demo arm has no file for them.
    pub fn can_express(&self) -> bool {
        self.document.is_some() && !self.is_shaping()
    }

    /// Every expression, and how much of it there is.
    pub fn expressions(&self) -> Vec<(Arc<str>, f32)> {
        let all = self.armature.expressions().iter();
        let share = |name: &str| {
            let [left, right] = self.pose.expressed(name);
            left.max(right)
        };
        all.map(|own| (own.name.clone(), share(&own.name)))
            .collect()
    }

    /// The expression that is being made or changed. Whatever is posed goes into it.
    pub fn shaped(&self) -> Option<&Arc<str>> {
        self.pose.shaped()
    }

    /// Shows this much of an expression, from 0 to 1. Finish with
    /// [`face_release`](Self::face_release).
    pub fn express(&mut self, name: &str, share: f32) {
        self.stop_playing();
        if !self.in_hand.has::<FaceGrab>() {
            self.hold_face(Vec::new());
        }
        // What the hand cannot tell from nothing is nothing.
        let share = if share < 0.01 { 0.0 } else { share.min(1.0) };
        self.pose.express(name, share);
        self.repose();
    }

    /// Adds an expression that does nothing yet, and starts to [make](Self::shaped) it.
    /// Returns false if the name is taken or cannot be in the creature's file.
    pub fn new_expression(&mut self, name: &str) -> bool {
        self.finish_expression();
        let first = self.undo.steps();
        let expression = Expression {
            name: name.into(),
            ..Expression::default()
        };
        if self.armature.expression(name).is_some() {
            return false;
        }
        let pose = self.pose.clone();
        let is_done = self.edit_file(|document| document.set_expression(&expression), &pose);
        if is_done {
            self.expressed_from = first;
            self.start_shaping(name);
        }
        is_done
    }

    /// Starts to change an expression by posing.
    pub fn edit_expression(&mut self, name: &str) {
        self.finish_expression();
        let before = self.pose.clone();
        if self.armature.expression(name).is_some() {
            self.expressed_from = self.undo.steps();
            self.start_shaping(name);
            let change = Change::Pose(before);
            self.did(change);
        }
    }

    fn start_shaping(&mut self, name: &str) {
        self.posed_before = Some((self.armature.clone(), self.pose.clone()));
        self.pose = shaping(&self.armature, name);
        self.tug_in_hand = None;
        self.repose();
    }

    /// Goes back to the pose from before an expression was made, and shows all of the
    /// expression in that.
    pub fn finish_expression(&mut self) {
        self.stop_playing();
        let Some(name) = self.shaped().cloned() else {
            return;
        };
        let mut pose = self.pose_apart();
        pose.express(&name, 1.0);
        let before = std::mem::replace(&mut self.pose, pose);
        self.posed_before = None;
        self.tug_in_hand = None;
        self.did(Change::Pose(before));
        self.repose();
    }

    /// Puts everything back to how it was before an expression was made or changed.
    pub fn cancel_expression(&mut self) {
        self.stop_playing();
        self.drop_joint();
        while self.shaped().is_some() && self.undo.steps() > self.expressed_from {
            self.undo();
        }
        self.undo.forget_undone();
        self.posed_before = None;
        self.tug_in_hand = None;
    }

    /// The pose that the creature has apart from an expression that is being made.
    pub(super) fn pose_apart(&self) -> Pose {
        let pose = self.resting.as_ref().unwrap_or(&self.pose);
        match &self.posed_before {
            _ if pose.shaped().is_none() => pose.clone(),
            Some((body, pose)) => pose.carried(body, &self.armature),
            None => Pose::default(),
        }
    }

    /// Returns false if the new name is taken or cannot be in the creature's file.
    pub fn rename_expression(&mut self, old: &str, new: &str) -> bool {
        self.stop_playing();
        let mut pose = self.pose.clone();
        let is_shaped = pose.shaped().is_some_and(|shaped| **shaped == *old);
        let shares = pose.expressed(old);
        if !self.edit_file(|document| document.rename_expression(old, new), &pose) {
            return false;
        }
        self.fit_moves(|stance| {
            for (name, _) in &mut stance.expressions {
                if *name == *old {
                    *name = new.to_owned();
                }
            }
        });
        pose.express(old, 0.0).express_sides(new, shares);
        if is_shaped {
            pose.shape(Some(new));
        }
        self.pose = pose;
        self.repose();
        true
    }

    /// Takes an expression out of the creature. Returns false if it comes from another one.
    pub fn delete_expression(&mut self, name: &str) -> bool {
        self.stop_playing();
        let before = self.pose.clone();
        let is_shaped = before.shaped().is_some_and(|shaped| **shaped == *name);
        let is_gone = self.edit_file(|document| document.delete_expression(name), &before);
        if is_gone && is_shaped {
            let pose = self.posed_before.take();
            let pose = pose.map(|(body, pose)| pose.carried(&body, &self.armature));
            self.pose = pose.unwrap_or_default();
            self.repose();
        }
        is_gone
    }

    /// Changes the creature's file and builds it again, as one step to undo back to `pose`.
    fn edit_file(
        &mut self,
        edit: impl FnOnce(&mut flesh_creature::Document) -> bool,
        pose: &Pose,
    ) -> bool {
        let before = self.body();
        let Some(document) = &mut self.document else {
            return false;
        };
        document.cancel();
        if !edit(document) {
            document.cancel();
            return false;
        }
        let steps = document.steps();
        document.release();
        // The file rounds, so it can say the same as before. A step to undo for that would take
        // back one step too many of the file, and leave the creature behind it.
        if document.steps() == steps {
            return false;
        }
        let Some(armature) = document.build().armature else {
            return false;
        };
        self.pose = self.pose.carried(&self.armature, &armature);
        self.armature = armature;
        let change = Change::Bones(before, pose.clone(), self.strokes.clone());
        self.did(change);
        self.repose();
        true
    }

    /// Makes one step to undo of what was posed since `before`. While an expression is being
    /// made, that goes into it.
    pub(super) fn note_pose(&mut self, before: Pose) {
        let name = self.shaped().cloned();
        let made = name.map(|name| self.shown_expression(name));
        let old = made
            .as_ref()
            .and_then(|made| self.armature.expression(&made.name));
        if let (Some(made), Some(old)) = (made, old)
            && made != *old
        {
            self.edit_file(|document| document.set_expression(&made), &before);
            // It only shows what the expression keeps, such as no steps to the side.
            self.pose = shaping(&self.armature, &made.name);
            self.repose();
            return;
        }
        if self.key_pose(&before) {
            return;
        }
        self.did(Change::Pose(before));
    }

    /// What the pose now says about the expression that is being made.
    fn shown_expression(&self, name: Arc<str>) -> Expression {
        let joints = self.armature.joints(&self.pose).into_iter();
        let bends = joints.map(|(joint, _)| {
            let bend = self.pose.rotation(joint);
            (self.armature.name(joint).into(), bend)
        });
        let is_bent = |(_, bend): &(Arc<str>, Quat)| bend.angle_between(Quat::IDENTITY) > 1e-3;
        Expression {
            name,
            openings: self.pose.openings().to_vec(),
            bends: bends.filter(is_bent).collect(),
        }
    }

    /// Whether a drag takes hold of skin wherever it starts, and not of jaws, lids and limbs.
    pub fn pulls_skin(&self) -> bool {
        self.pulls_skin
    }

    pub fn set_pulls_skin(&mut self, pulls_skin: bool) {
        self.pulls_skin = pulls_skin;
    }

    /// Whether a drag from there would pull at the skin.
    pub fn is_on_tug(&self, camera: &OrbitCamera, ray: Vec3) -> bool {
        self.skin_to_pull(camera, ray).is_some()
    }

    /// The skin that a drag from there would pull at.
    pub fn skin_under(&self, camera: &OrbitCamera, ray: Vec3) -> Option<Vec3> {
        self.skin_to_pull(camera, ray).map(|[_, skin]| skin)
    }

    /// What a ray hits, and the skin that a drag from there pulls at.
    fn skin_to_pull(&self, camera: &OrbitCamera, ray: Vec3) -> Option<[Vec3; 2]> {
        self.shaped()?;
        let hit = self.seen().raycast(camera.eye(), ray)?;
        if let Some(lip) = self.lip_over(camera, hit) {
            return Some([hit, lip]);
        }
        if self.flesh().eye_at(hit).is_some() || self.flesh().is_hard_at(hit) {
            return None;
        }
        if self.pulls_skin {
            return Some([hit; 2]);
        }
        if self.eye_under(camera.eye(), ray).is_some() {
            return None;
        }
        // Limbs bend, unless one of them carries a face.
        let head = self.flesh().head_at(hit)?;
        let is_on_jaw = head
            .mouth
            .is_some_and(|mouth| mouth.is_on_jaw(head.inside(hit)));
        let is_on_lip = || {
            let at = head.shut_at(self.flesh().untugged(hit));
            let [behind, above] = head.mouth.unwrap_or_default().from_lips(at);
            // Below that, most of the jaw is left to take hold of.
            let chin = at.y - above + head.map.skin(at.z, 1.0);
            behind > -LIP && above.abs() < (LIP_SHARE * chin).clamp(0.5 * LIP, LIP)
        };
        (!is_on_jaw || is_on_lip()).then_some([hit; 2])
    }

    /// The upper lip over the tooth that is at `hit`. Whoever takes hold of one means the lip,
    /// which is thin and right beside it.
    fn lip_over(&self, camera: &OrbitCamera, hit: Vec3) -> Option<Vec3> {
        /// How far up to look for it, relative to the length of the head.
        const FAR: f32 = 0.2;
        const STEPS: usize = 20;
        let mut heads = self.flesh().heads().iter();
        let (head, tooth) = heads.find_map(|head| Some((head, head.tooth_at(hit)?)))?;
        if tooth.is_lower {
            return None;
        }
        let up = head.posed.turn * Vec3::Y * (FAR * head.posed.length);
        (1..=STEPS).find_map(|step| {
            let aim = hit + up * (step as f32 / STEPS as f32) - camera.eye();
            let lip = self.seen().raycast(camera.eye(), aim.normalize())?;
            let is_skin = !self.flesh().is_hard_at(lip) && head.tooth_at(lip).is_none();
            let is_near = lip.distance(hit) < 1.5 * FAR * head.posed.length;
            (is_skin && is_near && head.in_mouth(lip) <= 0.0).then_some(lip)
        })
    }

    /// Takes hold of the skin under a ray, for the expression that is being made. Returns
    /// false if something else is there.
    pub fn tug_press(&mut self, camera: &OrbitCamera, ray: Vec3) -> bool {
        let hit = self.skin_to_pull(camera, ray);
        let name = self.shaped().cloned();
        let new = name.zip(hit);
        let new = new
            .and_then(|(name, [hit, skin])| Some((Tug::on("new", name, self.flesh(), skin)?, hit)));
        let Some((mut new, hit)) = new else {
            return false;
        };
        let usual = new.reach;
        if self.mirror && self.is_middle(&new) {
            new.at.x = 0.0;
        }
        let own = self.armature.tugs().iter();
        let near = own.filter(|tug| tug.of == new.of && tug.meets(&new, self.flesh()));
        let away = |tug: &&Tug| tug.at.distance(new.at);
        let near = near.min_by(|a, b| away(a).total_cmp(&away(b))).cloned();
        self.tug_in_hand = near.as_ref().map(|tug| tug.name.clone());
        let [_, _, facing] = camera.axes();
        self.take_hold(TugGrab {
            before: self.body(),
            flesh: self.flesh().clone(),
            hit,
            facing,
            is_new: near.is_none(),
            tug: near.unwrap_or(new),
            by: Vec3::ZERO,
            usual,
        });
        true
    }

    /// The pull on the other side that goes along with this one, if the mirror is on.
    fn other_tug(&self, name: &str) -> Option<Arc<str>> {
        let twin = twin_name(name).filter(|_| self.mirror)?;
        let mut tugs = self.armature.tugs().iter();
        tugs.find(|tug| *tug.name == *twin)
            .map(|tug| tug.name.clone())
    }

    fn is_middle(&self, tug: &Tug) -> bool {
        let home = self.armature.find(&tug.home);
        home.is_some_and(|home| self.armature.is_in_middle(home))
            && tug.at.x.abs() < MIDDLE * tug.reach
    }

    /// Pulls the skin in hand to a ray.
    pub fn tug_drag(&mut self, origin: Vec3, ray: Vec3) {
        let Some(mut grab) = self.in_hand.take::<TugGrab>() else {
            return;
        };
        let ahead = (grab.hit - origin).dot(grab.facing) / ray.dot(grab.facing);
        if ahead > 0.0 && ahead.is_finite() {
            grab.by = origin + ray * ahead - grab.hit;
            self.show_tug(&grab);
        }
        self.take_hold(grab);
    }

    /// Takes more or less of the skin around along.
    pub fn tug_wheel(&mut self, factor: f32) {
        let Some(mut grab) = self.in_hand.take::<TugGrab>() else {
            return;
        };
        let [least, most] = REACHES.map(|reach| reach * grab.usual);
        grab.tug.reach = (grab.tug.reach * factor).clamp(least, most);
        self.show_tug(&grab);
        self.take_hold(grab);
    }

    /// Puts the pull in hand on the body as it was before, and its twin if the mirror is on.
    fn show_tug(&mut self, grab: &TugGrab) {
        let Some(mut tug) = grab.tug.pulled(&grab.flesh, grab.by) else {
            return;
        };
        let body = &grab.before.armature;
        if self.mirror && tug.at.x == 0.0 {
            tug.pull.x = 0.0;
        }
        let twin = tug.twin(body).filter(|_| self.mirror);
        let own = (!grab.is_new).then(|| grab.tug.name.clone());
        let twin_name = own.as_ref().and_then(|name| self.other_tug(name));
        let Some(document) = &mut self.document else {
            return;
        };
        document.cancel();
        let is_done = if own.is_some() {
            let is_done = document.set_tug(&tug);
            if let Some((twin, name)) = twin.zip(twin_name) {
                document.also(|document| document.set_tug(&Tug { name, ..twin }));
            }
            is_done
        } else {
            let side = Side::of(&tug.home).unwrap_or(if tug.at.x > 0.0 {
                Side::Left
            } else {
                Side::Right
            });
            let called = match twin {
                Some(_) => Called::On(side),
                None => Called::Alone,
            };
            let name = document.add_tug(&tug, called);
            if let Some((twin, name)) = twin.zip(name.as_ref()) {
                document.also(|document| document.add_tug(&twin, Called::TwinOf(name)));
            }
            self.tug_in_hand = name.as_deref().map(Arc::from);
            name.is_some()
        };
        let armature = document.build().armature;
        if let Some(armature) = armature.filter(|_| is_done) {
            self.armature = armature;
            self.repose();
        }
    }

    /// Lets go of the skin, as one step to undo.
    pub fn tug_release(&mut self) {
        let Some(grab) = self.in_hand.take::<TugGrab>() else {
            return;
        };
        let Some(document) = &mut self.document else {
            return;
        };
        if self.armature.tugs() == grab.before.armature.tugs() {
            document.cancel();
            return;
        }
        document.release();
        let change = Change::Shape(grab.before);
        self.did(change);
    }

    /// Where the pulls of the expression that is being made have taken the skin, and whether
    /// each was in hand last.
    pub fn tug_dots(&self) -> Vec<(Vec3, bool)> {
        let name = self.shaped();
        let tugs = self.armature.tugs().iter();
        let own = tugs.filter(|tug| Some(&tug.of) == name);
        own.filter_map(|tug| {
            let is_picked = self.tug_in_hand.as_ref() == Some(&tug.name);
            Some((tug.tip(self.flesh())?, is_picked))
        })
        .collect()
    }

    /// The pull that was in hand last.
    pub fn picked_tug(&self) -> Option<&Arc<str>> {
        let picked = self.tug_in_hand.as_ref()?;
        let mut tugs = self.armature.tugs().iter();
        let tug = tugs.find(|tug| tug.name == *picked)?;
        (Some(&tug.of) == self.shaped()).then_some(&tug.name)
    }

    /// Lets the skin go back that was in hand last, on both sides if the mirror is on.
    pub fn delete_tug(&mut self) -> bool {
        let Some(name) = self.picked_tug().cloned() else {
            return false;
        };
        let twin = self.other_tug(&name);
        let pose = self.pose.clone();
        let edit = |document: &mut flesh_creature::Document| {
            let is_gone = document.delete_tug(&name);
            if let Some(twin) = twin {
                document.also(|document| document.delete_tug(&twin));
            }
            is_gone
        };
        self.tug_in_hand = None;
        self.edit_file(edit, &pose)
    }
}

/// All of one expression and nothing else, to change it.
fn shaping(body: &Armature, name: &str) -> Pose {
    let mut pose = Pose::default();
    if let Some(expression) = body.expression(name) {
        for (name, to) in &expression.openings {
            pose.open(name, Some(*to));
        }
        for (name, bend) in &expression.bends {
            if let Some(joint) = body.find(name) {
                pose.bend(joint, *bend);
            }
        }
    }
    pose.shape(Some(name));
    pose
}

#[cfg(test)]
mod tests {
    use flesh_creature::Document;

    use super::*;

    const DEER: &str = include_str!("../../../flesh-creature/pieces/deer.flesh");

    /// The file rounds bends, so a hair's breadth of a drag leaves it as it was.
    #[test]
    fn what_the_file_does_not_show_is_no_step_to_undo() {
        let mut studio = crate::shelf::Creature::demo().studio;
        let start = studio.contents();
        let thumb = studio.handles[studio.handle_named("thumb.1").unwrap()].joint;
        let bend = |studio: &mut Studio, angle: f32| {
            let before = studio.pose.clone();
            studio.pose.bend(thumb, Quat::from_rotation_x(angle));
            studio.note_pose(before);
        };
        assert!(studio.new_expression("fist"));
        bend(&mut studio, 0.5);
        let bent = studio.contents();
        let steps = studio.undo.steps();
        bend(&mut studio, 0.50001);
        assert!(studio.contents() == bent);
        assert_eq!(studio.undo.steps(), steps);

        studio.cancel_expression();
        assert!(studio.contents() == start);
        assert!(!studio.can_undo() && !studio.can_redo());
        studio.redo();
        assert!(studio.contents() == start);
    }

    #[test]
    fn a_snarl_is_made_by_dragging_a_face() {
        let folder = std::env::temp_dir().join(format!("flesh-snarl-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("deer.flesh");
        let deer = DEER.replacen("head face {", "head face {\n      export = mask", 1);
        std::fs::write(&path, deer).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        studio.set_mirror(true);
        let text = |studio: &Studio| studio.document.as_ref().unwrap().text();
        let mut camera = OrbitCamera::framing(studio.flesh.bounding_sphere());
        (camera.yaw, camera.pitch) = (std::f32::consts::FRAC_PI_2, 0.0);
        let place = studio.flesh.heads()[0].posed;
        let at = |up: f32, along: f32| {
            let p = place.origin + place.turn * Vec3::new(0.0, up, along) * place.length;
            let [x, y] = camera.locate(p);
            camera.ray(x, y)
        };
        assert!(studio.jaw_press(&camera, at(-0.05, 0.75)));
        studio.jaw_release();
        let open = |studio: &Studio| studio.flesh.heads()[0].mouth.unwrap().open;
        let rest = open(&studio);
        // Something else is posed already, which has to survive.
        let snout = studio.handle_named("snout.1").unwrap();
        let joint = studio.handles[snout].joint;
        let nod = Quat::from_rotation_x(0.2);
        studio.pose.bend(joint, nod);
        studio.repose();
        studio.pose.bend(joint, Quat::IDENTITY);
        studio.repose();
        let plain = text(&studio);

        assert!(!studio.is_on_tug(&camera, at(0.1, 0.8)));
        assert!(studio.new_expression("noseSneer"));
        assert!(!studio.new_expression("noseSneer"));
        studio.edit_expression("noseSneer");

        // A tooth takes its lip along, and not the snout.
        let head = &studio.flesh.heads()[0];
        let upper = head.teeth.iter().filter(|tooth| !tooth.is_lower);
        let sides = [Vec3::ONE, Vec3::new(-1.0, 1.0, 1.0)];
        let mut aims = upper.flat_map(|tooth| sides.map(|side| tooth.at(0.6).0 * side));
        let to_tooth = aims.find_map(|at| {
            let ray = (head.posed.outside(at) - camera.eye()).normalize();
            let hit = studio.flesh.raycast(camera.eye(), ray)?;
            let tooth = head.tooth_at(hit)?;
            (!tooth.is_lower).then_some(ray)
        });
        let to_tooth = to_tooth.unwrap();
        let hit = studio.flesh.raycast(camera.eye(), to_tooth).unwrap();
        assert!(head.tooth_at(hit).is_some_and(|tooth| !tooth.is_lower));
        let [_, lip] = studio.skin_to_pull(&camera, to_tooth).unwrap();
        assert!(head.tooth_at(lip).is_none() && head.in_mouth(lip) <= 0.0);
        assert!(lip.y > hit.y && lip.distance(hit) < 0.15 * head.posed.length);

        // The lip is a thin edge, and the rest of the jaw is the jaw.
        let lip = head.mouth.unwrap();
        let along = (0..200).map(|i| -0.001 * i as f32);
        let below = along
            .filter(|up| studio.is_on_tug(&camera, at(*up, 0.75)))
            .last();
        let chin = -head.map.skin(0.75, 1.0);
        let left = below.unwrap_or(0.0) - chin;
        assert!(left > 0.4 * -chin, "{below:?} {chin} {lip:?}");

        // The jaw opens, and that goes into it.
        assert!(!studio.tug_press(&camera, at(-0.12, 0.6)));
        assert!(studio.face_press(&camera, at(-0.12, 0.6)));
        studio.face_drag(camera.eye(), at(-0.3, 0.6));
        studio.face_release();
        let snarl = |studio: &Studio| studio.armature.expression("noseSneer").unwrap().clone();
        let jaw = snarl(&studio).openings[0].1;
        assert!(jaw > rest + 0.1 && (open(&studio) - jaw).abs() < 1e-3);

        // Skin above the lip comes up, on both sides, in one step.
        assert!(studio.tug_press(&camera, at(0.08, 0.75)));
        studio.tug_drag(camera.eye(), at(0.1, 0.75));
        studio.tug_wheel(0.8);
        studio.tug_drag(camera.eye(), at(0.12, 0.75));
        studio.tug_release();
        let [a, b] = studio.armature.tugs() else {
            panic!("{:?}", studio.armature.tugs());
        };
        assert!(a.pull.y > 0.02 && a.at.x * b.at.x < 0.0, "{a:?} {b:?}");
        assert!((a.at.x + b.at.x).abs() < 2e-3 && (a.reach - 0.16).abs() < 1e-3);
        assert_eq!(studio.tug_dots().len(), 2);
        // Held there again, it is the same one.
        let up = a.pull.y;
        assert!(studio.tug_press(&camera, at(0.12, 0.75)));
        studio.tug_drag(camera.eye(), at(0.13, 0.75));
        studio.tug_release();
        assert_eq!(studio.armature.tugs().len(), 2);
        let [a, b] = studio.armature.tugs() else {
            panic!("a pull got lost");
        };
        assert!(a.pull.y > up && (a.pull.y - b.pull.y).abs() < 1e-3);
        studio.undo();
        assert_eq!(studio.armature.tugs()[0].pull.y, up);
        studio.redo();

        // What is saved now is the pose without it.
        assert!(studio.carving().openings.is_empty());
        studio.finish_expression();
        assert!(studio.shaped().is_none());
        assert_eq!(studio.expressions(), [("noseSneer".into(), 1.0)]);
        assert!((open(&studio) - jaw).abs() < 1e-3);
        assert_eq!(studio.flesh.tugs().len(), 2);
        // A head can go out of sight on its own, with its eyes and what pulls at its lips.
        assert_eq!(studio.export_groups(), [("mask".into(), 1)]);
        assert!(studio.hide_group("mask", true));
        let seen = studio.seen();
        assert!(seen.heads().is_empty() && seen.eyes().is_empty());
        assert!(!seen.parts().is_empty() && seen.tugs().iter().all(|tug| tug.lip.is_none()));
        let brow = place.origin + place.turn * Vec3::new(0.0, 0.1, 0.4) * place.length;
        assert!(seen.distance(brow).value > studio.flesh.distance(brow).value + 0.01);
        assert!(studio.hide_group("mask", false) && studio.seen().heads().len() == 1);
        // The slider plays it, as one step.
        studio.express("noseSneer", 0.2);
        studio.express("noseSneer", 0.5);
        studio.face_release();
        assert!((open(&studio) - 0.5 * (rest + jaw)).abs() < 1e-3);
        studio.play(0.5, 1.0);
        assert!((open(&studio) - (rest + 0.25 * (jaw - rest))).abs() < 1e-3);
        studio.stop_playing();
        studio.save().unwrap();
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert_eq!(again.expressions(), [("noseSneer".into(), 0.5)]);
        assert_eq!(open(&again), open(&studio));

        // Second thoughts leave nothing behind.
        let before = text(&studio);
        studio.edit_expression("noseSneer");
        assert!(studio.tug_press(&camera, at(0.12, 0.75)));
        studio.tug_drag(camera.eye(), at(0.09, 0.75));
        studio.tug_release();
        assert!(studio.shaped().is_some() && text(&studio) != before);
        studio.cancel_expression();
        assert!(studio.shaped().is_none() && text(&studio) == before);
        assert_eq!(studio.expressions(), [("noseSneer".into(), 0.5)]);

        // Another name takes all of it along.
        assert!(!studio.rename_expression("noseSneer", "snout"));
        assert!(studio.rename_expression("noseSneer", "snarl"));
        assert_eq!(studio.expressions(), [("snarl".into(), 0.5)]);
        assert_eq!(studio.flesh.tugs().len(), 2);
        studio.edit_expression("snarl");
        assert!(studio.tug_press(&camera, at(0.12, 0.75)));
        studio.tug_release();
        assert!(studio.delete_tug());
        assert!(studio.armature.tugs().is_empty());
        assert!(studio.delete_expression("snarl"));
        assert!(studio.shaped().is_none() && studio.expressions().is_empty());
        while studio.can_undo() && text(&studio) != plain {
            studio.undo();
        }
        assert_eq!(text(&studio), plain);
        while studio.can_redo() {
            studio.redo();
        }
        assert!(studio.expressions().is_empty());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
