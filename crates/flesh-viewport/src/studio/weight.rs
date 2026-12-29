//! Where the weight of the creature is on stage, and where it wants the body to go.
//!
//! That only ever shows. The keys change when the artist takes it, and that is one step to undo.

use flesh_kernel::{Heft, Lean, Move, Vec3};

use super::Studio;

#[derive(Default)]
pub(super) struct Weight {
    shows: bool,
    /// Of the body on stage, which is always the same one.
    heft: Option<Heft>,
    lean: Option<Lean>,
}

impl Weight {
    /// For a body that may be another one when the creature is on stage again.
    pub fn step_down(&mut self) {
        (self.heft, self.lean) = (None, None);
    }
}

/// What to show of it at one frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Ghost {
    /// The bones where the weight wants them, if that is somewhere else.
    pub bones: Vec<[Vec3; 2]>,
    /// Where the weight is.
    pub weight: Vec3,
    /// Right under it on the floor.
    pub below: Vec3,
}

impl Studio {
    pub fn shows_weight(&self) -> bool {
        self.weight.shows
    }

    pub fn show_weight(&mut self, shows: bool) {
        self.weight.shows = shows;
    }

    /// Works out where the weight is in the move on stage, if that has to show and is not
    /// known yet. Returns whether there is something new to see.
    pub fn tend_weight(&mut self) -> bool {
        let Some(of) = self.move_with_weight().filter(|_| self.weight.shows) else {
            return self.weight.lean.take().is_some();
        };
        let floor = self.standing_on();
        let lean = self.weight.lean.as_ref();
        if self.grab.is_some() || lean.is_some_and(|lean| lean.is_of(&of, &floor)) {
            return false;
        }
        let heft = self.weight.heft.take();
        let heft = heft.unwrap_or_else(|| Heft::new(&self.armature, &self.resting_flesh()));
        self.weight.lean = Some(Lean::new(&self.armature, &heft, &of, &floor));
        self.weight.heft = Some(heft);
        true
    }

    fn move_with_weight(&self) -> Option<Move> {
        let of = self.find_move(&self.stage.as_ref()?.name)?;
        (!of.keys().is_empty()).then(|| of.clone())
    }

    /// Whether the weight wants the body anywhere else in this move, as far as is known.
    pub fn wants_elsewhere(&self) -> bool {
        self.weight.lean.as_ref().is_some_and(Lean::is_any_off)
    }

    /// Where the weight is and where it wants the body at a frame of the move on stage.
    pub fn ghost(&self, frame: f32) -> Option<Ghost> {
        let lean = self.weight.lean.as_ref().filter(|_| self.grab.is_none())?;
        let moment = lean.at(frame)?;
        let floor = self.standing.now()?;
        let mut ghost = Ghost {
            bones: Vec::new(),
            weight: moment.center,
            below: moment.center - floor.up() * floor.above(moment.center),
        };
        if lean.is_off(moment) {
            let joints = self.armature.joints(&lean.pose(&self.armature, frame)?);
            let bones = joints.iter().filter_map(|(joint, at)| {
                let parent = self.armature.parent_of(*joint)?;
                let (_, from) = joints.iter().find(|(other, _)| *other == parent)?;
                Some([*from, *at])
            });
            ghost.bones = bones.collect();
        }
        Some(ghost)
    }

    /// Puts the keys of the move on stage where the weight wants them, as one step to undo.
    /// Returns false if they are fine where they are.
    pub fn take_weight(&mut self) -> bool {
        let shows = std::mem::replace(&mut self.weight.shows, true);
        self.tend_weight();
        self.weight.shows = shows;
        let lean = self.weight.lean.as_ref().filter(|lean| lean.is_any_off());
        let Some(taken) = lean.and_then(|lean| lean.taken(&self.armature)) else {
            return false;
        };
        let name = taken.name.clone();
        self.change_move(&name, |it| *it = taken);
        true
    }
}

#[cfg(test)]
mod tests {
    use flesh_creature::Document;

    use super::*;

    const HEAVY: &str = "creature heavy {
  anatomy {
    bone body {
      points = [(0, 1, 0), (0, 1.5, 0)]
      radius = 0.15
    }
    bone leg_left {
      parent = body.points[0]
      points = [(0.12, 0, 0), (0.12, -0.45, 0.02), (0.12, -0.9, 0)]
      radius = 0.06
    }
    bone leg_right {
      parent = body.points[0]
      points = [(-0.12, 0, 0), (-0.12, -0.45, 0.02), (-0.12, -0.9, 0)]
      radius = 0.06
    }
  }
}
";

    fn shifted(studio: &mut Studio, by: Vec3) {
        let before = studio.pose.clone();
        studio.pose.shift(by);
        studio.repose();
        studio.note_pose(before);
    }

    #[test]
    fn a_ghost_shows_where_it_would_go_and_only_a_click_takes_it() {
        let folder = std::env::temp_dir().join(format!("weight-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("heavy.flesh");
        std::fs::write(&path, HEAVY).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        // Up in the air it hangs still for a moment.
        for (frame, up) in [
            (0, 0.0),
            (10, 0.0),
            (14, 0.1),
            (26, 0.1),
            (30, 0.0),
            (40, 0.0),
        ] {
            studio.stand("hop", frame);
            shifted(&mut studio, Vec3::Y * (up + 1e-4 * frame as f32));
        }
        let keys = studio.moves()[0].clone();
        studio.stand("hop", 20);
        assert!(
            !studio.tend_weight() && studio.ghost(20.0).is_none(),
            "nobody asked"
        );

        studio.show_weight(true);
        assert!(studio.tend_weight() && !studio.tend_weight());
        assert!(studio.wants_elsewhere());
        let ghost = studio.ghost(20.0).unwrap();
        let now = studio.armature.joints(&studio.pose)[0].1;
        assert!(!ghost.bones.is_empty() && ghost.bones[0][0].y > now.y + 0.1);
        assert!(ghost.below.y < 0.1 && ghost.weight.y > 1.0, "{ghost:?}");
        assert!(studio.ghost(2.0).unwrap().bones.is_empty());
        assert_eq!(studio.moves()[0], keys);

        assert!(studio.take_weight());
        studio.stand("hop", 20);
        assert!(studio.armature.joints(&studio.pose)[0].1.y > now.y + 0.1);
        studio.undo();
        assert_eq!(studio.moves()[0], keys);

        studio.stop_playing();
        assert!(!studio.tend_weight() && studio.ghost(20.0).is_none());
        assert!(!studio.take_weight());
    }
}
