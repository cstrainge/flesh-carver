//! Splitting a limb in two along its length.

use std::sync::Arc;

use flesh_creature::{Cleave, Cleft};
use flesh_kernel::{Brush, Field, Pose, Quat, Scar, Vec3, mirrored};

use super::{Body, Dial, Studio, own_points};

/// How far the halves go apart at first, compared with how long they are.
const SPREAD: f32 = 0.25;

/// The limb that was split last, while its dials still work.
pub(super) struct Split {
    before: Body,
    pose: Pose,
    strokes: Vec<Vec<Scar>>,
    joint: Arc<str>,
    /// Along the limb, and across the cut before it is turned.
    axis: Vec3,
    across: Vec3,
    spread: f32,
    /// How far the cut is turned around the limb, in degrees.
    turn: f32,
    /// Each joint that is there twice now, and its copy.
    copies: Vec<(String, String)>,
    /// How many steps there were to undo right after it.
    steps: usize,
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
    /// on it is shared out. It is one step to undo. Returns why, if that cannot be done.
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
        if self.mirror && !has_twin && off(handle).max(off(next)) < 1e-3 {
            return Err("This one is in the middle. Turn Mirror off to split it.");
        }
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
            joint,
            spread: SPREAD,
            turn: 0.0,
            copies: Vec::new(),
            steps: 0,
            is_tuned: false,
        };
        if !self.lay_split(&mut split) {
            return Err(FAILED);
        }
        self.keep_split(&mut split);
        self.split = Some(split);
        Ok(())
    }

    /// Whether the dials are for the limb that was split last, if this joint is where that
    /// was.
    pub fn tunes_split(&self, joint: &str) -> bool {
        let is_last = |split: &Split| split.is_tuned || split.steps == self.changes.len();
        let mut split = self.split.iter();
        split.any(|split| *split.joint == *joint && is_last(split) && self.undone.is_empty())
    }

    pub fn split_dials(&self) -> Vec<Dial> {
        let dial = |label: &str, value, range| Dial {
            label: label.to_owned(),
            value,
            range,
        };
        let dials = self.split.iter().flat_map(|split| {
            [
                dial("Apart", split.spread, [0.0, 1.0]),
                dial("Turn the cut", split.turn, [-90.0, 90.0]),
            ]
        });
        dials.collect()
    }

    pub fn set_split_dial(&mut self, index: usize, value: f32) {
        let Some(mut split) = self.split.take() else {
            return;
        };
        if !split.is_tuned {
            self.undo();
            self.undone.clear();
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
        split.steps = self.changes.len();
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

    fn try_split(&mut self, split: &Split) -> Option<Vec<(String, String)>> {
        let turn = Quat::from_axis_angle(split.axis, split.turn.to_radians());
        let twin = self.other(&split.joint);
        let document = self.document.as_mut()?;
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
        let built = document.build();
        let points = own_points(&built);
        let armature = built.armature?;
        let old = split.before.armature.compile().ok()?;

        let mut twice = Vec::new();
        let mut pose = split.pose.carried(&split.before.armature, &armature);
        for (joint, _) in split.before.armature.joints(&split.pose) {
            let name = split.before.armature.name(joint);
            let mut copies = clefts.iter().filter_map(|cleft| cleft.copy_of(name));
            if let Some(copy) = copies.find_map(|name| armature.find(&name)) {
                twice.push((name.to_owned(), armature.name(copy).to_owned()));
                pose.bend(copy, split.pose.rotation(joint));
                pose.glide(copy, split.pose.glided(joint));
            }
        }
        self.pose = pose;
        self.strokes = split.strokes.clone();
        for stroke in &mut self.strokes {
            for cleft in &clefts {
                let shared = stroke.iter().flat_map(|scar| shared_out(scar, &old, cleft));
                *stroke = shared.collect();
            }
        }
        self.set_body(Body { armature, points });
        Some(twice)
    }
}

/// The pieces of a stroke on the halves of a limb, each on the bones of its half.
fn shared_out(scar: &Scar, old: &Field, cleft: &Cleft) -> Vec<Scar> {
    let places = scar.places(old);
    let is_new = |i: usize| {
        let anchors = scar.points()[i].iter();
        let most = anchors.max_by(|a, b| a.weight.total_cmp(&b.weight));
        let side = most
            .zip(places[i])
            .and_then(|(most, p)| cleft.is_on_copy(&most.bone, p));
        side == Some(true)
    };
    let mut sides: Vec<bool> = (0..places.len()).map(is_new).collect();
    // A pull goes where it took hold.
    if let (Some((Brush::Move, _)), Some(first)) = (scar.brush(), sides.first().copied()) {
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
