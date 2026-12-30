//! Measuring the body on another thread before a brush gets there, so that it does not have
//! to wait.

use std::{
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

use flesh_kernel::{Clay, Field, Scar, Survey, Surveyed, Vec3, mirrored};

use super::Studio;

/// How much further than the brush reaches to look, relative to that.
const AHEAD: f32 = 1.5;

/// What is being measured, and what is next.
#[derive(Default)]
pub(super) struct Surveys {
    under_way: Option<mpsc::Receiver<Surveyed>>,
    /// The slider whose clay it is for, or `None` for the clay that is always there.
    sheet: Option<Arc<str>>,
    /// A point of the stroke in hand that waits for it, and since when.
    owed: Option<(usize, Instant)>,
    /// What it waits for, until that is under way.
    wanted: Option<Survey>,
    /// Where the brush is over the skin.
    brush: Option<Vec3>,
    /// Whether the clay is on the body as it is now, so that a stroke can begin.
    pub is_clay_ready: bool,
}

impl Studio {
    /// Tells where the brush is over the creature, or that it is not.
    pub fn sculpt_hover(&mut self, at: Option<Vec3>) {
        self.surveys.brush = at.filter(|at| !self.flesh.is_hard_at(*at));
    }

    /// Finds out in the background what sculpting needs to know about the body. Returns whether
    /// that is still going on. Call it often then.
    pub fn tend_surveys(&mut self) -> bool {
        if !self.in_background {
            return false;
        }
        if let Some(under_way) = &self.surveys.under_way {
            match under_way.try_recv() {
                Ok(known) => {
                    let sheet = self.surveys.sheet.take();
                    match sheet.map(|name| self.sheet_named(&name)) {
                        None => self.shape_clay(None, &None, &None, |clay, _| {
                            clay.learn(&known);
                        }),
                        Some(Some(at)) => self.shape_sheet(at, |clay| {
                            clay.learn(&known);
                        }),
                        // That slider is gone.
                        Some(None) => {}
                    }
                    self.surveys.under_way = None;
                }
                Err(mpsc::TryRecvError::Empty) => return true,
                Err(mpsc::TryRecvError::Disconnected) => self.surveys.under_way = None,
            }
        }
        let Some(survey) = self.next_survey() else {
            return false;
        };
        let (done, under_way) = mpsc::channel();
        self.surveys.under_way = Some(under_way);
        thread::spawn(move || {
            // Nobody may be waiting for it anymore.
            let _ = done.send(survey.run());
        });
        true
    }

    /// Whether a point of a stroke, or its `twin`, should wait until its surroundings have been
    /// measured in the background. That takes long where nobody sculpted yet.
    pub(super) fn has_to_wait(&mut self, scar: &Scar, twin: Option<&Scar>, point: usize) -> bool {
        /// Something is wrong if it is not there by then.
        const LONGEST: Duration = Duration::from_millis(1500);
        let owed = self.surveys.owed.filter(|(at, _)| *at == point);
        if owed.is_some() && self.surveys.under_way.is_some() {
            return true;
        }
        self.surveys.owed = None;
        if scar.mask().is_some() || self.sculpting.as_ref().is_none_or(|on| on.plate.is_some()) {
            return false;
        }
        let clay = self.skin_in_hand();
        let sides = [Some(scar), twin].into_iter().flatten();
        let unknown = sides.filter_map(|side| clay.survey_for(side, point));
        let Some(survey) = unknown.reduce(Survey::and) else {
            return false;
        };
        let since = owed.map_or_else(Instant::now, |(_, since)| since);
        if since.elapsed() > LONGEST {
            return false;
        }
        self.surveys.owed = Some((point, since));
        self.surveys.wanted = Some(survey);
        true
    }

    /// Whether the stroke in hand waits for something to be measured.
    pub fn is_stroke_waiting(&self) -> bool {
        self.surveys.owed.is_some()
    }

    fn next_survey(&mut self) -> Option<Survey> {
        if self.sculpting.is_none() {
            (self.surveys.owed, self.surveys.wanted) = (None, None);
        }
        if let Some(survey) = self.surveys.wanted.take() {
            self.surveys.sheet = self.skin_in_hand().sheet_name().cloned();
            return Some(survey);
        }
        if let Some(at) = self.surveys.brush
            && self.ready_clay()
            && let Some(q) = self.on_mold(None, None, at)
        {
            let reach = AHEAD * self.sculpt_width();
            let clay = self.skin_in_hand();
            // Shift smooths with any of them, but what that needs can wait until then.
            let own = self.sculpting.as_ref().and_then(|on| on.blank.recipe());
            let evens = own.map_or(self.brushes.picked.evens(), |own| own.is_exact());
            let ahead = clay.survey_ahead(q, reach, evens);
            let there = || clay.survey_ahead(mirrored(q), reach, evens);
            if let Some(survey) = ahead.or_else(|| self.mirror.then(there).flatten()) {
                self.surveys.sheet = clay.sheet_name().cloned();
                return Some(survey);
            }
        }
        if self.sculpting.is_some() {
            return None;
        }
        let mut next = None;
        if !self.clay.is_filled_in() {
            self.surveys.sheet = None;
            self.shape_clay(None, &None, &None, |clay, _| next = clay.survey_around());
        } else if let Some(at) = self.sheet_to_fill_in() {
            self.surveys.sheet = self.sheet_name(at);
            self.shape_sheet(at, |clay| next = clay.survey_around());
        }
        next
    }

    /// Puts bare clay on the body as it is now, unless there is something on the clay. Returns
    /// whether the clay goes with the body.
    pub(super) fn ready_clay(&mut self) -> bool {
        if self.surveys.is_clay_ready {
            return true;
        }
        let rest = self.resting_shape();
        if self.clay.is_bare() {
            if self.remake.is_some() {
                return false;
            }
            self.follow_all(&rest);
        } else if !self.clay.fits(&rest) {
            if self.in_background {
                return false;
            }
            self.follow_all(&rest);
        }
        self.surveys.is_clay_ready = true;
        true
    }

    fn follow_all(&mut self, rest: &Field) {
        self.shape_clay(None, &None, &None, |clay, strokes| {
            clay.follow(rest, strokes);
        });
    }
}

/// Finds out all that is left to find out about clay that is done.
pub(super) fn fill_in(clay: &mut Clay) {
    clay.fill_in(&|| false);
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use flesh_creature::Document;
    use flesh_kernel::Brush;

    use super::*;
    use crate::studio::sculpt::tests::{beast, gap, stroke};

    #[test]
    fn looking_ahead_changes_nothing_that_is_sculpted() {
        let (mut plain, camera, path) = beast("surveys");
        plain.save().unwrap();
        let mut studio = Studio::open_quickly(Document::open(&path).unwrap()).unwrap();
        studio.set_mirror(true);
        let wait = |studio: &mut Studio, at: Option<Vec3>| {
            studio.sculpt_hover(at);
            while studio.tend_surveys() {
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        let brushes = [Brush::Clay, Brush::Smooth, Brush::Crease, Brush::Edge];
        for (i, brush) in brushes.into_iter().enumerate() {
            let from = Vec3::new(0.02 + 0.01 * i as f32, 0.02, 0.12);
            wait(&mut studio, Some(from));
            assert!(studio.tend_surveys() || studio.surveys.is_clay_ready);
            for studio in [&mut plain, &mut studio] {
                let mut brushes = studio.brushes();
                brushes.picked = brush;
                studio.set_brushes(brushes);
                stroke(studio, &camera, from, from - Vec3::Y * 0.03, false);
            }
            // Around the stroke it is only known now.
            wait(&mut studio, None);
            assert!(studio.clay.is_filled_in());
        }
        assert_eq!(
            gap(plain.flesh(), studio.flesh()),
            gap(plain.flesh(), plain.flesh())
        );
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
