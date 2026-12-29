//! Sculpting that comes and goes with a slider of the creature.
//!
//! Each slider that has sculpting on the skin has clay of its own for that, a sheet, with its
//! strokes in full. The creature wears the clay that is always there plus as much of each
//! sheet as its slider says. A [`Stack`] adds that up without doing any stroke again, so a
//! slider can move as fast as the hand does.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::thread;

use flesh_kernel::{Clay, Field, Scar, Stack};

use super::{Studio, sculpt::AT_ONCE};

/// What strokes belong to while a new slider is made and has no name yet.
pub(super) const UNNAMED: &str = "slider_in_the_making";

/// The clay of all sliders, and what adds it up.
#[derive(Default)]
pub(super) struct Sheets {
    clays: Vec<Arc<Clay>>,
    /// How much of each shows. One that is not here shows in full.
    weights: Vec<(Arc<str>, f32)>,
    stack: Option<Stack>,
    /// Sheets that another thread is making.
    jobs: Vec<Job>,
}

/// A sheet that another thread is making. Dropping this stops it.
struct Job {
    name: Arc<str>,
    /// What it is made from, and the strokes that go into it.
    from: Clay,
    strokes: Vec<Vec<Scar>>,
    result: mpsc::Receiver<Clay>,
    is_off: Arc<AtomicBool>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.is_off.store(true, Ordering::Relaxed);
    }
}

impl Job {
    fn start(name: Arc<str>, from: Clay, strokes: Vec<Vec<Scar>>) -> Self {
        let (sender, result) = mpsc::channel();
        let is_off = Arc::new(AtomicBool::new(false));
        let (mut clay, work, stop) = (from.clone(), strokes.clone(), is_off.clone());
        thread::spawn(move || {
            if clay.follow_here(&work, &|| stop.load(Ordering::Relaxed)) {
                // Nobody may be waiting for it anymore.
                let _ = sender.send(clay);
            }
        });
        Self {
            name,
            from,
            strokes,
            result,
            is_off,
        }
    }
}

/// Whether a stroke is sculpting on the skin, which is what sheets are for. On plates and in
/// paint a slider thins its strokes out instead. The bones inside are like the skin here.
fn is_on_skin(flesh: &Field, scar: &Scar) -> bool {
    let mut anchors = scar.points().iter().flatten();
    // Segments of a bone have a slash in their names, and are not there while the skin shows.
    let is_there = |bone: &str| flesh.part(bone).is_some() || bone.contains('/');
    scar.is_shaping() && anchors.any(|anchor| is_there(&anchor.bone))
}

impl Sheets {
    fn place(&self, name: &str) -> Option<usize> {
        let is_it = |clay: &Arc<Clay>| clay.sheet_name().is_some_and(|own| **own == *name);
        self.clays.iter().position(is_it)
    }

    fn put(&mut self, clay: Clay) {
        let Some(name) = clay.sheet_name().cloned() else {
            return;
        };
        self.jobs.retain(|job| job.name != name);
        match self.place(&name) {
            Some(i) => self.clays[i] = Arc::new(clay),
            None => self.clays.push(Arc::new(clay)),
        }
    }

    fn weight(&self, name: &str) -> f32 {
        let known = self.weights.iter().find(|(own, _)| **own == *name);
        known.map_or(1.0, |(_, weight)| *weight)
    }
}

impl Studio {
    /// Lets the strokes that belong to sliders show as much as those say now. Sculpting on
    /// the skin stays in full, because its [sheet](Clay::sheet) is what shows more or less.
    pub(super) fn dose_strokes(&mut self) {
        let flesh = &self.flesh;
        if let Some(document) = &mut self.document {
            document.dose_strokes(&mut self.strokes, |scar| !is_on_skin(flesh, scar));
        }
    }

    /// Whether any stroke belongs to this slider.
    pub(super) fn is_sculpted_on(&self, slider: &str) -> bool {
        let is_on = |scar: &Scar| scar.slider().is_some_and(|name| **name == *slider);
        self.strokes.iter().flatten().any(is_on)
    }

    /// The slider that strokes go into now, if one is being made.
    pub(super) fn sheet_in_hand(&self) -> Option<Arc<str>> {
        self.mark.as_ref().map(|mark| mark.sheet.clone())
    }

    /// The sliders with sculpting on the skin, in the order that they first have some.
    fn sheet_names(&self) -> Vec<Arc<str>> {
        let mut names: Vec<Arc<str>> = Vec::new();
        for scar in self.strokes.iter().flatten() {
            if let Some(name) = scar.slider()
                && !names.contains(name)
                && scar.is_in_bone() == self.is_in_bones()
                && is_on_skin(&self.flesh, scar)
            {
                names.push(name.clone());
            }
        }
        names
    }

    /// Brings the clay of all sliders up to date with the strokes. What takes long is made on
    /// another thread, unless `wait` says to see it through.
    pub(super) fn follow_sheets(&mut self, wait: bool) {
        let names = self.sheet_names();
        let mut sheets = std::mem::take(&mut self.sheets);
        let is_wanted = |name: Option<&Arc<str>>| name.is_some_and(|name| names.contains(name));
        sheets.clays.retain(|clay| is_wanted(clay.sheet_name()));
        sheets.jobs.retain(|job| is_wanted(Some(&job.name)));
        for name in &names {
            let known = sheets.place(name).map(|i| &sheets.clays[i]);
            let known = known.filter(|clay| clay.is_sheet_of(&self.clay));
            if known.is_some_and(|clay| clay.holds(&self.strokes)) {
                sheets.jobs.retain(|job| job.name != *name);
                continue;
            }
            let behind = known.and_then(|clay| clay.is_behind_here(&self.strokes));
            let mut sheet = match known {
                Some(clay) => Clay::clone(clay),
                None => self.clay.sheet(name.clone()),
            };
            let strokes = self.strokes.iter();
            let strokes: Vec<_> = strokes.filter(|stroke| sheet.is_under(stroke)).collect();
            let behind = behind.unwrap_or(strokes.len());
            if wait || !self.in_background || behind <= AT_ONCE {
                sheet.follow_here(&self.strokes, &|| false);
                sheets.put(sheet);
                continue;
            }
            let strokes: Vec<_> = strokes.into_iter().cloned().collect();
            let is_under_way = |job: &Job| {
                job.name == *name && job.from.is_sheet_of(&self.clay) && job.strokes == strokes
            };
            if !sheets.jobs.iter().any(is_under_way) {
                sheets.jobs.retain(|job| job.name != *name);
                sheets.jobs.push(Job::start(name.clone(), sheet, strokes));
            }
        }
        self.sheets = sheets;
        self.weigh_sheets();
    }

    /// Finds out how much of each sheet shows.
    fn weigh_sheets(&mut self) {
        self.sheets.weights.clear();
        if self.sheets.clays.is_empty() {
            return;
        }
        let in_hand = self.sheet_in_hand();
        let document = self.document.as_ref();
        let settings = document.map(|document| document.slider_settings());
        let settings = settings.unwrap_or_default();
        for clay in &self.sheets.clays {
            let Some(name) = clay.sheet_name() else {
                continue;
            };
            let setting = settings.iter().find(|slider| *slider.name == **name);
            // One that is being made, or is not there, shows all the way up.
            let setting = setting.filter(|_| in_hand.as_ref() != Some(name));
            let weight = setting.map_or(1.0, |slider| slider.value as f32);
            self.sheets.weights.push((name.clone(), weight));
        }
    }

    /// Takes in the sheets that were made on another thread. Returns whether any came.
    pub(super) fn tend_sheets(&mut self) -> bool {
        let mut has_come = false;
        for job in std::mem::take(&mut self.sheets.jobs) {
            match job.result.try_recv() {
                Ok(clay) => {
                    // Otherwise it starts over when the creature is next put together.
                    if clay.is_sheet_of(&self.clay) && clay.holds(&self.strokes) {
                        self.sheets.put(clay);
                    }
                    has_come = true;
                }
                Err(mpsc::TryRecvError::Empty) => self.sheets.jobs.push(job),
                Err(mpsc::TryRecvError::Disconnected) => has_come = true,
            }
        }
        has_come
    }

    /// Whether the sculpting of a slider is still being made.
    pub(super) fn has_sheets_due(&self) -> bool {
        !self.sheets.jobs.is_empty()
    }

    /// What the creature wears: the clay that is always there, and as much of each slider's
    /// as that says. Nobody should hold the last one, or all of it is copied.
    pub(super) fn worn_clay(&mut self) -> Arc<Clay> {
        if self.sheets.clays.is_empty() {
            self.sheets.stack = None;
            return self.clay.clone();
        }
        let weights = self.sheets.clays.iter().map(|clay| {
            let name = clay.sheet_name();
            name.map_or(0.0, |name| self.sheets.weight(name))
        });
        let weights: Vec<_> = weights.collect();
        let sheets = self.sheets.clays.iter().zip(weights);
        let sheets: Vec<_> = sheets.map(|(clay, weight)| (&**clay, weight)).collect();
        let stack = self
            .sheets
            .stack
            .get_or_insert_with(|| Stack::new(&self.clay));
        stack.wear(&self.clay, &sheets)
    }

    /// The same for the skin of a creature at `rest` while the work is on the bones, from the
    /// clay that is always on it.
    pub(super) fn worn_on_skin(&self, plain: &Clay) -> Arc<Clay> {
        let settings = self
            .document
            .as_ref()
            .map(|document| document.slider_settings());
        let settings = settings.unwrap_or_default();
        let sheets = settings.iter().filter_map(|slider| {
            let mut sheet = plain.sheet((*slider.name).into());
            sheet.follow_here(&self.strokes, &|| false);
            (!sheet.is_bare()).then_some((sheet, slider.value as f32))
        });
        let sheets: Vec<_> = sheets.collect();
        let sheets: Vec<_> = sheets.iter().map(|(sheet, much)| (sheet, *much)).collect();
        Stack::new(plain).wear(plain, &sheets)
    }

    /// The clay that the creature wears now.
    pub(super) fn clay_on(&self) -> Arc<Clay> {
        let coat = self.flesh.coat();
        coat.map_or_else(|| self.clay.clone(), |coat| coat.clay().clone())
    }

    /// Gets the sheet of the slider that is being made ready for a stroke: on the body that
    /// the clay is on, and with all strokes so far. Returns its place.
    pub(super) fn ready_sheet(&mut self, name: &Arc<str>, catches_up: bool) -> usize {
        let known = self.sheets.place(name);
        let known = known.filter(|i| self.sheets.clays[*i].is_sheet_of(&self.clay));
        let at = known.unwrap_or_else(|| {
            self.sheets.put(self.clay.sheet(name.clone()));
            self.sheets.place(name).expect("it was just put there")
        });
        if catches_up && !self.sheets.clays[at].holds(&self.strokes) {
            let sheet = Arc::make_mut(&mut self.sheets.clays[at]);
            sheet.follow_here(&self.strokes, &|| false);
            self.sheets.jobs.retain(|job| job.name != *name);
        }
        at
    }

    /// Changes the clay on the skin that a stroke goes into now: the sheet of the slider
    /// that is being made, or else what is always there.
    pub(super) fn shape_skin(&mut self, mut work: impl FnMut(&mut Clay, &[Vec<Scar>])) {
        // Nobody else may hold it, or all of it would be copied.
        self.flesh.set_clay(None);
        match self.sheet_in_hand() {
            Some(name) => {
                let at = self.ready_sheet(&name, false);
                work(Arc::make_mut(&mut self.sheets.clays[at]), &self.strokes);
            }
            None => work(Arc::make_mut(&mut self.clay), &self.strokes),
        }
        let worn = self.worn_clay();
        self.flesh.set_clay(Some(worn));
        self.seen.take();
    }

    /// The same for any sheet, by its place.
    pub(super) fn shape_sheet(&mut self, at: usize, mut work: impl FnMut(&mut Clay)) {
        self.flesh.set_clay(None);
        work(Arc::make_mut(&mut self.sheets.clays[at]));
        let worn = self.worn_clay();
        self.flesh.set_clay(Some(worn));
        self.seen.take();
    }

    /// The clay on the skin that a stroke goes into now.
    pub(super) fn skin_in_hand(&self) -> &Clay {
        let name = self.sheet_in_hand();
        let at = name.and_then(|name| self.sheets.place(&name));
        at.map_or(&self.clay, |at| &self.sheets.clays[at])
    }

    /// A sheet that still has something to find out about the body around its clay.
    pub(super) fn sheet_to_fill_in(&self) -> Option<usize> {
        let is_whole = |clay: &Arc<Clay>| clay.is_filled_in() || !clay.is_sheet_of(&self.clay);
        self.sheets.clays.iter().position(|clay| !is_whole(clay))
    }

    pub(super) fn sheet_named(&self, name: &str) -> Option<usize> {
        self.sheets.place(name)
    }

    pub(super) fn sheet_name(&self, at: usize) -> Option<Arc<str>> {
        self.sheets.clays.get(at)?.sheet_name().cloned()
    }

    /// The slider that was made has its name now.
    pub(super) fn name_sheet(&mut self, name: &Arc<str>) {
        if **name == *UNNAMED || self.sheets.place(name).is_some() {
            return;
        }
        if let Some(at) = self.sheets.place(UNNAMED) {
            Arc::make_mut(&mut self.sheets.clays[at]).rename_sheet(name.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use flesh_creature::Document;
    use flesh_kernel::{Brush, Vec3};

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

    /// Makes a slider that is nothing but a lump on both sides.
    fn lumpy(name: &str) -> (Studio, OrbitCamera, PathBuf, Field) {
        let (mut studio, camera, path) = beast(name);
        let bare = studio.flesh().clone();
        assert!(studio.start_slider(None));
        stroke(&mut studio, &camera, Vec3::X * 0.02, Vec3::X * 0.08, false);
        // It has clay to itself from the first dab.
        assert!(studio.clay.is_bare() && studio.sheet_named(UNNAMED).is_some());
        assert_eq!(studio.finish_slider("Lumpy", "Skin"), Ok(Vec::new()));
        assert!(studio.sheet_named("lumpy").is_some() && studio.sheet_named(UNNAMED).is_none());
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
        assert!(!studio.clay.is_bare());
        let cut = studio.flesh().clone();
        assert!(gap(&cut, &bare) > 1e-3);
        let both = slide(&mut studio, 1.0);
        assert!(gap(&both, &cut) > 0.5 * most);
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
        assert!(studio.clay.is_bare());
        let more = studio.flesh().clone();
        assert_eq!(studio.finish_slider("Lumpy", "Skin"), Ok(Vec::new()));
        assert!(gap(studio.flesh(), &more) < 1e-6);
        assert!(gap(&slide(&mut studio, 0.0), &bare) < 1e-5);
        slide(&mut studio, 1.0);

        assert!(studio.delete_slider("lumpy"));
        assert!(gap(studio.flesh(), &bare) < 1e-5);
        assert!(studio.sliders().is_empty() && !studio.is_sculpted_on("lumpy"));
        assert!(studio.sheet_named("lumpy").is_none());
        studio.undo();
        assert!(gap(studio.flesh(), &more) < 1e-6);
        studio.redo();
        assert!(gap(studio.flesh(), &bare) < 1e-5);
        assert!(studio.start_slider(None));
        assert!(studio.finish_slider("Nothing", "").is_err());
        studio.cancel_slider();

        // What is given up while a slider is made leaves nothing behind.
        assert!(studio.start_slider(None));
        stroke(&mut studio, &camera, Vec3::X * 0.02, Vec3::X * 0.08, false);
        assert!(gap(studio.flesh(), &bare) > 1e-3);
        studio.cancel_slider();
        assert!(gap(studio.flesh(), &bare) < 1e-5);
        assert!(studio.sheet_named(UNNAMED).is_none());
        clear(&path);
    }

    #[test]
    fn a_slider_moves_without_waiting_for_its_strokes() {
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

        // Opened again, the sheet is made on another thread. Then nothing is.
        let mut studio = Studio::open_quickly(Document::open(&path).unwrap()).unwrap();
        studio.tend_clay();
        assert!(studio.is_remaking());
        while studio.is_remaking() {
            studio.tend_clay();
            std::thread::sleep(Duration::from_millis(1));
        }
        studio.tend_clay();
        for (at, real) in [
            (1.0, &real[2]),
            (0.5, &real[1]),
            (0.0, &real[0]),
            (0.5, &real[1]),
        ] {
            studio.set_slider("lumpy", at);
            assert!(!studio.is_remaking());
            let away = gap(studio.flesh(), real);
            assert!(away < 1e-3, "{away} at {at}");
        }
        studio.set_slider("lumpy", 0.0);
        assert!(gap(studio.flesh(), &bare) < 1e-3);
        studio.drop_joint();
        assert!(!studio.is_remaking() && gap(studio.flesh(), &bare) < 1e-3);
        clear(&path);
    }
}
