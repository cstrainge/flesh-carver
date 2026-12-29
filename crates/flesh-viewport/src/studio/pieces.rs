//! Ready-made pieces: which there are, dragging one out of the body, and keeping a limb
//! as another one.
//!
//! All of them are files. Nothing here depends on what is in them.

use std::sync::Arc;

use flesh_creature::pieces::{self, FanShape, Ready, What};
use flesh_creature::{Fit, Graft, Piece, alike_with, arc};
use flesh_kernel::{Armature, Pose, Quat, Scar};

use super::fan::{FanGrab, Halves};
use super::{Body, Change, Studio, own_points};

/// How much smaller or bigger than its file a piece can get.
const SIZES: [f32; 2] = [0.01, 100.0];
/// How far a piece turns with the wheel, in radians.
const ROLL: f32 = 1.5;

impl Studio {
    /// Looks for pieces again, and returns what is wrong with those that cannot be used.
    pub fn find_pieces(&mut self) -> Vec<String> {
        let (all, notices) = pieces::all();
        self.pieces = all;
        let is_there = |name: &String| self.pieces.iter().any(|piece| piece.name == *name);
        if !self.piece.as_ref().is_some_and(is_there)
            && let Some(first) = self.pieces.first()
        {
            let first = first.name.clone();
            self.set_piece(&first);
        }
        notices
    }

    /// The names of all pieces there are.
    pub fn piece_names(&self) -> impl Iterator<Item = &str> {
        self.pieces.iter().map(|piece| &*piece.name)
    }

    /// The one that the next drag pulls out.
    pub fn piece(&self) -> Option<&str> {
        self.piece.as_deref()
    }

    fn ready(&self) -> Option<&Ready> {
        let name = self.piece.as_ref()?;
        self.pieces.iter().find(|piece| piece.name == *name)
    }

    /// Picks what the next drag pulls out. What is there stays as it is. Returns false if
    /// there is no such piece.
    pub fn set_piece(&mut self, name: &str) -> bool {
        self.piece = Some(name.to_owned());
        self.fan_shape = match self.ready().map(|piece| &piece.what) {
            Some(What::Fan(shape)) => *shape,
            _ => FanShape::default(),
        };
        self.fan_is_next = true;
        self.ready().is_some()
    }

    /// The parts that the next drag copies, if it does not make a fan.
    pub(super) fn piece_to_copy(&self) -> Option<&Arc<Piece>> {
        match &self.ready()?.what {
            What::Parts(piece) => Some(piece),
            What::Fan(_) => None,
        }
    }

    /// Whether the next drag needs a creature with a file, and this one has none.
    pub fn lacks_file(&self) -> bool {
        self.document.is_none() && self.piece_to_copy().is_some()
    }

    /// Puts the piece in hand in the creature's file, to be kept or not. Returns the body with
    /// it and what is sculpted into it.
    fn place_piece(&mut self, grab: &FanGrab, piece: &Piece) -> Option<(Body, Vec<Vec<Scar>>)> {
        let mut plan = grab.plan.clone()?;
        let document = self.document.as_mut()?;
        let halves = plan.settle(&grab.bare.armature, self.mirror);
        let side = match halves {
            Halves::Twins(side) => Some(side),
            _ => None,
        };
        let out = plan.seat.out;
        let size = (plan.length / piece.arm.length()).clamp(SIZES[0], SIZES[1]);
        let mut turn = arc(piece.arm.normalize(), out);
        // One in the middle has to stay its own mirror image.
        if side.is_some() || !self.mirror {
            turn = Quat::from_axis_angle(out, ROLL * grab.wheel) * turn;
        }
        let center = plan.seat.center;
        let thick = (piece.thick * size).min(plan.seat.thick);
        let ((from, toward), at) = plan.host(&grab.bare.armature, &grab.flesh, center, thick);
        let grafted = document.graft(
            piece,
            &Graft {
                from: &from,
                toward: toward.as_ref().map(|(next, t)| (&**next, *t)),
                at,
                fit: Fit {
                    turn: turn.normalize(),
                    size,
                },
                side,
            },
        )?;
        let built = document.build();
        let points = own_points(&built);
        let armature = built.armature?;
        Some((Body { armature, points }, grafted.strokes))
    }

    /// Shows the body with the piece in hand.
    pub(super) fn show_piece(&mut self, grab: &FanGrab, piece: &Piece) {
        let placed = self.place_piece(grab, piece).map(|(body, _)| body);
        let body = placed.unwrap_or_else(|| {
            if let Some(document) = &mut self.document {
                document.cancel();
            }
            grab.bare.clone()
        });
        self.pose = self.pose.carried(&self.armature, &body.armature);
        self.set_body(body);
        self.repose();
    }

    /// Lets go of a piece. Returns false if it never got out of the body, or if the
    /// creature's file cannot have it there.
    pub(super) fn release_piece(&mut self, grab: &FanGrab, piece: &Piece) -> bool {
        let pose: Pose = self.pose.carried(&self.armature, &grab.before.armature);
        let Some((body, sculpted)) = self.place_piece(grab, piece) else {
            if let Some(document) = &mut self.document {
                document.cancel();
            }
            self.pose = pose;
            self.set_body(grab.before.clone());
            self.repose();
            return false;
        };
        if let Some(document) = &mut self.document {
            document.release();
        }
        self.pose = self.pose.carried(&self.armature, &body.armature);
        let change = Change::Bones(grab.before.clone(), pose, self.strokes.clone());
        self.undone.clear();
        self.set_body(body);
        self.fan_is_next = true;
        if let Ok(flesh) = self.armature.compile_posed(&self.pose) {
            for scar in self.strokes.iter_mut().flatten() {
                scar.prune(&flesh);
            }
        }
        // They come and go with the piece, in one step.
        let sculpted = sculpted.into_iter().filter(|stroke| !stroke.is_empty());
        self.strokes.extend(sculpted);
        self.changes.push((self.strokes.len(), change));
        self.repose();
        true
    }

    /// The limb of a joint with everything on it, as the text of a piece. `None` for the
    /// limb that the body starts with.
    pub fn as_piece(&self, joint: usize, name: &str) -> Option<String> {
        let joint = self.handles.get(joint)?.joint;
        self.document
            .as_ref()?
            .piece(self.armature.name(joint), name, &self.strokes)
    }

    /// How many limbs there are like the one that a joint's limb is on, such as the other
    /// fingers of a hand for a claw.
    pub fn alike(&self, joint: usize) -> usize {
        let on = |joint| self.armature.name(joint).split('.').next();
        let limb = || {
            self.document.as_ref()?;
            on(self.handles.get(joint)?.joint)
        };
        limb().map_or(0, |limb| alike_with(&self.armature, limb).len())
    }

    /// Copies the limb of a joint to all of those, with everything on it. Returns how many
    /// got one, or `None` if the creature's file keeps it from being there.
    pub fn give_to_alike(&mut self, joint: usize) -> Option<usize> {
        let name = self
            .armature
            .name(self.handles.get(joint)?.joint)
            .to_owned();
        let before = self.body();
        let document = self.document.as_mut()?;
        let given = document.give_to_alike(&name, self.mirror, &self.strokes);
        let built = document.build();
        let points = own_points(&built);
        let (Some(given), Some(armature)) = (given, built.armature) else {
            document.cancel();
            return None;
        };
        document.release();
        let pose = self.pose.carried(&before.armature, &armature);
        let pose = std::mem::replace(&mut self.pose, pose);
        let strokes = std::mem::replace(&mut self.strokes, given.strokes);
        self.changes
            .push((self.strokes.len(), Change::Bones(before, pose, strokes)));
        self.undone.clear();
        self.set_body(Body { armature, points });
        self.repose();
        Some(given.count)
    }

    /// Whether a joint's limb can be a piece.
    pub fn can_keep(&self, joint: usize) -> bool {
        let limb = |joint| self.armature.name(joint).split('.').next();
        let handle = self.handles.get(joint);
        self.document.is_some()
            && handle.is_some_and(|handle| limb(handle.joint) != limb(Armature::ROOT))
    }
}

#[cfg(test)]
mod tests {
    use flesh_creature::Document;

    use super::*;

    /// An old head looks its shape up in a piece, and that file can be gone.
    #[test]
    fn a_head_whose_piece_is_gone_stays_in_the_file() {
        const BEAST: &str = include_str!("../../tests/fixtures/beast.flesh");
        let folder = std::env::temp_dir().join(format!("flesh-lost-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let more = "
  sliders {
    fangs {
      label = \"Fangs\"
      value = 0.5
      range = [0, 1]
      head1.teeth_length *= 2
    }
  }
}

carving {
  mirror on
  open head1 0.7
  express snarl 0.4
}
";
        // The same with a piece that is there and one that is not.
        let work = |piece: &str| -> String {
            let path = folder.join(format!("{piece}.flesh"));
            let head = format!(
                "expression snarl {{\n      open = [(head1, 0.8)]\n    }}\n\n    head head1 {{\n      shape = {piece}"
            );
            let text = BEAST.replacen("head head1 {", &head, 1);
            let end = text.rfind('}').unwrap();
            std::fs::write(&path, format!("{}{more}", &text[..end])).unwrap();
            let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
            assert_eq!(studio.armature().heads().is_empty(), piece != "deer");
            for part in ["limb_left.1", "body.4"] {
                let handle = studio
                    .handles
                    .iter()
                    .position(|h| h.joint == studio.armature.find(part).unwrap());
                assert!(studio.split(handle.unwrap()).is_some(), "{part}");
            }
            studio.set_slider("fangs", 0.8);
            studio.set_slider("fangs", 0.3);
            studio.drop_joint();
            assert!(studio.delete_from(studio.armature.find("limb2_left.1").unwrap()));
            studio.undo();
            assert!(studio.delete_from(studio.armature.find("ray1_left.1").unwrap()));
            studio.save_as(&path).unwrap();
            // And once more, after opening it again.
            let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
            assert!(studio.delete_from(studio.armature.find("ray2_left.1").unwrap()));
            studio.save_as(&path).unwrap();
            std::fs::read_to_string(&path).unwrap()
        };
        let whole = work("deer");
        let lost = work("nowhere");
        assert!(whole.contains("open head1 0.7") && whole.contains("teeth_length *= 2"));
        assert_eq!(lost.replace("nowhere", "deer"), whole);

        // And the artist is told when it opens.
        let creature = crate::shelf::Creature::open(&folder.join("nowhere.flesh"), &[]).unwrap();
        let [notice] = &creature.notices[..] else {
            panic!("{:?}", creature.notices);
        };
        assert!(notice.contains("the ready-made piece `nowhere` is missing"));
        let camera = crate::app::first_view(&creature.studio, false);
        let app = crate::app::start_in(None, creature, camera, false);
        let said = app.desk().message.map(str::to_owned).unwrap();
        assert!(said.starts_with("`head1` is not shown"), "{said}");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
