//! Splitting a limb in two along its length.

use std::sync::Arc;

use flesh_creature::{Cleave, Cleft};
use flesh_kernel::{Field, Pose, Quat, Scar, Vec3, mirrored};

use super::{Body, Dial, Place, Studio, own_points};

/// How far the halves go apart at first, compared with how long they are.
const SPREAD: f32 = 0.25;

/// The limb that was split last, while its dials still work.
pub(super) struct Split {
    before: Body,
    pose: Pose,
    strokes: Vec<Vec<Scar>>,
    joint: Arc<str>,
    /// The joint that the dials are shown for. It is another one if that limb is gone, and
    /// a left and a right one are there instead.
    shown: Arc<str>,
    /// Along the limb, and across the cut before it is turned.
    axis: Vec3,
    across: Vec3,
    /// Whether it is in the middle, and the halves become a left and a right limb.
    is_middle: bool,
    spread: f32,
    /// How far the cut is turned around the limb, in degrees.
    turn: f32,
    /// Each joint that is there twice now, and its copy.
    copies: Vec<(String, String)>,
    /// How many steps there were to undo right after it.
    place: Option<Place>,
    /// Whether a dial is changing it.
    is_tuned: bool,
}

impl Studio {
    /// Whether the limb of a joint can be split in two from there on.
    pub fn can_cleave(&self, handle: usize) -> bool {
        self.document.is_some() && self.grab.is_none() && self.next_joint(handle).is_some()
    }

    fn next_joint(&self, handle: usize) -> Option<usize> {
        let limb = |handle: usize| self.handle_name(handle).rsplit_once('.');
        let (name, point) = limb(handle)?;
        let (root, _) = self
            .armature
            .name(flesh_kernel::Armature::ROOT)
            .split_once('.')?;
        let next = point.parse::<usize>().ok()? + 1;
        (name != root).then(|| self.handle_named(&format!("{name}.{next}")))?
    }

    /// Splits a limb in two from a joint on, and its twin too if the mirror is on. What is
    /// on it is shared out. With the mirror on, one in the middle becomes a pair. It is one
    /// step to undo. Returns why, if that cannot be done.
    pub fn cleave(&mut self, handle: usize) -> Result<(), &'static str> {
        const FAILED: &str = "This limb cannot be split here.";
        let joint: Arc<str> = self.handle_name(handle).into();
        let next = self.next_joint(handle).ok_or(FAILED)?;
        let rest = |handle: usize| {
            self.armature
                .joint_at_rest(self.handles[handle].joint)
                .position
        };
        let off = |handle: usize| (rest(handle).x - self.armature.middle()).abs();
        let has_twin = self.other(&joint).is_some();
        let is_middle = self.mirror && !has_twin && off(handle).max(off(next)) < 1e-3;
        let across = self
            .document
            .as_ref()
            .and_then(|document| document.grain(&joint));
        let mut split = Split {
            before: self.body(),
            pose: self.pose.clone(),
            strokes: self.strokes.clone(),
            axis: (rest(next) - rest(handle)).normalize_or(Vec3::Y),
            across: across.ok_or(FAILED)?,
            is_middle,
            shown: joint.clone(),
            joint,
            spread: SPREAD,
            turn: 0.0,
            copies: Vec::new(),
            place: None,
            is_tuned: false,
        };
        if !self.lay_split(&mut split) {
            return Err(match is_middle {
                true => "This only works with the same on both sides. Turn Mirror off to split it.",
                false => FAILED,
            });
        }
        self.keep_split(&mut split);
        self.split = Some(split);
        Ok(())
    }

    /// Whether the dials are for the limb that was split last, if this joint is where that
    /// was.
    pub fn tunes_split(&self, joint: &str) -> bool {
        let is_last = |split: &Split| split.is_tuned || split.place == Some(self.place());
        let mut split = self.split.iter();
        split.any(|split| *split.shown == *joint && is_last(split) && !self.can_redo())
    }

    /// The joint to go on with after a limb was split.
    pub fn split_joint(&self) -> Option<String> {
        self.split.as_ref().map(|split| split.shown.to_string())
    }

    pub fn split_dials(&self) -> Vec<Dial> {
        let dial = |label: &str, value, range| Dial {
            label: label.to_owned(),
            value,
            range,
        };
        let dials = self.split.iter().flat_map(|split| {
            let apart = dial("Apart", split.spread, [0.0, 1.0]);
            // Halves that mirror each other are cut right down the middle.
            let turn = dial("Turn the cut", split.turn, [-90.0, 90.0]);
            std::iter::once(apart).chain((!split.is_middle).then_some(turn))
        });
        dials.collect()
    }

    pub fn set_split_dial(&mut self, index: usize, value: f32) {
        let Some(mut split) = self.split.take() else {
            return;
        };
        if !split.is_tuned {
            self.undo();
            self.undo.forget_undone();
            split.is_tuned = true;
        }
        let old = (split.spread, split.turn);
        match index {
            0 => split.spread = value,
            _ => split.turn = value,
        }
        if !self.lay_split(&mut split) {
            (split.spread, split.turn) = old;
            self.lay_split(&mut split);
        }
        self.split = Some(split);
    }

    /// Keeps what the dials did. All of it is still one step to undo.
    pub fn finish_split_dial(&mut self) {
        if let Some(mut split) = self.split.take_if(|split| split.is_tuned) {
            self.keep_split(&mut split);
            self.split = Some(split);
        }
    }

    fn keep_split(&mut self, split: &mut Split) {
        if let Some(document) = &mut self.document {
            document.release();
        }
        self.remember_bones(
            split.before.clone(),
            split.pose.clone(),
            split.strokes.clone(),
        );
        let copies = &split.copies;
        self.fit_moves(|stance| {
            for (name, copy) in copies {
                let turn = stance.turns.iter().find(|(turned, _)| turned == name);
                let turn = turn.map(|(_, turn)| (copy.clone(), *turn));
                stance.turns.extend(turn);
                let glide = stance.glides.iter().find(|(moved, _)| moved == name);
                let glide = glide.map(|(_, by)| (copy.clone(), *by));
                stance.glides.extend(glide);
            }
        });
        split.is_tuned = false;
        split.place = Some(self.place());
    }

    /// Splits the limb of the body as it was before.
    fn lay_split(&mut self, split: &mut Split) -> bool {
        self.set_body(split.before.clone());
        self.pose = split.pose.clone();
        self.strokes = split.strokes.clone();
        let done = self.try_split(split);
        if done.is_none()
            && let Some(document) = &mut self.document
        {
            document.cancel();
        }
        self.repose();
        let is_done = done.is_some();
        split.copies = done.unwrap_or_default();
        is_done
    }

    fn try_split(&mut self, split: &mut Split) -> Option<Vec<(String, String)>> {
        let twin = self.other(&split.joint);
        let document = self.document.as_mut()?;
        let clefts = if split.is_middle {
            Vec::from(document.cleave_middle(&split.joint, split.spread)?)
        } else {
            let turn = Quat::from_axis_angle(split.axis, split.turn.to_radians());
            let first = document.cleave(&Cleave {
                joint: &split.joint,
                across: turn * split.across,
                spread: split.spread,
                twin: None,
            })?;
            let mut clefts = vec![first];
            if let Some(twin) = twin {
                let other = document.also(|document| {
                    document.cleave(&Cleave {
                        joint: &twin,
                        across: mirrored(turn * split.across),
                        spread: split.spread,
                        twin: clefts.first(),
                    })
                });
                clefts.push(other?);
            }
            clefts
        };
        let built = document.build();
        let points = own_points(&built);
        let armature = built.armature?;
        let old = split.before.armature.compile().ok()?;

        let mut twice = Vec::new();
        let mut pose = split.pose.carried(&split.before.armature, &armature);
        for (joint, _) in split.before.armature.joints(&split.pose) {
            let name = split.before.armature.name(joint);
            let copies = clefts.iter().filter_map(|cleft| cleft.copy_of(name));
            for copy in copies.filter_map(|name| armature.find(&name)) {
                twice.push((name.to_owned(), armature.name(copy).to_owned()));
                pose.bend(copy, split.pose.rotation(joint));
                pose.glide(copy, split.pose.glided(joint));
            }
        }
        self.pose = pose;
        self.strokes = split.strokes.clone();
        for stroke in &mut self.strokes {
            for cleft in &clefts {
                let shared = stroke
                    .iter()
                    .flat_map(|scar| shared_out(scar, &old, cleft, split.is_middle));
                *stroke = shared.collect();
            }
        }
        if split.is_middle && split.joint.ends_with(".0") {
            let limb = split.joint.split('.').next()?;
            split.shown = clefts.first()?.first(limb)?.into();
        }
        self.set_body(Body { armature, points });
        Some(twice)
    }
}

/// The pieces of a stroke on the halves of a limb, each on the bones of its half. Of a limb
/// in the middle, no bone keeps its name from there on.
fn shared_out(scar: &Scar, old: &Field, cleft: &Cleft, is_middle: bool) -> Vec<Scar> {
    let places = scar.places(old);
    let is_new = |i: usize| {
        let mut anchors = scar.points()[i].iter();
        if is_middle {
            // What is right on the cut goes left.
            let at = places[i].map(|p| p + Vec3::X * 1e-6);
            let is_on = |bone, p| cleft.is_on_copy(bone, p) == Some(true);
            return at.is_some_and(|p| anchors.any(|anchor| is_on(&anchor.bone, p)));
        }
        let most = anchors.max_by(|a, b| a.weight.total_cmp(&b.weight));
        let side = most
            .zip(places[i])
            .and_then(|(most, p)| cleft.is_on_copy(&most.bone, p));
        side == Some(true)
    };
    let mut sides: Vec<bool> = (0..places.len()).map(is_new).collect();
    // A pull goes where it took hold.
    if let (true, Some(first)) = (scar.is_whole_only(), sides.first().copied()) {
        sides.fill(first);
    }
    if !sides.contains(&true) {
        return vec![scar.clone()];
    }
    let mut end = 0;
    let runs = sides.chunk_by(|a, b| a == b).map(|run| {
        let start = end;
        end += run.len();
        let points = scar.points().iter().enumerate().map(|(i, anchors)| {
            let mut anchors = (start..end).contains(&i).then(|| anchors.clone())?;
            if run[0] {
                for anchor in &mut anchors {
                    if let Some(copy) = cleft.copy_of(&anchor.bone) {
                        anchor.bone = copy.into();
                    }
                }
            }
            Some(anchors)
        });
        scar.with_each_point(points)
    });
    runs.filter(Scar::is_visible).collect()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use flesh_creature::Document;

    use super::*;
    use crate::OrbitCamera;

    const TAILED: &str = "creature c { anatomy {
    bone body {
        points = [(0, 0, 0), (0, 0.5, 0)]
        radius = [0.15, 0.12]
        softness = 0.05
    }
    bone tail { parent = body.points[0]
        points = [(0, 0, -0.1), (0, 0, -0.4), (0, 0, -0.7), (0, 0, -1)]
        radius = [0.09, 0.08, 0.07, 0.05]
        softness = 0.05
    }
    bone fin_left { parent = tail.points[3]
        points = [(0.03, 0, 0), (0.2, 0, -0.1)]
        radius = [0.02, 0.01]
    }
    bone fin_right { parent = tail.points[3]
        points = [(-0.03, 0, 0), (-0.2, 0, -0.1)]
        radius = [0.02, 0.01]
    }
    } }";

    fn tailed(name: &str, more: &str) -> Studio {
        let folder = std::env::temp_dir().join(format!("middle-{}-{name}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("c.flesh");
        fs::write(
            &path,
            TAILED.replacen("bone fin_left", &format!("{more}\n    bone fin_left"), 1),
        )
        .unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        studio.set_mirror(true);
        studio
    }

    fn place(studio: &Studio, name: &str) -> Vec3 {
        let joint = studio
            .armature
            .find(name)
            .unwrap_or_else(|| panic!("no {name}"));
        studio.armature.joint_at_rest(joint).position
    }

    fn names(studio: &Studio) -> Vec<String> {
        let mut names: Vec<_> = studio
            .handles()
            .iter()
            .map(|h| studio.armature.name(h.joint).to_owned())
            .collect();
        names.sort();
        names
    }

    /// Whether every joint with a side has a twin where the mirror shows it.
    fn assert_mirrored(studio: &Studio) {
        for name in names(studio) {
            if let Some(twin) = flesh_kernel::twin_name(&name) {
                let off = place(studio, &twin).distance(mirrored(place(studio, &name)));
                assert!(off < 1e-3, "{name} {off}");
            }
        }
    }

    #[test]
    fn a_tail_in_the_middle_becomes_a_left_and_a_right_one() {
        for start in [0, 1] {
            let mut studio = tailed(&format!("tail{start}"), "");
            let before = names(&studio);
            let handle = studio.handle_named(&format!("tail.{start}"));
            let handle = handle.or(studio.handle_named("tail.1")).unwrap();
            assert_eq!(studio.cleave(handle), Ok(()));
            assert_mirrored(&studio);
            let joint = studio.split_joint().unwrap();
            assert!(studio.armature.find(&joint).is_some(), "{joint}");
            assert!(studio.tunes_split(&joint));
            // A cut that is turned would not leave a left and a right.
            assert_eq!(studio.split_dials().len(), 1);
            let tips: Vec<_> = names(&studio)
                .into_iter()
                .filter(|name| name.starts_with("fin"))
                .collect();
            assert_eq!(tips.len(), 4, "each half has its own fin: {tips:?}");
            let near = place(&studio, "fin_left.1").x;
            studio.set_split_dial(0, 0.7);
            studio.finish_split_dial();
            assert!(place(&studio, "fin_left.1").x > near + 0.1);
            assert_mirrored(&studio);

            // They go on as a pair.
            assert!(studio.other("fin_left.1").is_some());
            studio.undo();
            assert_eq!(names(&studio), before);
            assert!(studio.can_cleave(studio.handle_named("tail.1").unwrap()));
        }
    }

    #[test]
    fn a_pose_and_strokes_go_to_both_halves() {
        let mut studio = tailed("pose", "");
        let joint = studio.armature.find("tail.2").unwrap();
        studio.pose.bend(joint, Quat::from_rotation_x(0.6));
        studio.repose();
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        camera.pitch = 1.2;
        studio.set_mirror(false);
        for x in [0.04, -0.04] {
            let bone = &studio.flesh.part("tail.1").unwrap().posed;
            let on = 0.5 * (bone.start() + bone.end()) + Vec3::X * x;
            let at = camera.locate(on);
            assert!(studio.sculpt_press(&camera, camera.ray(at[0], at[1]), false, false));
            studio.sculpt_release();
        }
        studio.set_mirror(true);
        let handle = studio.handle_named("tail.1").unwrap();
        assert_eq!(studio.cleave(handle), Ok(()));
        let bones = studio.strokes.iter().flatten().flat_map(Scar::points);
        let bones: Vec<_> = bones.flatten().map(|anchor| &anchor.bone).collect();
        assert!(!bones.is_empty());
        for bone in bones {
            assert!(studio.flesh.part(bone).is_some(), "{bone} is gone");
        }
        let turned = studio.armature.joints(&studio.pose);
        let turned = turned
            .iter()
            .filter(|(joint, _)| studio.pose.rotation(*joint).angle_between(Quat::IDENTITY) > 0.5);
        assert_eq!(turned.count(), 2);
    }

    #[test]
    fn what_is_only_on_the_right_is_never_lost() {
        let spike = "bone spike { parent = tail.points[2]
            points = [(-0.05, 0, 0), (-0.3, 0, 0)]
        radius = [0.02, 0.01]
    }\n   ";
        let mut studio = tailed("spike", spike);
        let before = names(&studio);
        let handle = studio.handle_named("tail.1").unwrap();
        assert!(studio.cleave(handle).is_err());
        assert_eq!(names(&studio), before);
        assert!(studio.undo.steps() == 0);
    }
}
