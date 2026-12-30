//! Going down into the body, to work on what is under the skin.
//!
//! On the bones, what the studio has for [`flesh`](Studio::flesh) are the bones, and its clay is
//! the clay on them. So everything that draws, points at or sculpts flesh does the same with
//! bones, and knows nothing of it.

use std::sync::Arc;

use flesh_creature::Document;
use flesh_kernel::{Armature, Clay, Field, JointId, Pose, Scar, Vec3};

use super::{Handle, Studio, sheets::Sheets, surveys::Surveys};
use crate::{Anatomy, Tool};

/// What can be set about the hard bone at a joint.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum BoneDial {
    /// Next to how thick the flesh is there.
    Thickness(f32),
    /// Wide and flat above 1, and deep and narrow below.
    Width(f32),
    /// Into how many the bones of the limb are divided.
    Segments(usize),
}

impl Studio {
    /// How deep down in the body the work is.
    pub fn depth(&self) -> Anatomy {
        self.depth
    }

    /// Goes down into the body, or back out. This changes what shows and what can be worked on,
    /// and nothing about the creature. Returns whether it was somewhere else before.
    pub fn set_depth(&mut self, depth: Anatomy) -> bool {
        if depth == self.depth {
            return false;
        }
        if self.is_sculpting() {
            self.sculpt_release();
        }
        self.drop_stroke();
        let was_in_bones = self.is_in_bones();
        self.depth = depth;
        if was_in_bones != self.is_in_bones() {
            // What is under way is for the other clay.
            self.remake = None;
            self.sheets = Sheets::default();
            self.in_one.clear();
            self.surveys = Surveys::default();
            let next = self.aside.take();
            let next = next.unwrap_or_else(|| Arc::new(Clay::new(self.resting_shape())));
            self.aside = Some(std::mem::replace(&mut self.clay, next));
        }
        self.repose();
        true
    }

    /// Whether the bones are what shows, and not the flesh.
    pub fn is_in_bones(&self) -> bool {
        self.depth.is_bare()
    }

    /// Whether there is anything of this on the creature.
    pub fn has(&self, what: Anatomy) -> bool {
        match what {
            Anatomy::Rig | Anatomy::Bones | Anatomy::Skin => true,
            Anatomy::Muscles => {
                !self.armature.straps().is_empty()
                    || self
                        .points
                        .iter()
                        .any(|joint| self.armature.is_belly(*joint))
            }
            Anatomy::Fat => self.fat() != 0.0,
            Anatomy::Hair => self.strokes.iter().flatten().any(|s| s.hair().is_some()),
            Anatomy::Guts | Anatomy::Cartilage | Anatomy::Clothes => false,
        }
    }

    /// What can be set about the hard bone at a handle. `None` unless the work is on the bones, or
    /// if there is only a solid shape there.
    pub fn bone_dials(&self, handle: usize) -> Option<[BoneDial; 3]> {
        let joint = self.handles[handle].joint;
        if !self.is_in_bones() || self.armature.is_solid(joint) {
            return None;
        }
        Some([
            BoneDial::Thickness(self.armature.core(joint)),
            BoneDial::Width(self.armature.joint_at_rest(joint).core_aspect),
            BoneDial::Segments(self.armature.segments(self.bone_limb(joint)).len().max(1)),
        ])
    }

    fn bone_limb(&self, joint: JointId) -> &str {
        let name = self.armature.name(joint);
        name.split_once('.').map_or(name, |(limb, _)| limb)
    }

    /// Changes the hard bone at a handle. Returns false if the creature's file keeps it from
    /// changing. Finish with [`drop_joint`](Self::drop_joint).
    pub fn shape_bone(&mut self, handle: usize, dial: BoneDial) -> bool {
        let Handle { joint, position } = self.handles[handle];
        if self.grab.is_none() {
            self.grab = Some(self.hold(joint, Tool::Stretch, position, Vec3::Z));
        }
        let twin = self.other(self.armature.name(joint));
        let round = |value: f32| (value * 100.0).round() / 100.0;
        if let Some(document) = &mut self.document {
            let shape = |document: &mut Document, joint: &str| match dial {
                BoneDial::Thickness(to) => document.set_core(joint, round(to)),
                BoneDial::Width(to) => document.set_core_aspect(joint, round(to)),
                BoneDial::Segments(count) => document.set_segments(joint, &vec![1.0; count.max(1)]),
            };
            if !shape(document, self.armature.name(joint)) {
                return false;
            }
            if let Some(twin) = twin {
                document.also(|document| shape(document, &twin));
            }
            let Some(armature) = document.build().armature else {
                return false;
            };
            self.armature = armature;
        } else {
            match dial {
                BoneDial::Thickness(to) => self.armature.set_core(joint, Some(to)),
                BoneDial::Width(to) => self.armature.set_core_aspect(joint, to),
                BoneDial::Segments(count) => {
                    let limb = self.bone_limb(joint).to_owned();
                    self.armature.set_segments(&limb, &vec![1.0; count.max(1)]);
                }
            }
        }
        if let Some(grab) = &mut self.grab {
            grab.moved = true;
        }
        if matches!(dial, BoneDial::Segments(_)) {
            self.keep_carving(joint);
        }
        self.repose();
        true
    }

    /// Puts what is sculpted on a limb's bones on the parts that they are divided into now. It
    /// starts from what was there when the drag began, so a long drag wears nothing off.
    fn keep_carving(&mut self, joint: JointId) {
        let name = self.armature.name(joint);
        let limbs = [Some(name.into()), self.other(name)];
        let limbs = limbs.map(|name| name?.split('.').next().map(str::to_owned));
        let is_on = |scar: &Scar| {
            let mut anchors = scar.points().iter().flatten();
            scar.is_in_bone()
                && anchors.any(|anchor| {
                    let limb = anchor.bone.split(['.', '/']).next();
                    limbs.iter().flatten().any(|name| Some(&**name) == limb)
                })
        };
        let Some(grab) = &mut self.grab else {
            return;
        };
        let carved = grab.carved.as_ref().unwrap_or(&self.strokes);
        if !carved.iter().flatten().any(is_on) {
            return;
        }
        let bones = |armature: &Armature| {
            let flesh = armature.compile().ok()?;
            Some(armature.compile_bones(&Pose::default(), &flesh))
        };
        let (Some(old), Some(new)) = (bones(&grab.before.armature), bones(&self.armature)) else {
            return;
        };
        let moved = carved.iter().map(|stroke| {
            let scars = stroke.iter().flat_map(|scar| match is_on(scar) {
                true => scar.moved_over(&old, &new),
                false => vec![scar.clone()],
            });
            scars.collect()
        });
        let moved = moved.collect();
        let before = std::mem::replace(&mut self.strokes, moved);
        grab.carved.get_or_insert(before);
    }

    /// What the clay is on: the flesh at rest, or the bones.
    pub(super) fn resting_shape(&self) -> Field {
        let flesh = self.armature.compile().expect("the armature is valid");
        if self.is_in_bones() {
            return self.armature.compile_bones(&Pose::default(), &flesh);
        }
        flesh
    }

    /// Whether a stroke shapes what the work is on now.
    pub(super) fn is_worked_on(&self, scar: &Scar) -> bool {
        let is_here = scar.is_in_bone() == self.is_in_bones() || self.plate_of(scar).is_some();
        is_here && scar.is_shaping()
    }

    /// The clay on the skin of this creature, wherever the work is.
    pub(super) fn clay_on_skin(&self) -> Arc<Clay> {
        let aside = self.aside.as_ref().filter(|_| self.is_in_bones());
        let Some(clay) = aside else {
            return self.clay_on();
        };
        // All of it, also what is on hidden edit layers.
        let rest = &self.armature.compile().expect("the armature is valid");
        let mut clay = clay.clone();
        if !clay.fits(rest)
            || !clay.holds_all_of(rest, &self.strokes)
            || !clay.is_creased_like(rest, &self.strokes)
        {
            Arc::make_mut(&mut clay).follow(rest, &self.strokes);
        }
        self.worn_on_skin(&clay)
    }
}

#[cfg(test)]
mod tests {
    use flesh_kernel::Brush;

    use super::*;
    use crate::{
        OrbitCamera,
        studio::{
            group::Part,
            sculpt::tests::{beast, stroke},
        },
    };

    fn furthest(studio: &Studio, camera: &OrbitCamera, x: f32, y: f32) -> f32 {
        let hit = studio.seen().raycast(camera.eye(), camera.ray(x, y));
        hit.map_or(f32::INFINITY, |hit| hit.distance(camera.eye()))
    }

    /// Where the middle of the first arm is in the view.
    fn on_arm(studio: &Studio) -> Vec3 {
        let part = studio.flesh().parts().iter().find(|part| {
            let middle = part.posed.start().midpoint(part.posed.end());
            middle.x > 0.1 && !part.is_muscle
        });
        let posed = &part.unwrap().posed;
        posed.start().midpoint(posed.end())
    }

    #[test]
    fn bones_are_sculpted_on_their_own() {
        let (mut studio, camera, path) = beast("bones");
        let at = on_arm(&studio);
        let [x, y] = camera.locate(at);
        let skin = furthest(&studio, &camera, x, y);
        assert!(studio.set_depth(Anatomy::Bones));
        let bone = furthest(&studio, &camera, x, y);
        assert!(bone > skin, "it lies under the skin: {bone} {skin}");
        let before = studio.strokes().len();
        studio.brushes.picked = Brush::Clay;
        stroke(
            &mut studio,
            &camera,
            at - 0.01 * Vec3::X,
            at + 0.01 * Vec3::X,
            false,
        );
        assert_eq!(studio.strokes().len(), before + 1);
        assert!(studio.strokes()[before].iter().all(Scar::is_in_bone));
        // Both arms get it.
        assert_eq!(studio.strokes()[before].len(), 2);
        let sculpted = furthest(&studio, &camera, x, y);
        assert!(sculpted < bone - 1e-4, "{sculpted} {bone}");

        assert!(studio.set_depth(Anatomy::Clothes));
        // The flesh on it goes along some of the way.
        let lifted = furthest(&studio, &camera, x, y);
        assert!(skin - lifted > 1e-5, "{lifted} {skin}");
        assert!(skin - lifted < bone - sculpted, "{lifted} {skin}");
        studio.set_depth(Anatomy::Bones);
        assert!((furthest(&studio, &camera, x, y) - sculpted).abs() < 1e-5);

        studio.save().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains(" bones eases\n"), "{text}");
        let mut again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert!(!again.is_unsaved());
        assert!((furthest(&again, &camera, x, y) - lifted).abs() < 1e-4);
        again.set_depth(Anatomy::Bones);
        assert!((furthest(&again, &camera, x, y) - sculpted).abs() < 1e-4);

        // Another joint next to it leaves it as it is.
        let away = |i: &usize| again.handles()[*i].position.distance(at);
        let mut all: Vec<_> = (0..again.handles().len()).collect();
        all.sort_by(|a, b| away(a).total_cmp(&away(b)));
        assert!(all.into_iter().any(|joint| again.split(joint).is_some()));
        assert!((furthest(&again, &camera, x, y) - sculpted).abs() < 4e-4);

        studio.undo();
        assert!((furthest(&studio, &camera, x, y) - bone).abs() < 1e-5);
        studio.set_depth(Anatomy::Clothes);
        assert!((furthest(&studio, &camera, x, y) - skin).abs() < 1e-5);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn segments_can_be_sculpted_and_are_saved() {
        let (mut studio, camera, path) = beast("vertebrae");
        studio.set_depth(Anatomy::Bones);
        let arm = (0..studio.handles().len()).find(|i| studio.handles()[*i].position.x > 0.15);
        let arm = arm.unwrap();
        assert!(studio.shape_bone(arm, BoneDial::Segments(5)));
        studio.drop_joint();
        let count = |studio: &Studio| {
            let parts = studio.flesh().parts().iter();
            parts.filter(|part| part.name.contains('/')).count()
        };
        assert_eq!(count(&studio), 10, "both arms have five");
        let part = studio.flesh().parts().iter();
        let part = part.filter(|part| part.posed.start().x > 0.1);
        let part = part.filter(|part| part.name.contains('/')).nth(2).unwrap();
        let at = part.posed.start().midpoint(part.posed.end());
        let [x, y] = camera.locate(at);
        let bone = furthest(&studio, &camera, x, y);
        let limb = studio.whole_limb_at(&camera, [x, y]);
        assert_eq!(
            limb,
            Some(Part::Limb("limb_left.0".into())),
            "a click takes the limb"
        );
        studio.brushes.picked = Brush::Clay;
        stroke(
            &mut studio,
            &camera,
            at - 0.005 * Vec3::Y,
            at + 0.005 * Vec3::Y,
            false,
        );
        let last = studio.strokes().last().unwrap();
        assert_eq!(last.len(), 2, "on both arms");
        let sculpted = furthest(&studio, &camera, x, y);
        assert!(sculpted < bone - 1e-4, "{sculpted} {bone}");
        studio.save().unwrap();
        let mut again = Studio::open(Document::open(&path).unwrap()).unwrap();
        again.set_depth(Anatomy::Bones);
        assert!((furthest(&again, &camera, x, y) - sculpted).abs() < 1e-4);

        // A piece on another place, and taking it off again, leave that alone.
        let strokes = again.strokes().to_vec();
        again.set_depth(Anatomy::Clothes);
        again.find_pieces();
        assert!(again.set_piece("claw"));
        let joints = again.handles().len();
        let chest = camera.locate(again.handles()[1].position);
        assert!(again.fan_pull(&camera, chest));
        again.fan_drag(&camera, [chest[0] + 0.02, chest[1] + 0.4]);
        assert!(again.fan_release() && again.handles().len() > joints);
        assert_eq!(again.strokes(), strokes);
        let mut all = 0..again.handles().len();
        let claw = all.find(|i| again.handle_name(*i).contains("claw"));
        assert!(again.delete(claw.unwrap()));
        assert_eq!(again.handles().len(), joints);
        assert_eq!(again.strokes(), strokes);

        // What is sculpted stays where it is, however the bone is divided.
        let (mut plain, _, other) = beast("plain-vertebrae");
        plain.set_depth(Anatomy::Bones);
        let strokes = studio.strokes().to_vec();
        for to in [7, 1, 5] {
            for passing in [3, 9, to] {
                assert!(studio.shape_bone(arm, BoneDial::Segments(passing)));
            }
            studio.drop_joint();
            assert_eq!(count(&studio), if to == 1 { 0 } else { 2 * to });
            assert_eq!(studio.strokes().last().unwrap().len(), 2);
            // What is under it can be thinner now, such as between two segments.
            assert!(plain.shape_bone(arm, BoneDial::Segments(to)));
            plain.drop_joint();
            let now = furthest(&studio, &camera, x, y);
            let lump = furthest(&plain, &camera, x, y) - now;
            let was = bone - sculpted;
            assert!(lump > 0.7 * was, "{to}: {lump} {was}");
            assert!((now - sculpted).abs() < was, "{to}: {now} {sculpted}");
        }
        for _ in 0..3 {
            studio.undo();
        }
        assert_eq!(count(&studio), 10);
        assert_eq!(studio.strokes(), strokes);
        assert!((furthest(&studio, &camera, x, y) - sculpted).abs() < 1e-5);
        studio.redo();
        assert_eq!(count(&studio), 14);
        assert!((furthest(&studio, &camera, x, y) - sculpted).abs() < 1e-3);
        std::fs::remove_dir_all(other.parent().unwrap()).unwrap();
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn tools_and_depths_go_together() {
        for tool in Tool::ALL {
            assert!(tool.works_at(Anatomy::Clothes));
            for depth in Anatomy::ALL {
                assert!(tool.works_at(tool.nearest(depth)));
                assert_eq!(tool.nearest(depth) == depth, tool.works_at(depth));
            }
        }
    }
}
