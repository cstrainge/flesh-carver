//! What is loose swings the same way every time in a move, because it was worked out before.
//!
//! That happens on another thread while the artist goes on. Until it is done, everything loose
//! swings as it does under the hand.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc,
    },
    thread,
};

use flesh_kernel::{Floor, Move, Take};

use super::Studio;

/// The move on stage with everything loose in it.
#[derive(Default)]
pub(super) struct Takes {
    take: Option<Take>,
    /// Whether the take is known to be of the body as it is now.
    is_checked: bool,
    under_way: Option<UnderWay>,
    /// The frame that the creature shows, if it swings as in the take.
    shown: Option<f32>,
}

struct UnderWay {
    of: Move,
    floor: Floor,
    goes_on: Arc<AtomicBool>,
    /// How much is done, as the bits of a number from 0 to 1.
    done: Arc<AtomicU32>,
    comes: mpsc::Receiver<Take>,
}

impl Takes {
    /// Has nothing of a take show.
    pub fn hide(&mut self) -> bool {
        self.shown.take().is_some()
    }

    /// For a body that may be another one when the creature is on stage again.
    pub fn step_down(&mut self) {
        self.is_checked = false;
        if let Some(under_way) = &self.under_way {
            under_way.goes_on.store(false, Ordering::Relaxed);
        }
    }

    fn hear(&mut self) {
        let Some(under_way) = &self.under_way else {
            return;
        };
        match under_way.comes.try_recv() {
            Ok(take) => {
                if under_way.goes_on.load(Ordering::Relaxed) {
                    self.take = Some(take);
                    self.is_checked = true;
                }
                self.under_way = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => self.under_way = None,
        }
    }
}

impl Studio {
    /// Whether what is loose swings as it was worked out for this frame of a move.
    pub fn shows_take(&self) -> bool {
        self.takes.shown.is_some()
    }

    /// How much is worked out of how loose things swing in the move on stage, from 0 to 1.
    /// `None` if nothing is under way.
    pub fn take_done(&self) -> Option<f32> {
        let under_way = self.takes.under_way.as_ref()?;
        Some(f32::from_bits(under_way.done.load(Ordering::Relaxed)))
    }

    /// Has the move on stage worked out if it has changed. Returns whether that is done, but
    /// does not show yet where the creature stands. Then [`stand`](Self::stand) there again.
    pub fn tend_take(&mut self) -> bool {
        self.takes.hear();
        let Some(of) = self.move_to_work_out() else {
            self.takes.step_down();
            return false;
        };
        if self.has_take_of(&of) {
            let plays = self.stage.as_ref().is_some_and(|stage| stage.plays);
            return !plays && !self.shows_take() && self.grab.is_none();
        }
        let floor = self.standing_on();
        if let Some(under_way) = &self.takes.under_way {
            if under_way.of != of || under_way.floor != floor || self.grab.is_some() {
                // The next one starts once this has stopped.
                under_way.goes_on.store(false, Ordering::Relaxed);
            }
            return false;
        }
        if self.grab.is_some() {
            return false;
        }
        if !self.in_background {
            self.finish_take();
            return self.has_take_of(&of);
        }
        let (done, goes_on) = (Arc::<AtomicU32>::default(), Arc::new(AtomicBool::new(true)));
        let (send, comes) = mpsc::channel();
        self.takes.under_way = Some(UnderWay {
            of: of.clone(),
            floor,
            goes_on: goes_on.clone(),
            done: done.clone(),
            comes,
        });
        let (armature, skin) = (self.armature.clone(), self.skin_to_use());
        thread::spawn(move || {
            let take = Take::work_out(&armature, &of, Some(&floor), skin, |part| {
                done.store(part.to_bits(), Ordering::Relaxed);
                goes_on.load(Ordering::Relaxed)
            });
            if let Some(take) = take {
                // Nobody may be waiting for it anymore.
                let _ = send.send(take);
            }
        });
        false
    }

    /// Works the move on stage out right now, for pictures of it.
    pub fn finish_take(&mut self) {
        let Some(of) = self.move_to_work_out() else {
            return;
        };
        if !self.has_take_of(&of) {
            let (skin, floor) = (self.skin_to_use(), self.standing_on());
            self.takes.take = Take::work_out(&self.armature, &of, Some(&floor), skin, |_| true);
            self.takes.is_checked = true;
        }
    }

    /// The move on stage, if anything in it is loose.
    fn move_to_work_out(&self) -> Option<Move> {
        let of = self.find_move(&self.stage.as_ref()?.name)?;
        (!of.keys().is_empty() && Take::has_any(&self.armature)).then(|| of.clone())
    }

    fn skin_to_use(&self) -> Option<flesh_kernel::Skin> {
        let last = self.takes.take.as_ref().and_then(Take::skin);
        last.or(self.loose.skin.as_ref()).cloned()
    }

    fn has_take_of(&mut self, of: &Move) -> bool {
        let floor = self.standing_on();
        let takes = &mut self.takes;
        let is_it = takes.take.as_ref().is_some_and(|take| {
            take.is_of(of, Some(&floor)) && (takes.is_checked || take.fits(&self.armature))
        });
        takes.is_checked |= is_it;
        is_it
    }

    /// Has everything loose swing as in the take of the move on stage, if there is one. This
    /// is for just before the body gets its new pose.
    pub(super) fn take_swing(&mut self, frame: f32) {
        let of = self.move_to_work_out();
        if of.is_some_and(|of| self.has_take_of(&of)) {
            let take = self.takes.take.as_ref();
            self.sway = take.map(|take| take.sway(frame)).unwrap_or_default();
            self.takes.shown = Some(frame);
        } else if self.takes.hide() {
            self.sway.stop();
        }
    }

    /// The same for loose flesh, once the body has its new pose.
    pub(super) fn take_ripple(&mut self) {
        if let (Some(frame), Some(take)) = (self.takes.shown, &self.takes.take) {
            let drift = take.drift(&self.flesh, frame);
            self.flesh.set_drift(drift.map(Arc::new));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use flesh_creature::Document;
    use flesh_kernel::{Quat, Vec3};

    use super::*;

    const TAIL: &str = "creature rat {
  anatomy {
    bone body {
      points = [(0, 0, 0), (0, 0.4, 0)]
      radius = 0.1
    }
    bone tail {
      parent = body.points[1]
      points = [(0.1, 0, 0), (0.3, 0, 0), (0.5, 0, 0), (0.7, 0, 0)]
      radius = 0.04
      loose = 0.6
    }
  }
}
";

    /// A rat with a loose tail that wags in a move of its own.
    fn rat(name: &str, jiggle: f32) -> Studio {
        let folder = std::env::temp_dir().join(format!("takes-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("rat.flesh");
        std::fs::write(&path, TAIL).unwrap();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        studio.armature.set_jiggle(jiggle);
        for (frame, angle) in [(0, -0.6), (12, 0.6)] {
            studio.stand("wag", frame);
            turn(&mut studio, angle);
        }
        studio.change_move("wag", |it| it.frames = 24);
        studio
    }

    fn turn(studio: &mut Studio, angle: f32) {
        let before = studio.pose.clone();
        let body = studio.armature.find("body.1").unwrap();
        studio.pose.bend(body, Quat::from_rotation_z(angle));
        studio.repose();
        studio.note_pose(before);
    }

    /// Where the flesh of the tip of the tail is.
    fn tip(studio: &Studio) -> Vec3 {
        let parts = studio.flesh().parts();
        parts
            .iter()
            .find(|part| &*part.name == "tail.3")
            .unwrap()
            .posed
            .end()
    }

    #[test]
    fn a_frame_looks_the_same_however_one_gets_there() {
        let mut studio = rat("same", 0.5);
        studio.stand("wag", 9);
        let stiff = tip(&studio);
        assert!(studio.tend_take() && !studio.shows_take());
        studio.stand("wag", 9);
        assert!(!studio.tend_take() && studio.shows_take());
        let swung = tip(&studio);
        assert!(swung.distance(stiff) > 0.02, "it trails behind");
        assert!(studio.flesh().drift().is_some());
        for frame in [3.0, 7.5, 9.0] {
            studio.perform("wag", frame, 0.0);
        }
        assert_eq!(tip(&studio), swung);
        studio.stand("wag", 20);
        studio.stand("wag", 9);
        assert_eq!(tip(&studio), swung);

        // The handles are where the pose has them, and that is what the hand gets.
        let last = studio.handles().last().unwrap().position;
        assert!(last.distance(stiff) < 0.01, "{last} is not at {stiff}");
        studio.steady();
        assert!(!studio.shows_take() && tip(&studio) == stiff);
        assert!(studio.tend_take(), "it can show again");

        // Nothing of it is left in the creature's own pose.
        studio.stand("wag", 9);
        studio.stop_playing();
        assert!(!studio.shows_take() && studio.flesh().drift().is_none());
        assert!(!studio.tend_take());
        let still = tip(&studio);
        studio.steady();
        assert_eq!(tip(&studio), still);
    }

    #[test]
    fn a_change_to_the_move_or_the_body_is_worked_out_again() {
        let mut studio = rat("again", 0.0);
        studio.stand("wag", 9);
        studio.finish_take();
        studio.stand("wag", 9);
        let swung = tip(&studio);
        studio.change_move("wag", |it| it.frames = 40);
        studio.stand("wag", 9);
        assert!(!studio.shows_take());
        assert!(studio.tend_take());
        studio.stand("wag", 9);
        assert_ne!(tip(&studio), swung);

        studio.stop_playing();
        let tail = studio.armature.find("tail.1").unwrap();
        let handle = studio.handles().iter().position(|h| h.joint == tail);
        assert!(studio.set_loose(handle.unwrap(), 0.0));
        studio.stand("wag", 9);
        assert!(!studio.shows_take(), "that was another body");
    }

    #[test]
    fn it_comes_from_another_thread_and_stops_when_asked() {
        let mut studio = rat("thread", 0.4);
        studio.in_background = true;
        studio.stand("wag", 9);
        assert!(!studio.tend_take() && studio.take_done().is_some());
        studio.change_move("wag", |it| it.frames = 30);
        let begun = Instant::now();
        while !studio.tend_take() {
            assert!(begun.elapsed() < Duration::from_secs(60));
            thread::sleep(Duration::from_millis(5));
        }
        assert!(studio.take_done().is_none());
        studio.stand("wag", 29);
        assert!(studio.shows_take());

        studio.change_move("wag", |it| it.frames = 200);
        assert!(!studio.tend_take() && studio.take_done().is_some());
        studio.stop_playing();
        let begun = Instant::now();
        while studio.take_done().is_some() {
            assert!(!studio.tend_take() && begun.elapsed() < Duration::from_secs(60));
            thread::sleep(Duration::from_millis(5));
        }
    }
}
