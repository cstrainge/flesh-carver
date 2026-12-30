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

/// What is being measured on another thread.
struct UnderWay {
    result: mpsc::Receiver<Surveyed>,
    /// The slider whose clay it is for, or `None` for the clay that is always there.
    sheet: Option<Arc<str>>,
}

impl UnderWay {
    fn start(survey: Survey, sheet: Option<Arc<str>>) -> Self {
        let (done, result) = mpsc::channel();
        thread::spawn(move || {
            // Nobody may be waiting for it anymore.
            let _ = done.send(survey.run());
        });
        Self { result, sheet }
    }
}

/// What is being measured, and what is next.
#[derive(Default)]
pub(super) struct Surveys {
    ahead: Option<UnderWay>,
    /// The same for the stroke in hand, which does not wait for what is ahead of it.
    now: Option<UnderWay>,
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
        if self.sculpting.is_none() {
            (self.surveys.owed, self.surveys.wanted) = (None, None);
        }
        let now = self.surveys.now.take();
        self.surveys.now = now.and_then(|now| self.take_in(now));
        if self.surveys.now.is_none()
            && let Some(survey) = self.surveys.wanted.take()
        {
            let sheet = self.skin_in_hand().sheet_name().cloned();
            self.surveys.now = Some(UnderWay::start(survey, sheet));
        }
        let ahead = self.surveys.ahead.take();
        self.surveys.ahead = ahead.and_then(|ahead| self.take_in(ahead));
        // They share the same cores.
        if self.surveys.ahead.is_none() && !self.is_stroke_waiting() {
            let next = self.next_survey();
            self.surveys.ahead = next.map(|(survey, sheet)| UnderWay::start(survey, sheet));
        }
        self.surveys.now.is_some() || self.surveys.ahead.is_some()
    }

    /// Tells the clay what was measured, or gives it back if that is not done yet.
    fn take_in(&mut self, under_way: UnderWay) -> Option<UnderWay> {
        let known = match under_way.result.try_recv() {
            Ok(known) => known,
            Err(mpsc::TryRecvError::Empty) => return Some(under_way),
            Err(mpsc::TryRecvError::Disconnected) => return None,
        };
        match under_way.sheet.map(|name| self.sheet_named(&name)) {
            None => self.shape_clay(None, &None, &None, |clay, _| {
                clay.learn(&known);
            }),
            Some(Some(at)) => self.shape_sheet(at, |clay| {
                clay.learn(&known);
            }),
            // That slider is gone.
            Some(None) => {}
        }
        None
    }

    /// Whether a point of a stroke, or its `twin`, should wait until its surroundings have been
    /// measured in the background. That takes long where nobody sculpted yet.
    pub(super) fn has_to_wait(&mut self, scar: &Scar, twin: Option<&Scar>, point: usize) -> bool {
        /// Something is wrong if it is not there by then.
        const LONGEST: Duration = Duration::from_millis(1500);
        /// For how many points to measure at once. What one of them needs, the next one mostly
        /// needs too.
        const TOGETHER: usize = 4;
        let owed = self.surveys.owed.filter(|(at, _)| *at == point);
        if owed.is_some() && (self.surveys.now.is_some() || self.surveys.wanted.is_some()) {
            return true;
        }
        self.surveys.owed = None;
        if scar.mask().is_some() || self.sculpting.as_ref().is_none_or(|on| on.plate.is_some()) {
            return false;
        }
        let clay = self.skin_in_hand();
        let unknown = |point: usize| {
            let sides = [Some(scar), twin].into_iter().flatten();
            let unknown = sides.filter_map(|side| clay.survey_for(side, point));
            unknown.reduce(Survey::and)
        };
        let next = |survey: Survey| {
            // The first one should show as soon as it can.
            let more = if point == 0 { 0 } else { TOGETHER - 1 };
            let next = (point + 1..scar.points().len()).take(more);
            next.filter_map(unknown).fold(survey, Survey::and)
        };
        let Some(survey) = unknown(point).map(next) else {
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

    fn next_survey(&mut self) -> Option<(Survey, Option<Arc<str>>)> {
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
                return Some((survey, clay.sheet_name().cloned()));
            }
        }
        if self.sculpting.is_some() {
            return None;
        }
        let mut next = None;
        let mut sheet = None;
        if !self.clay.is_filled_in() {
            self.shape_clay(None, &None, &None, |clay, _| next = clay.survey_around());
        } else if let Some(at) = self.sheet_to_fill_in() {
            sheet = self.sheet_name(at);
            self.shape_sheet(at, |clay| next = clay.survey_around());
        }
        next.map(|survey| (survey, sheet))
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

    #[test]
    fn a_stroke_does_not_wait_for_what_is_ahead_of_it() {
        let (mut studio, camera, path) = beast("surveys-ahead");
        studio.in_background = true;
        let mut brushes = studio.brushes();
        brushes.picked = Brush::Smooth;
        studio.set_brushes(brushes);
        // Somewhere else there is no end to it.
        let (_busy, result) = mpsc::channel();
        studio.surveys.ahead = Some(UnderWay {
            result,
            sheet: None,
        });
        let ray = |i: usize| camera.ray(0.02 + 0.004 * i as f32, 0.0);
        assert!(studio.sculpt_press(&camera, ray(0), false, false));
        for i in 1..=20 {
            studio.sculpt_drag(camera.eye(), ray(i));
        }
        assert!(studio.is_stroke_waiting());
        let start = Instant::now();
        while studio.is_stroke_behind() {
            // Nothing had to be given up.
            let owed = studio.surveys.owed;
            assert!(owed.is_none_or(|(_, since)| since.elapsed().as_millis() < 1400));
            assert!(start.elapsed().as_secs() < 60, "it never came");
            studio.tend_surveys();
            studio.follow_stroke();
            thread::sleep(Duration::from_millis(1));
        }
        studio.sculpt_release();
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
