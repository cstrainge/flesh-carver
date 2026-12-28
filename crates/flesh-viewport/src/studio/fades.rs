//! Sculpting that comes and goes with a slider of the creature.
//!
//! What counts are the strokes, which are done again as much as the slider says. That takes
//! too long while the slider moves, so until it is let go and they are done, the creature
//! wears a mix of clay that was made on another thread. See [`Between`].

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::thread;

use flesh_kernel::{Between, Clay, Scar};

use super::Studio;

/// The clay of a slider that moves.
pub(super) struct Fade {
    slider: String,
    /// What it was made from, with all of the slider's strokes in full.
    strokes: Vec<Vec<Scar>>,
    /// Whether the slider is still held.
    is_held: bool,
    under_way: Option<mpsc::Receiver<Between>>,
    /// Dropping this stops it.
    is_off: Arc<AtomicBool>,
    between: Option<Between>,
}

impl Drop for Fade {
    fn drop(&mut self) {
        self.is_off.store(true, Ordering::Relaxed);
    }
}

fn is_on(scar: &Scar, slider: &str) -> bool {
    scar.slider().is_some_and(|name| **name == *slider)
}

/// The strokes with one slider somewhere else.
fn with_dose(strokes: &[Vec<Scar>], slider: &str, dose: f32) -> Vec<Vec<Scar>> {
    let mut strokes = strokes.to_vec();
    for scar in strokes.iter_mut().flatten() {
        if is_on(scar, slider) {
            scar.set_dose(dose);
        }
    }
    strokes
}

impl Studio {
    /// Lets the strokes that belong to sliders show as much as those say now. While a slider
    /// is held, only those do that take no clay.
    pub(super) fn dose_strokes(&mut self) {
        let is_held = self.fade.as_ref().is_some_and(|fade| fade.is_held);
        if let Some(document) = &mut self.document {
            document.dose_strokes(&mut self.strokes, |scar| !is_held || scar.brush().is_none());
        }
    }

    /// Whether any stroke belongs to this slider.
    pub(super) fn is_sculpted_on(&self, slider: &str) -> bool {
        self.strokes
            .iter()
            .flatten()
            .any(|scar| is_on(scar, slider))
    }

    /// Gets ready for a slider that is about to move, and stays so until it is let go.
    pub(super) fn hold_fade(&mut self, slider: &str, [low, high]: [f32; 2]) {
        if self.fade.as_ref().is_some_and(|fade| fade.is_held) {
            return;
        }
        let mut strokes = self.strokes.iter();
        let is_wanted = self.in_background
            && strokes.any(|stroke| {
                stroke.iter().any(|scar| is_on(scar, slider)) && self.clay.is_under(stroke)
            });
        if !is_wanted {
            self.fade = None;
            return;
        }
        let strokes = with_dose(&self.strokes, slider, 1.0);
        let is_known = |fade: &&mut Fade| fade.slider == slider && fade.strokes == strokes;
        if let Some(fade) = self.fade.as_mut().filter(is_known) {
            fade.is_held = true;
            return;
        }
        let mut places = vec![low, 0.0, high];
        places.sort_by(f32::total_cmp);
        places.dedup();
        let knots: Vec<_> = places
            .into_iter()
            .map(|at| (at, with_dose(&strokes, slider, at)))
            .collect();
        let is_off = Arc::new(AtomicBool::new(false));
        let (sender, under_way) = mpsc::channel();
        let (clay, stop) = (self.clay.clone(), is_off.clone());
        thread::spawn(move || {
            let between = Between::new(&clay, &knots, &|| stop.load(Ordering::Relaxed));
            if let Some(between) = between {
                // Nobody may be waiting for it anymore.
                let _ = sender.send(between);
            }
        });
        self.fade = Some(Fade {
            slider: slider.to_owned(),
            strokes,
            is_held: true,
            under_way: Some(under_way),
            is_off,
            between: None,
        });
    }

    /// The slider was let go, so the strokes themselves have to follow now. Returns whether
    /// they have to.
    pub(super) fn release_fade(&mut self) -> bool {
        let held = self.fade.as_mut().filter(|fade| fade.is_held);
        held.map(|fade| fade.is_held = false).is_some()
    }

    /// Whether clay for a slider that is held is on its way.
    pub(super) fn is_fade_due(&self) -> bool {
        let fade = self.fade.as_ref();
        fade.is_some_and(|fade| fade.is_held && fade.under_way.is_some())
    }

    /// Takes in what was made for a slider. Returns whether that is new.
    pub(super) fn tend_fade(&mut self) -> bool {
        let Some(fade) = &mut self.fade else {
            return false;
        };
        let Some(under_way) = &fade.under_way else {
            return false;
        };
        match under_way.try_recv() {
            Ok(between) => {
                fade.between = Some(between);
                fade.under_way = None;
                true
            }
            Err(mpsc::TryRecvError::Empty) => false,
            Err(mpsc::TryRecvError::Disconnected) => {
                fade.under_way = None;
                false
            }
        }
    }

    /// What the creature wears instead of its own clay while a slider moves, and after that
    /// until the clay has caught up.
    pub(super) fn faded_clay(&mut self) -> Option<Arc<Clay>> {
        let fade = self.fade.as_ref()?;
        if !fade.is_held {
            if self.clay.holds(&self.strokes) {
                return None;
            }
            // Something else may have changed since.
            if with_dose(&self.strokes, &fade.slider, 1.0) != fade.strokes {
                self.fade = None;
                return None;
            }
        }
        let document = self.document.as_ref()?;
        let fade = self.fade.as_mut()?;
        let mut sliders = document.slider_settings().into_iter();
        let slider = sliders.find(|slider| slider.name == fade.slider)?;
        Some(fade.between.as_mut()?.go_to(slider.value as f32))
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use flesh_creature::Document;
    use flesh_kernel::{Brush, Field, Vec3};

    use super::*;
    use crate::OrbitCamera;
    use crate::studio::sculpt::tests::{beast, stroke};

    /// The most that the skin of two bodies differs, looking from the front.
    fn gap(a: &Field, b: &Field) -> f32 {
        let place = |i: i32| Vec3::new(i as f32 % 41.0 - 10.0, (i / 41) as f32 - 20.0, 0.0) * 0.004;
        let places = (0..41 * 41).map(place);
        let gaps = places.filter_map(|p| {
            let [a, b] = [a, b].map(|body| body.raycast(p + Vec3::Z * 3.0, -Vec3::Z));
            Some((a?.z - b?.z).abs())
        });
        gaps.fold(0.0, f32::max)
    }

    /// Makes a slider that is nothing but a lump on both sides, with a cut on top that stays.
    fn lumpy(name: &str) -> (Studio, OrbitCamera, PathBuf, Field) {
        let (mut studio, camera, path) = beast(name);
        let bare = studio.flesh().clone();
        assert!(studio.start_slider(None));
        stroke(&mut studio, &camera, Vec3::X * 0.02, Vec3::X * 0.08, false);
        assert_eq!(studio.finish_slider("Lumpy", "Skin"), Ok(Vec::new()));
        (studio, camera, path, bare)
    }

    fn slide(studio: &mut Studio, to: f32) -> Field {
        studio.set_slider("lumpy", to);
        studio.drop_joint();
        studio.flesh().clone()
    }

    fn clear(path: &Path) {
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn sculpting_goes_into_a_slider() {
        let (mut studio, camera, path, bare) = lumpy("fade-in");
        let full = studio.flesh().clone();
        let most = gap(&full, &bare);
        assert!(most > 0.05 * studio.sculpt_width(), "{most}");
        assert!(gap(&slide(&mut studio, 0.0), &bare) < 1e-5);
        let half = gap(&slide(&mut studio, 0.5), &bare);
        assert!((half - 0.5 * most).abs() < 0.2 * most, "{half} of {most}");
        assert!(studio.flesh().coat().unwrap().clay().high() > 0.0);
        slide(&mut studio, -1.0);
        assert!(studio.flesh().coat().unwrap().clay().depth() > 0.0);
        assert!(gap(&slide(&mut studio, 1.0), &full) < 1e-6);

        // What is sculpted later stays, wherever the slider is.
        slide(&mut studio, 0.0);
        stroke(&mut studio, &camera, Vec3::Y * 0.05, Vec3::Y * -0.05, true);
        let cut = studio.flesh().clone();
        assert!(gap(&cut, &bare) > 1e-3);
        let both = slide(&mut studio, 1.0);
        assert!(gap(&slide(&mut studio, 0.0), &cut) < 1e-6);
        slide(&mut studio, 1.0);
        studio.save().unwrap();
        let again = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert!(gap(again.flesh(), &both) < 1e-3);
        assert_eq!(again.contents(), studio.contents());
        clear(&path);
    }

    #[test]
    fn a_sculpted_slider_can_be_undone_renamed_changed_and_taken_out() {
        let (mut studio, camera, path, bare) = lumpy("fade-edit");
        let full = studio.flesh().clone();
        slide(&mut studio, 0.3);
        assert!(studio.label_slider("lumpy", "Warty", ""));
        assert!(gap(&slide(&mut studio, 1.0), &full) < 1e-6);
        studio.undo();
        studio.undo();
        studio.undo();
        assert_eq!(studio.sliders()[0].label, "Lumpy");
        assert!(gap(studio.flesh(), &full) < 1e-6);
        studio.undo();
        assert!(studio.sliders().is_empty());
        assert!(gap(studio.flesh(), &bare) < 1e-6);
        studio.redo();
        assert!(gap(studio.flesh(), &full) < 1e-6);

        // One more stroke in the same slider, which stands at 0 while that begins.
        slide(&mut studio, 0.0);
        assert!(studio.start_slider(Some("lumpy")));
        assert!(gap(studio.flesh(), &full) < 1e-6);
        stroke(&mut studio, &camera, Vec3::Y * 0.05, Vec3::Y * -0.05, true);
        let more = studio.flesh().clone();
        assert_eq!(studio.finish_slider("Lumpy", "Skin"), Ok(Vec::new()));
        assert!(gap(studio.flesh(), &more) < 1e-6);
        assert!(gap(&slide(&mut studio, 0.0), &bare) < 1e-5);
        slide(&mut studio, 1.0);

        assert!(studio.delete_slider("lumpy"));
        assert!(gap(studio.flesh(), &bare) < 1e-5);
        assert!(studio.sliders().is_empty() && !studio.is_sculpted_on("lumpy"));
        studio.undo();
        assert!(gap(studio.flesh(), &more) < 1e-6);
        studio.redo();
        assert!(gap(studio.flesh(), &bare) < 1e-5);
        assert!(studio.start_slider(None));
        assert!(studio.finish_slider("Nothing", "").is_err());
        clear(&path);
    }

    #[test]
    fn clay_follows_a_slider_that_is_held() {
        let (mut studio, camera, path, bare) = lumpy("fade-held");
        // A few more, so that they are not all done at once.
        assert!(studio.start_slider(Some("lumpy")));
        for i in 0..4 {
            let mut brushes = studio.brushes();
            brushes.picked = [Brush::Clay, Brush::Inflate][i % 2];
            studio.set_brushes(brushes);
            let from = Vec3::new(0.02 * i as f32, 0.04, 0.0);
            stroke(&mut studio, &camera, from, from - Vec3::Y * 0.05, i == 2);
        }
        assert_eq!(studio.finish_slider("Lumpy", ""), Ok(Vec::new()));
        let real = [0.0, 0.5, 1.0].map(|at| slide(&mut studio, at));
        studio.save().unwrap();
        let mut studio = Studio::open_quickly(Document::open(&path).unwrap()).unwrap();
        let wait = |studio: &mut Studio| {
            while studio.is_remaking() {
                studio.tend_clay();
                std::thread::sleep(Duration::from_millis(1));
            }
            studio.tend_clay();
        };
        studio.tend_clay();
        wait(&mut studio);
        let most = gap(&real[2], &real[0]);
        for (at, real) in [(1.0, &real[2]), (0.5, &real[1]), (0.0, &real[0])] {
            studio.set_slider("lumpy", at);
            wait(&mut studio);
            let away = gap(studio.flesh(), real);
            let most = if at == 0.5 { 0.3 * most } else { 1e-3 };
            assert!(away < most, "{away} at {at}");
        }
        assert!(gap(studio.flesh(), &bare) < 1e-3);
        studio.set_slider("lumpy", 0.5);
        studio.drop_joint();
        // It does not jump back while the strokes are done again.
        assert!(gap(studio.flesh(), &real[1]) < 0.3 * most);
        studio.tend_clay();
        wait(&mut studio);
        assert!(studio.clay.holds(&studio.strokes));
        assert!(gap(studio.flesh(), &real[1]) < 1e-3);
        clear(&path);
    }
}
