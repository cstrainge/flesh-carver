//! Flesh that goes flat where it meets the ground.

use std::sync::Arc;

use flesh_kernel::{Floor, Press, Vec3};

use super::Studio;

impl Studio {
    /// How much the flesh gives way where it meets the ground, from 0 for not at all to 1.
    pub fn squish(&self) -> f32 {
        self.armature.squish()
    }

    /// Makes the flesh give way more or less. Returns false if the creature's file keeps that
    /// from changing. Finish with [`release_fat`](Self::release_fat).
    pub fn set_squish(&mut self, squish: f32) -> bool {
        let squish = (squish.clamp(0.0, 1.0) * 100.0).round() / 100.0;
        self.hold_all();
        if let Some(document) = &mut self.document
            && !document.set_squish(squish)
        {
            return false;
        }
        self.armature.set_squish(squish);
        self.reshaped();
        true
    }

    /// Presses the flesh flat where it is below the ground. Call it after everything that moves
    /// the body or the ground, which goes back to how it was made. Returns whether that changed
    /// anything.
    pub fn press_flat(&mut self) -> bool {
        let floor = self.standing_on();
        if self.stood == Some(floor) {
            return false;
        }
        self.stood = Some(floor);
        let had = self.flesh.press().is_some();
        if had {
            self.put_on_press(None);
        }
        let press = self.press_on(&floor);
        let has = press.is_some();
        if has {
            let press = press.map(Arc::new);
            self.put_on_press(press.as_ref());
        }
        had || has
    }

    fn press_on(&self, floor: &Floor) -> Option<Press> {
        let (low, high) = self.flesh.bounding_box();
        let corners = (0..8).map(|i| {
            let pick = |bit: usize, low: f32, high: f32| if i & bit == 0 { low } else { high };
            Vec3::new(
                pick(1, low.x, high.x),
                pick(2, low.y, high.y),
                pick(4, low.z, high.z),
            )
        });
        // Most of the time it does not even come close.
        if self.squish() <= 0.0 || corners.map(|p| floor.above(p)).all(|above| above > 0.0) {
            return None;
        }
        let pose = self.sway.pose(&self.armature, &self.pose);
        let bones = self.armature.compile_bones(&pose, &self.flesh);
        Press::new(&self.flesh, &bones, floor, self.squish())
    }

    /// Has flesh on the ground go back to how it was made. Returns whether there was any.
    pub(super) fn stand_up(&mut self) -> bool {
        self.stood = None;
        let was_pressed = self.flesh.press().is_some();
        if was_pressed {
            self.put_on_press(None);
        }
        was_pressed
    }
}

#[cfg(test)]
mod tests {
    use flesh_kernel::Vec3;

    use crate::{Studio, clawed_arm};

    #[test]
    fn flesh_goes_flat_on_the_ground() {
        let mut studio = Studio::new(clawed_arm());
        let mut floor = studio.standing_on();
        assert!(!studio.press_flat(), "it stands there without a press");
        floor.height += 0.02;
        studio.set_floor(floor);
        studio.release_floor();
        assert!(studio.press_flat() && studio.flesh().press().is_some());
        assert!(!studio.press_flat(), "nothing is new");
        // Moving the body forgets it, and it comes back.
        studio.repose();
        assert!(studio.flesh().press().is_none());
        assert!(studio.press_flat() && studio.flesh().press().is_some());
        // To work on it, it has to be as it was made.
        assert!(studio.lay_flat() && studio.flesh().press().is_none());
        assert!(studio.set_squish(0.0));
        studio.release_fat();
        assert!(!studio.press_flat(), "it is as hard as stone");
        studio.undo();
        assert_eq!(studio.squish(), 0.5);
        assert!(studio.press_flat());
        let below = studio.flesh().distance(floor.middle() - Vec3::Y * 0.5);
        assert!(below.value > 0.0);
    }

    #[test]
    fn it_squishes_and_wobbles_with_the_rest_hidden() {
        let mut studio = Studio::new(clawed_arm());
        let mut floor = studio.standing_on();
        floor.height += 0.02;
        studio.set_floor(floor);
        studio.release_floor();
        let joints: Vec<_> = studio.handles().iter().map(|handle| handle.joint).collect();
        assert!(studio.isolate(&joints[1..2]));
        assert!(studio.seen().press().is_none());
        assert!(studio.press_flat() && studio.seen().press().is_some());
        assert!(studio.lay_flat() && studio.seen().press().is_none());

        assert!(studio.set_jiggle(1.0));
        studio.slap();
        assert!((0..3).any(|_| studio.wobble(1.0 / 60.0)));
        assert!(studio.seen().drift().is_some());
    }
}
