//! What the creature does: its moves, and showing them one frame at a time.
//!
//! While it is on stage, it stands as a move has it at some frame. What the artist poses then
//! becomes a key there, and the pose from before waits until it steps down again.

use std::sync::Arc;

use flesh_kernel::{Move, Pose, Stance};

use super::{Change, Studio};

/// How long a new move is, in frames.
const FRAMES: u32 = 48;

/// Where on which move the creature is.
pub(super) struct Stage {
    pub name: Arc<str>,
    frame: u32,
    /// Whether it is on its way to another frame already.
    pub plays: bool,
}

impl Studio {
    /// Everything it can do.
    pub fn moves(&self) -> &[Move] {
        &self.moves
    }

    pub fn find_move(&self, name: &str) -> Option<&Move> {
        self.moves.iter().find(|it| *it.name == *name)
    }

    pub fn is_on_stage(&self) -> bool {
        self.stage.is_some()
    }

    /// Stands as a move has it at a frame, to look at that and to pose it. A move that does not
    /// exist yet begins with the first key.
    pub fn stand(&mut self, name: &str, frame: u32) {
        self.show_frame(name, frame as f32, 0.0, false);
    }

    /// The same for a moment of a move that is going on, after so many seconds.
    pub fn perform(&mut self, name: &str, frame: f32, seconds: f32) {
        self.show_frame(name, frame, seconds, true);
    }

    fn show_frame(&mut self, name: &str, frame: f32, seconds: f32, plays: bool) {
        let floor = self.standing_on();
        let still = self.resting.get_or_insert_with(|| self.pose.clone());
        let it = self.moves.iter().find(|it| *it.name == *name);
        let pose = it.and_then(|it| it.at(&self.armature, Some(&floor), frame));
        let mut pose = pose.unwrap_or_else(|| still.clone());
        pose.run(seconds);
        self.pose = pose;
        self.stage = Some(Stage {
            name: name.into(),
            frame: frame.round() as u32,
            plays,
        });
        self.take_swing(frame);
        self.repose();
    }

    /// Makes a key of all of how it stands now, as one step to undo. Returns false if it is not
    /// on stage.
    pub fn set_key(&mut self) -> bool {
        let pose = self.pose.clone();
        self.key_pose(&pose)
    }

    /// Has all eyes shut at this frame and open again right after, as one step to undo.
    /// Returns false if there is nothing to shut.
    pub fn blink(&mut self) -> bool {
        let Some(Stage { name, frame, .. }) = &self.stage else {
            return false;
        };
        let (name, frame) = (name.clone(), *frame);
        let floor = self.standing_on();
        let mut moves = self.moves.to_vec();
        let known = moves.iter().position(|it| it.name == name);
        let i = known.unwrap_or_else(|| {
            moves.push(Move::new(&name, FRAMES, true));
            moves.len() - 1
        });
        if moves[i].keys().is_empty() {
            moves[i].set_key(0, Stance::of(&self.armature, &self.pose));
        }
        let blinks = moves[i].blink(&self.armature, Some(&floor), frame);
        if blinks {
            self.note_moves(moves);
            self.stand(&name, frame);
        }
        blinks
    }

    /// Makes a key of what is not as in the pose `before`, which the hand has changed.
    pub(super) fn key_pose(&mut self, before: &Pose) -> bool {
        let Some(Stage { name, frame, .. }) = &self.stage else {
            return false;
        };
        let mut moves = self.moves.to_vec();
        let known = moves.iter().position(|it| it.name == *name);
        let i = known.unwrap_or_else(|| {
            moves.push(Move::new(name, FRAMES, true));
            moves.len() - 1
        });
        if moves[i].keys().is_empty() && *frame > 0 {
            // It has to come from somewhere, or nothing would move.
            moves[i].set_key(0, Stance::of(&self.armature, before));
        }
        let [before, now] = [before, &self.pose].map(|pose| Stance::of(&self.armature, pose));
        let only = now.changes(&before);
        moves[i].hold(*frame, now, only);
        self.note_moves(moves);
        true
    }

    /// Adds a move without any keys, and returns its name.
    pub fn new_move(&mut self) -> Arc<str> {
        let names = (1..).map(|i| format!("move{i}"));
        let mut free = names.filter(|name| self.find_move(name).is_none());
        let name = free.next().unwrap_or_default();
        let mut moves = self.moves.to_vec();
        let new = Move::new(&name, FRAMES, true);
        let name = new.name.clone();
        moves.push(new);
        self.note_moves(moves);
        name
    }

    pub fn delete_move(&mut self, name: &str) {
        let mut moves = self.moves.to_vec();
        moves.retain(|it| *it.name != *name);
        self.note_moves(moves);
    }

    /// Changes a move, as one step to undo. Does nothing if there is none by that name.
    pub fn change_move(&mut self, name: &str, change: impl FnOnce(&mut Move)) {
        let mut moves = self.moves.to_vec();
        if let Some(it) = moves.iter_mut().find(|it| *it.name == *name) {
            change(it);
            self.note_moves(moves);
        }
    }

    fn note_moves(&mut self, moves: Vec<Move>) {
        if moves == *self.moves {
            return;
        }
        let before = std::mem::replace(&mut self.moves, moves.into());
        self.changes
            .push((self.strokes.len(), Change::Moves(before)));
        self.undone.clear();
    }

    /// Lets all moves follow a change to the body. That goes with the last step to undo.
    pub(super) fn fit_moves(&mut self, fit: impl Fn(&mut Stance)) {
        let mut moves = self.moves.to_vec();
        moves.iter_mut().flat_map(Move::stances).for_each(fit);
        if moves == *self.moves {
            return;
        }
        let before = std::mem::replace(&mut self.moves, moves.into());
        if let Some((strokes, last)) = self.changes.pop() {
            let last = Change::WithMoves(Box::new(last), before);
            self.changes.push((strokes, last));
        }
    }
}

#[cfg(test)]
mod tests {
    use flesh_creature::Document;
    use flesh_kernel::{Quat, Vec3};

    use super::*;

    const ARM: &str = "creature arm {
  anatomy {
    bone body {
      points = [(0, 0, 0), (0, 0.4, 0)]
      radius = 0.1
    }
    bone arm {
      parent = body.points[1]
      points = [(0.1, 0, 0), (0.3, 0, 0), (0.6, 0, 0)]
      radius = 0.05
    }
  }
}
";

    fn arm(name: &str) -> Studio {
        open(name, ARM)
    }

    fn open(name: &str, creature: &str) -> Studio {
        let folder = std::env::temp_dir().join(format!("stage-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("arm.flesh");
        std::fs::write(&path, creature).unwrap();
        Studio::open(Document::open(&path).unwrap()).unwrap()
    }

    /// Bends a joint the way a drag does.
    fn bend(studio: &mut Studio, name: &str, angle: f32) {
        let before = studio.pose.clone();
        let joint = studio.armature.find(name).unwrap();
        studio.pose.bend(joint, Quat::from_rotation_z(angle));
        studio.repose();
        studio.note_pose(before);
    }

    fn angle(studio: &Studio, name: &str) -> f32 {
        let joint = studio.armature.find(name).unwrap();
        studio.pose.rotation(joint).to_scaled_axis().z
    }

    #[test]
    fn posing_on_stage_makes_keys_and_leaves_the_still_pose_alone() {
        let mut studio = arm("keys");
        bend(&mut studio, "body.1", 0.2);
        studio.stand("wave", 24);
        bend(&mut studio, "arm.1", 0.8);
        let keys = studio.moves()[0].keys().iter().map(|key| key.frame);
        assert_eq!(keys.collect::<Vec<_>>(), [0, 24]);
        studio.stand("wave", 12);
        assert!((0.2..0.6).contains(&angle(&studio, "arm.1")));
        assert!((angle(&studio, "body.1") - 0.2).abs() < 1e-3);

        // What is saved comes back, and the pose with it.
        studio.save().unwrap();
        studio.stop_playing();
        assert!(!studio.is_on_stage() && !studio.is_unsaved());
        assert_eq!(angle(&studio, "arm.1"), 0.0);
        let path = studio.document.as_ref().unwrap().path().to_owned();
        let mut again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert!(!again.is_unsaved());
        again.stand("wave", 24);
        assert!((angle(&again, "arm.1") - 0.8).abs() < 1e-3);

        studio.undo();
        assert!(studio.moves().is_empty());
        studio.redo();
        assert_eq!(studio.moves()[0].keys().len(), 2);
    }

    #[test]
    fn relaxing_on_stage_is_a_key_too() {
        let mut studio = arm("relax");
        studio.stand("wave", 10);
        bend(&mut studio, "arm.1", 0.8);
        studio.stand("wave", 30);
        studio.relax();
        assert!(studio.is_on_stage());
        assert_eq!(studio.moves()[0].key(30), Some(&Stance::default()));
    }

    #[test]
    fn moves_follow_a_joint_that_gets_another_name() {
        let mut studio = arm("rename");
        studio.stand("wave", 10);
        bend(&mut studio, "arm.1", 0.8);
        studio.stop_playing();
        let handle = studio.handle_named("arm.1").unwrap();
        studio.split(handle).unwrap();
        studio.stand("wave", 10);
        assert!((angle(&studio, "arm.2") - 0.8).abs() < 1e-3);
        assert!(angle(&studio, "arm.1").abs() < 1e-3);
        studio.stop_playing();
        studio.undo();
        studio.stand("wave", 10);
        assert!((angle(&studio, "arm.1") - 0.8).abs() < 1e-3);
        studio.stop_playing();
        studio.redo();
        studio.stand("wave", 10);
        assert!((angle(&studio, "arm.2") - 0.8).abs() < 1e-3);
    }

    const LOOKER: &str = "creature looker {
  anatomy {
    bone neck {
      points = [(0, 0, 0), (0, 0.2, 0), (0, 0.4, 0)]
      radius = 0.08
    }
    eye eye1_left {
      parent = neck.points[1.8]
      toward = (0.4, 0, 1)
      size = 0.02
    }
    eye eye1_right {
      parent = neck.points[1.8]
      toward = (-0.4, 0, 1)
      size = 0.02
    }
  }
}
";

    #[test]
    fn it_looks_at_you_cocks_its_head_and_blinks_once() {
        let mut studio = open("look", LOOKER);
        let path = studio.document.as_ref().unwrap().path().to_owned();
        let lids = |studio: &Studio| {
            let rest = studio.armature.eyes()[0].open;
            ["eye1_left", "eye1_right"].map(|name| studio.pose.opening(name).unwrap_or(rest))
        };
        studio.stand("look", 40);
        bend(&mut studio, "neck.1", 0.6);
        let turns = |studio: &mut Studio| {
            let frames = (0..=40).map(|frame| {
                studio.stand("look", frame);
                angle(studio, "neck.1")
            });
            frames.collect::<Vec<_>>()
        };
        let before = turns(&mut studio);

        // The eyes turn to you while the head is still on its way.
        studio.stand("look", 10);
        let you = Vec3::new(0.1, 0.5, 3.0);
        studio.look_at(you);
        for eye in studio.flesh().eyes() {
            let sight = eye.gaze * Vec3::Z;
            assert!(sight.distance((you - eye.center).normalize()) < 1e-3);
        }
        let gaze = studio.pose.opening("eye1_left.look_front");
        assert!(gaze.is_some_and(|to| to.abs() > 0.1));
        studio.stand("look", 20);
        assert!(studio.blink());
        assert!(lids(&studio).iter().all(|open| *open < 0.01));
        let keys: Vec<_> = studio.moves()[0].keys().iter().map(|k| k.frame).collect();
        assert_eq!(keys, [0, 10, 17, 20, 25, 40]);

        // Neither of these stops the head.
        for (was, now) in before.iter().zip(turns(&mut studio)) {
            assert!((was - now).abs() < 1e-3, "{was} {now}");
        }
        let shut = |studio: &mut Studio| {
            let shut = (0..=400).map(|tenth| {
                studio.perform("look", tenth as f32 / 10.0, 0.0);
                lids(studio)[0] < 0.1
            });
            shut.collect::<Vec<_>>()
        };
        let all = shut(&mut studio);
        let blinks = all.windows(2).filter(|two| !two[0] && two[1]).count();
        assert_eq!(blinks, 1);
        studio.stand("look", 10);
        assert_eq!(studio.pose.opening("eye1_left.look_front"), gaze);

        // All of it is in the file.
        let moves = studio.moves().to_vec();
        studio.save().unwrap();
        let mut again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert!(!again.is_unsaved());
        for (one, other) in moves[0].keys().iter().zip(again.moves()[0].keys()) {
            assert_eq!(one.stance.only, other.stance.only);
        }
        assert_eq!(shut(&mut again), all);

        // A key of the eyes that is moved onto one of the body goes along with it.
        studio.change_move("look", |it| {
            let blink = it.take_key(20).unwrap();
            it.lay_key(40, blink);
        });
        studio.stand("look", 40);
        assert!((angle(&studio, "neck.1") - 0.6).abs() < 1e-3);
        assert!(lids(&studio)[0] < 0.01);
        studio.undo();
        studio.undo();
        studio.stand("look", 20);
        assert!(lids(&studio)[0] > 0.3);
    }
}
