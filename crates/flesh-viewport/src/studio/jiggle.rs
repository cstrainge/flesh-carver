//! Loose flesh that hangs, ripples and slides while the body moves.

use std::{
    sync::{Arc, mpsc},
    thread,
};

use flesh_kernel::Skin;

use super::Studio;

/// The skin of the creature, if any of its flesh is loose.
#[derive(Default)]
pub(super) struct LooseSkin {
    pub skin: Option<Skin>,
    under_way: Option<mpsc::Receiver<Skin>>,
    /// Whether to slap it once it is there.
    is_slapped: bool,
}

impl Studio {
    /// How loose all of the flesh is, from 0 for meat that keeps still to 1 for a waterbed.
    pub fn jiggle(&self) -> f32 {
        self.armature.jiggle()
    }

    /// Makes all of the flesh looser or firmer. Returns false if the creature's file keeps
    /// that from changing. Finish with [`release_fat`](Self::release_fat).
    pub fn set_jiggle(&mut self, jiggle: f32) -> bool {
        let jiggle = (jiggle.clamp(0.0, 1.0) * 100.0).round() / 100.0;
        self.hold_all();
        if let Some(document) = &mut self.document
            && !document.set_jiggle(jiggle)
        {
            return false;
        }
        self.armature.set_jiggle(jiggle);
        self.reshaped();
        true
    }

    /// Gives all of the flesh a slap, to show how loose it is. [`wobble`](Self::wobble) then
    /// does the rest.
    pub fn slap(&mut self) {
        self.loose.is_slapped = true;
    }

    /// Lets loose flesh follow the body for so many seconds. Call it after everything that
    /// moves the body, which takes the skin back to where the bones have it. Returns whether
    /// it still moves, or soon will.
    pub fn wobble(&mut self, seconds: f32) -> bool {
        let jiggle = self.jiggle();
        if !self.armature.is_loose() {
            self.loose = LooseSkin::default();
            return false;
        }
        if let Some(under_way) = &self.loose.under_way {
            match under_way.try_recv() {
                Ok(skin) => {
                    self.loose.skin = Some(skin);
                    self.loose.under_way = None;
                }
                Err(mpsc::TryRecvError::Empty) => return true,
                Err(mpsc::TryRecvError::Disconnected) => self.loose.under_way = None,
            }
        }
        let fits = |skin: &Skin| skin.fits(&self.armature, &self.flesh);
        if !self.loose.skin.as_ref().is_some_and(fits) {
            self.loose.skin = None;
            let armature = self.armature.clone();
            let lay = move || Skin::new(&armature, jiggle).ok();
            if self.in_background {
                // It can take half a second.
                let (done, under_way) = mpsc::channel();
                self.loose.under_way = Some(under_way);
                thread::spawn(move || {
                    if let Some(skin) = lay() {
                        // Nobody may be waiting for it anymore.
                        let _ = done.send(skin);
                    }
                });
                return true;
            }
            self.loose.skin = lay();
        }
        let Some(skin) = &mut self.loose.skin else {
            return false;
        };
        skin.set_jiggle(jiggle);
        if std::mem::take(&mut self.loose.is_slapped) {
            // Where the bones are has to be known first.
            skin.advance(&self.flesh, 0.0);
            skin.slap();
        }
        let is_moving = skin.advance(&self.flesh, seconds);
        if is_moving || self.flesh.drift().is_none() {
            let drift = skin.drift().map(Arc::new);
            self.put_on_drift(drift.as_ref());
            // Other flesh is down there now.
            self.stood = None;
        }
        is_moving
    }

    /// Lets go of where the body was. Loose flesh that hangs goes on from there.
    pub fn pause_wobble(&mut self) {
        let is_hanging = self.flesh.drift().is_some();
        if let Some(skin) = &mut self.loose.skin {
            match is_hanging {
                true => skin.pause(),
                false => skin.stop(),
            }
        }
    }

    /// Puts loose and squished flesh back where it was made, to work on it. Returns whether any was
    /// somewhere else.
    pub fn lay_flat(&mut self) -> bool {
        if let Some(skin) = &mut self.loose.skin {
            skin.stop();
        }
        let was_pressed = self.stand_up();
        let has_moved = self.flesh.drift().is_some();
        if has_moved {
            self.put_on_drift(None);
        }
        has_moved || was_pressed
    }
}

#[cfg(test)]
mod tests {
    use flesh_kernel::{Follow, Vec3};

    use crate::{OrbitCamera, Studio, Tool, clawed_arm};

    const FRAME: f32 = 1.0 / 60.0;

    /// Swings a joint of the arm around.
    fn wave(studio: &mut Studio, frames: usize) {
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        let eye = camera.eye();
        // The elbow, which takes the thick end along.
        let handle = 1;
        let at = studio.handles()[handle].position;
        studio.grab(handle, &camera, (at - eye).normalize(), Tool::Pose);
        for i in 0..frames {
            let to = at + Vec3::Y * 0.02 * i as f32;
            studio.pull(eye, (to - eye).normalize(), Follow::Limb);
            studio.wobble(FRAME);
        }
    }

    #[test]
    fn loose_flesh_follows_and_comes_to_rest() {
        let mut studio = Studio::new(clawed_arm());
        wave(&mut studio, 5);
        assert!(studio.flesh().drift().is_none(), "firm flesh keeps still");
        studio.drop_joint();
        assert!(studio.set_jiggle(1.0));
        studio.release_fat();
        wave(&mut studio, 5);
        let most = studio.flesh().drift().map_or(0.0, |drift| drift.most());
        assert!(most > 0.003, "{most}");
        studio.drop_joint();
        let frames = (0..1200).take_while(|_| studio.wobble(FRAME)).count();
        assert!((10..1200).contains(&frames), "{frames}");
        assert!(studio.lay_flat() || studio.flesh().drift().is_none());
        assert!(studio.flesh().drift().is_none());
    }

    #[test]
    fn a_slap_shows_and_undo_takes_the_dial_back() {
        let mut studio = Studio::new(clawed_arm());
        assert!(studio.set_jiggle(0.8));
        studio.slap();
        assert!((0..4).all(|_| studio.wobble(FRAME)));
        assert!(studio.flesh().drift().is_some());
        studio.release_fat();
        studio.undo();
        assert_eq!(studio.jiggle(), 0.0);
        assert!(!studio.wobble(FRAME) && studio.flesh().drift().is_none());
    }

    #[test]
    fn the_net_is_not_laid_again_for_a_pose() {
        let mut studio = Studio::new(clawed_arm());
        studio.set_jiggle(0.5);
        studio.release_fat();
        studio.wobble(FRAME);
        wave(&mut studio, 8);
        let skin = studio.loose.skin.as_ref().unwrap();
        assert!(skin.fits(&studio.armature, &studio.flesh));
        assert!(!skin.fits(&studio.armature, &{
            let mut fat = studio.armature.clone();
            fat.set_fat(0.5);
            fat.compile().unwrap()
        }));
    }
}
