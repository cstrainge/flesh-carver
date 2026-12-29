//! The floor that the creature stands on.

use flesh_kernel::Floor;

use super::{Change, Studio};
use crate::ground::floor_under;

/// Where the floor is. It stays there, whatever the creature does.
#[derive(Default)]
pub(super) struct Standing {
    /// Where the artist or the creature's file has it.
    pub(super) set: Option<Floor>,
    /// Where it was found without that: under the creature, the first time anyone looked.
    found: Option<Floor>,
    /// Where it was set before the hand that moves it now.
    before: Option<Option<Floor>>,
}

impl Standing {
    /// Where it is, if anyone has looked yet.
    pub(super) fn now(&self) -> Option<Floor> {
        self.set.or(self.found)
    }
}

impl Studio {
    /// What the creature stands on.
    pub fn standing_on(&mut self) -> Floor {
        let flesh = self.shown.as_ref().unwrap_or(&self.flesh);
        let standing = &mut self.standing;
        standing
            .set
            .unwrap_or_else(|| *standing.found.get_or_insert_with(|| floor_under(flesh)))
    }

    /// Moves the floor. Finish with [`release_floor`](Self::release_floor).
    pub fn set_floor(&mut self, floor: Floor) {
        self.standing.before.get_or_insert(self.standing.set);
        let steepest = Floor::STEEPEST;
        self.standing.set = Some(Floor {
            height: floor.height,
            tilt: floor.tilt.map(|tilt| tilt.clamp(-steepest, steepest)),
        });
    }

    /// Lets go of the floor, which makes it one step to undo.
    pub fn release_floor(&mut self) {
        let before = self.standing.before.take();
        if let Some(before) = before.filter(|before| *before != self.standing.set) {
            self.changes
                .push((self.strokes.len(), Change::Floor(before)));
            self.undone.clear();
        }
    }

    /// Puts the floor level and right under the creature as it stands there now.
    pub fn floor_to_feet(&mut self) {
        self.set_floor(floor_under(self.flesh()));
        self.release_floor();
    }

    /// Has the floor stay where it is for good, also if it was only found.
    pub(super) fn settle_floor(&mut self) {
        self.standing.set = self.standing.set.or(self.standing.found);
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf};

    use flesh_kernel::{Follow, Vec3};

    use super::*;
    use crate::{OrbitCamera, Tool, clawed_arm};

    fn lift(studio: &mut Studio, tool: Tool) {
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        let eye = camera.eye();
        let at = studio.handles()[1].position;
        studio.grab(1, &camera, (at - eye).normalize(), tool);
        let to = at + Vec3::new(0.1, -0.1, 0.0);
        studio.pull(eye, (to - eye).normalize(), Follow::Limb);
        studio.drop_joint();
    }

    #[test]
    fn it_stays_while_the_creature_moves_and_changes() {
        let mut studio = Studio::new(clawed_arm());
        let floor = studio.standing_on();
        for tool in [Tool::Pose, Tool::Stretch] {
            let before = studio.flesh().bounding_sphere();
            lift(&mut studio, tool);
            assert_ne!(studio.flesh().bounding_sphere(), before);
            assert_eq!(studio.standing_on(), floor);
        }
        studio.floor_to_feet();
        assert_eq!(studio.standing_on(), floor_under(studio.flesh()));
    }

    #[test]
    fn a_drag_is_one_step_to_undo() {
        let mut studio = Studio::new(clawed_arm());
        let start = studio.standing_on();
        let to = |i: f32| Floor {
            height: 0.01 * i,
            tilt: [0.1 * i, 0.0],
        };
        for i in 1..5 {
            studio.set_floor(to(i as f32));
        }
        studio.release_floor();
        assert_eq!(studio.standing_on(), to(4.0));
        studio.undo();
        assert_eq!(studio.standing_on(), start);
        studio.redo();
        assert_eq!(studio.standing_on(), to(4.0));
        studio.set_floor(to(4.0));
        studio.release_floor();
        studio.undo();
        assert_eq!(studio.standing_on(), start, "nothing had changed");
    }

    #[test]
    fn it_is_saved_but_never_asks_to_be() {
        let folder: PathBuf = std::env::temp_dir().join("flesh-floor");
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("arm.flesh");
        fs::write(&path, include_str!("../../../../samples/arm.flesh")).unwrap();
        let open = || Studio::open(flesh_creature::Document::open(&path).unwrap()).unwrap();

        let mut studio = open();
        let found = studio.standing_on();
        assert!(!studio.is_unsaved(), "nobody touched it");
        lift(&mut studio, Tool::Pose);
        studio.save().unwrap();
        assert!(!studio.is_unsaved());
        // Its file has it to a tenth of a millimeter.
        let again = open().standing_on();
        assert!((again.height - found.height).abs() < 1e-4, "{again:?}");

        let tilted = Floor {
            height: -0.25,
            tilt: [10_f32.to_radians(), -5_f32.to_radians()],
        };
        studio.set_floor(tilted);
        studio.release_floor();
        assert!(studio.is_unsaved());
        studio.save().unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\n  floor -0.25 10 -5\n"), "{text}");
        let again = open().standing_on();
        assert!((again.up() - tilted.up()).length() < 1e-5);
        assert_eq!(again.height, tilted.height);
    }
}
