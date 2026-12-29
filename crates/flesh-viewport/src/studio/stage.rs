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
    name: Arc<str>,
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
        let still = self.resting.get_or_insert_with(|| self.pose.clone());
        let it = self.moves.iter().find(|it| *it.name == *name);
        let pose = it.and_then(|it| it.at(&self.armature, frame));
        let mut pose = pose.unwrap_or_else(|| still.clone());
        pose.run(seconds);
        self.pose = pose;
        self.stage = Some(Stage {
            name: name.into(),
            frame: frame.round() as u32,
            plays,
        });
        self.repose();
    }

    /// Makes a key of how it stands now, as one step to undo. Returns false if it is not on
    /// stage.
    pub fn set_key(&mut self) -> bool {
        let pose = self.pose.clone();
        self.key_pose(&pose)
    }

    /// The same, when it stood in the pose `before` until the hand changed that.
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
        moves[i].set_key(*frame, Stance::of(&self.armature, &self.pose));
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
    use flesh_kernel::Quat;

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
        let folder = std::env::temp_dir().join(format!("stage-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("arm.flesh");
        std::fs::write(&path, ARM).unwrap();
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
}
