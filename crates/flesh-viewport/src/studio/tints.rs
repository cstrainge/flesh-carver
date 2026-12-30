//! Keeps up with what the creature's looks come to, on another thread.

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::thread;

use flesh_creature::MaskLabel;
use flesh_kernel::{Brush, Clay, Coat, Field, Scar, Shades, Spread, Vec3};
use flesh_mesh::{Coats, Tint, size_of};

use super::{Place, Studio};
use crate::export::coats;

/// How many steps of the grid a creature is long, at first and then to stay.
const ALONG: [f32; 2] = if cfg!(test) {
    [32.0, 128.0]
} else {
    [224.0, 896.0]
};

#[derive(Default)]
pub(super) struct Tints {
    shown: Option<Arc<Tint>>,
    /// What the one that shows was made from, or the one on its way.
    source: Option<Arc<Source>>,
    /// The body that it is for, with nothing on it.
    mold: Option<Arc<Clay>>,
    /// To see at a glance that nothing happened since.
    glance: Option<Glance>,
    work: Option<Work>,
    /// Whether the ones that show are the best there are, and are not kept for the next time yet.
    is_unkept: bool,
    memory: Arc<Mutex<Memory>>,
}

/// What earlier work leaves for the next one, so that a stroke only costs what is near it.
#[derive(Default)]
struct Memory {
    coats: Coats,
    /// The looks at each of the sizes of [`ALONG`], with what they were made from.
    tints: [Option<(Arc<Source>, Arc<Tint>)>; 2],
}

/// All that looks depend on.
struct Source {
    field: Field,
    /// Says whether the clay is still the same one.
    clay: Vec<[u64; 2]>,
    strokes: Vec<Vec<Scar>>,
    labels: Vec<MaskLabel>,
}

#[derive(PartialEq)]
struct Glance {
    place: Place,
    strokes: usize,
    clay: Vec<[u64; 2]>,
    labels: Vec<MaskLabel>,
    shades: Shades,
}

/// Dropping it stops it.
struct Work {
    result: mpsc::Receiver<Arc<Tint>>,
    is_off: Arc<AtomicBool>,
    /// Whether they came from the last time and need not be written down again.
    is_known: Arc<AtomicBool>,
}

impl Drop for Work {
    fn drop(&mut self) {
        self.is_off.store(true, Ordering::Relaxed);
    }
}

impl Source {
    /// Works out the looks and hands them to `show`, first roughly if there is nothing better to
    /// go on from. `memory` is for one at a time, so whoever comes next waits for the last one to
    /// notice that it `is_off`.
    fn tint(
        self: &Arc<Self>,
        memory: &Mutex<Memory>,
        is_off: &AtomicBool,
        mut show: impl FnMut(Arc<Tint>),
    ) {
        let mut memory = memory.lock().unwrap_or_else(|broken| broken.into_inner());
        if is_off.load(Ordering::Relaxed) {
            return;
        }
        let before = std::mem::take(&mut memory.coats);
        memory.coats = coats(&self.field, &self.labels, &self.strokes, before);
        let Memory { coats, tints } = &mut *memory;
        let spots = tints.each_ref().map(|known| {
            let (source, _) = known.as_ref()?;
            self.touched_since(source)
        });
        let is_quick = spots[1].is_some();
        for (i, along) in ALONG.into_iter().enumerate() {
            if i == 0 && is_quick {
                // It would be older than what the next one goes on from.
                tints[0] = None;
                continue;
            }
            let before = tints[i].as_ref().zip(spots[i].as_deref());
            let before = before.map(|((_, tint), spots)| (&**tint, spots));
            let tint = Tint::new(&self.field, &self.strokes, coats, along, before, is_off);
            let Some(tint) = tint.map(Arc::new) else {
                return;
            };
            tints[i] = Some((self.clone(), tint.clone()));
            show(tint);
        }
    }

    /// Whether the masks and layers make the same of all that was there with an older source.
    fn has_labels_of(&self, old: &Self) -> bool {
        let wears = |label: &MaskLabel| label.finish.is_some_and(|finish| finish.wears > 0);
        let mut strokes = old.strokes.iter().flatten();
        if strokes.any(Scar::cuts) || old.labels.iter().any(wears) {
            return self.labels == old.labels;
        }
        // The first cut brings layers inside with it. Nothing showed those before.
        let outside = |source: &Self| -> Vec<MaskLabel> {
            let labels = source.labels.iter();
            labels
                .filter(|label| label.inside.is_none())
                .cloned()
                .collect()
        };
        outside(self) == outside(old)
    }

    /// Spheres around all that can look different than it did with this older source. `None` if
    /// that can be anything.
    fn touched_since(&self, old: &Self) -> Option<Vec<(Vec3, f32)>> {
        let size = size_of(&self.field);
        if !self.has_labels_of(old)
            || self.field.shades() != old.field.shades()
            || (size - size_of(&old.field)).abs() > 1e-4 * size
            || !self.field.is_still(&old.field)
        {
            return None;
        }
        let same = self.strokes.iter().zip(&old.strokes);
        let same = same.take_while(|(new, old)| new == old).count();
        let strokes = self.strokes[same..].iter().chain(&old.strokes[same..]);
        // Folds and edges can be seen from this far, see `Ground::relief_at`.
        let looks = self.labels.iter().filter_map(|label| label.finish);
        let broad = looks.map(|finish| Spread::scale(finish.spread.size));
        let sight = 0.02 * size * broad.fold(1.0, f32::max);
        let mut spots = Vec::new();
        for scar in strokes.flatten() {
            let strand = scar.strand(&self.field);
            if strand.points().is_empty() {
                // It may have shown before a slider turned it off.
                return None;
            }
            let round = strand.points().iter();
            spots.extend(round.map(|point| (point.position, 3.0 * point.width + sight)));
        }
        Some(spots)
    }

    /// Whether the creature has anything that could have a look of its own.
    fn is_plain(&self) -> bool {
        let is_sculpted =
            |scar: &Scar| scar.cuts() || matches!(scar.brush(), Some((Brush::Scar, _)));
        let is_plain = |label: &MaskLabel| label.finish.is_none() || label.inside.is_some();
        self.labels.iter().all(is_plain) && !self.strokes.iter().flatten().any(is_sculpted)
    }
}

impl Studio {
    /// The looks of the creature, for the skin at rest. They may be a little behind.
    pub fn tint(&self) -> Option<&Arc<Tint>> {
        self.tints.shown.as_ref()
    }

    /// Takes looks to where the skin was at rest, on a creature without clay that would do that.
    pub(crate) fn bones_for_looks(&self) -> Option<Coat> {
        let is_needed = self.tints.shown.is_some() && self.seen().coat().is_none();
        let mold = self.tints.mold.as_ref().filter(|_| is_needed)?;
        Some(Coat::new(mold.clone(), self.seen()))
    }

    /// Whether the looks are still being worked out.
    pub fn is_tinting(&self) -> bool {
        self.tints.work.is_some()
    }

    /// Whether the look of this mask is what shows, so that there is no need to mark its paint.
    pub(crate) fn shows_look_of(&self, mask: usize) -> bool {
        let label = self.masks.labels.get(mask);
        let has_look = label.is_some_and(|label| label.finish.is_some() && !label.is_hidden);
        has_look && self.sculpting.is_none() && !self.is_tinting() && self.tints.shown.is_some()
    }

    fn clay_stamps(&self) -> Vec<[u64; 2]> {
        let clay = self.clay_on();
        let all = [&clay].into_iter().chain(&self.shells);
        all.map(|clay| [clay.made(), clay.clock()]).collect()
    }

    fn glance(&self) -> Glance {
        Glance {
            place: self.place(),
            strokes: self.strokes.len(),
            clay: self.clay_stamps(),
            labels: self.masks.labels.clone(),
            shades: self.shades,
        }
    }

    /// Starts to work out the looks anew when something changed, and takes them when they are
    /// done. Returns whether they are different now. Call it often.
    pub fn tend_tint(&mut self) -> bool {
        let is_busy = self.sculpting.is_some() || self.grab.is_some() || self.resting.is_some();
        if is_busy || self.is_remaking() {
            return false;
        }
        let mut has_come = false;
        if let Some(work) = &self.tints.work {
            loop {
                match work.result.try_recv() {
                    Ok(tint) => {
                        self.tints.shown = Some(tint);
                        has_come = true;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        let is_known = work.is_known.load(Ordering::Relaxed);
                        self.tints.is_unkept &= !is_known;
                        self.tints.work = None;
                        self.keep_looks();
                        // The marks of the paint go now.
                        has_come = true;
                        break;
                    }
                }
            }
        }
        let glance = self.glance();
        if self.tints.glance.as_ref() == Some(&glance) {
            return has_come;
        }
        let is_first = self.tints.glance.is_none();
        self.tints.glance = Some(glance);
        let Some(source) = self.new_source() else {
            return has_come;
        };
        self.tints.work = None;
        self.follow_source(&source);
        if source.is_plain() {
            return self.tints.shown.take().is_some() || has_come;
        }
        let (sender, result) = mpsc::channel();
        let is_off = Arc::new(AtomicBool::new(false));
        let stop = is_off.clone();
        let memory = self.tints.memory.clone();
        // Those of a creature that was just opened may be there from the last time.
        let shelf = self.shelf().filter(|_| is_first && self.undo.steps() == 0);
        let shelf = shelf.zip(self.clean_texts().cloned());
        self.tints.is_unkept = true;
        let is_known = Arc::new(AtomicBool::new(false));
        let knows = is_known.clone();
        thread::spawn(move || {
            if let Some((shelf, texts)) = shelf
                && let Some(tint) = shelf.take_looks(&texts).map(Arc::new)
            {
                knows.store(true, Ordering::Relaxed);
                let _ = sender.send(tint.clone());
                drop(sender);
                let mut memory = memory.lock().unwrap_or_else(|broken| broken.into_inner());
                memory.tints[1] = Some((source.clone(), tint));
                // The first stroke would have to wait for these.
                memory.coats = coats(
                    &source.field,
                    &source.labels,
                    &source.strokes,
                    Coats::default(),
                );
                return;
            }
            // Nobody may be waiting any more, which is fine.
            source.tint(&memory, &stop, |tint| drop(sender.send(tint)));
        });
        self.tints.work = Some(Work {
            result,
            is_off,
            is_known,
        });
        true
    }

    /// Keeps the looks for the next time that the creature is opened. It was just saved.
    pub(super) fn shelve_looks(&mut self) {
        self.tints.is_unkept = true;
        self.keep_looks();
    }

    /// Writes the looks down if they belong to what is in the file. If they are still being worked
    /// out, that is for later.
    fn keep_looks(&mut self) {
        let is_behind = self.is_tinting() || self.tints.glance.as_ref() != Some(&self.glance());
        if !self.tints.is_unkept || is_behind || self.is_unsaved() {
            return;
        }
        let shelf = self.shelf().zip(self.clean_texts().cloned());
        let Some(((shelf, texts), tint)) = shelf.zip(self.tints.shown.clone()) else {
            return;
        };
        self.tints.is_unkept = false;
        thread::spawn(move || shelf.put_looks(&tint, &texts));
    }

    fn follow_source(&mut self, source: &Arc<Source>) {
        let mut rest = source.field.clone();
        rest.set_clay(None);
        self.tints.mold = Some(Arc::new(Clay::new(rest)));
        self.tints.source = Some(source.clone());
    }

    /// What the looks depend on, if that is not what they were made from.
    fn new_source(&self) -> Option<Arc<Source>> {
        let source = Source {
            field: self.resting_flesh(),
            clay: self.clay_stamps(),
            strokes: self.strokes.clone(),
            labels: self.masks.labels.clone(),
        };
        let is_same = self.tints.source.as_ref().is_some_and(|old| {
            old.clay == source.clay
                && old.labels == source.labels
                && source.field.is_still(&old.field)
                && old.strokes == source.strokes
        });
        (!is_same).then(|| Arc::new(source))
    }

    /// Waits until the looks are as they should be.
    pub fn finish_tint(&mut self) {
        self.tints.work = None;
        self.tints.source = None;
        let source = self
            .new_source()
            .expect("there is nothing to be the same as");
        self.tints.shown = None;
        if !source.is_plain() {
            let show = |tint| self.tints.shown = Some(tint);
            source.tint(&self.tints.memory, &AtomicBool::new(false), show);
        }
        self.follow_source(&source);
        self.tints.glance = Some(self.glance());
    }
}

#[cfg(test)]
mod tests {
    use flesh_creature::Document;
    use flesh_kernel::Finish;

    use super::super::masks::tests::{beast, stroke};
    use super::*;
    use crate::{Frame, Gpu, Light, OrbitCamera, Renderer, SNAPSHOT, Tool, pixels};

    fn sorted(tint: &Tint) -> Vec<flesh_mesh::Brick> {
        let mut all = tint.bricks.clone();
        all.sort_by(|a, b| (&a.plate, a.at).cmp(&(&b.plate, b.at)));
        all
    }

    #[test]
    fn a_closer_look_shows_the_same_paint() {
        let (mut studio, camera, _) = beast("close");
        let ends = [0.03, 0.09].map(|x| Vec3::new(x, 0.0, 0.0));
        stroke(&mut studio, &camera, ends[0], ends[1], false);
        studio.set_mask_finish(Some(Finish {
            color: [20, 220, 30],
            ..Finish::SCAR
        }));
        // Where the skin was at rest is found in another way once there is clay.
        studio.set_brushes(studio.brushes().with(Brush::Clay, 0.01, 0.3));
        assert!(studio.sculpt_press(&camera, camera.ray(0.0, 0.0), false, false));
        studio.sculpt_drag(camera.eye(), camera.ray(0.0, 0.02));
        studio.sculpt_release();
        studio.show_masks(false);
        studio.finish_clay();
        studio.finish_tint();
        let gpu = Gpu::open(&wgpu::Instance::default(), None).unwrap();
        let renderer = Renderer::new(&gpu, SNAPSHOT, &studio);
        // What share of the image is green, in fine pixels and in coarse ones.
        let [fine, coarse] = [12, 2].map(|scale| {
            let frame = Frame {
                camera,
                size: [96 * scale, 64 * scale],
                samples: 1,
                show_bones: false,
                bone_strength: 1.0,
                lit_bone: None,
                hot_handle: None,
                tool: Tool::Stretch,
                ground: None,
                light: Light::default(),
            };
            let pixels = pixels(&gpu, &renderer, &frame).unwrap();
            let (all, _) = pixels.as_chunks::<4>();
            let green = all.iter().filter(|[r, g, ..]| g > r && *g > 60).count();
            green as f32 / all.len() as f32
        });
        assert!(coarse > 0.003, "only {coarse} of it is painted");
        assert!((fine / coarse - 1.0).abs() < 0.2, "{fine} and {coarse}");
    }

    #[test]
    fn pale_looks_do_not_burn_out() {
        let (mut studio, camera, path) = beast("pale");
        let ends = [0.03, 0.09].map(|x| Vec3::new(x, 0.0, 0.0));
        stroke(&mut studio, &camera, ends[0], ends[1], false);
        studio.set_mask_finish(Some(Finish {
            color: [0xD8, 0xCB, 0xA6],
            shine: 0,
            places: flesh_kernel::Places {
                everywhere: 100,
                ..Finish::SCAR.places
            },
            ..Finish::SCAR
        }));
        studio.show_masks(false);
        studio.finish_tint();
        let gpu = Gpu::open(&wgpu::Instance::default(), None).unwrap();
        let renderer = Renderer::new(&gpu, SNAPSHOT, &studio);
        let frame = Frame {
            camera,
            size: [192, 128],
            samples: 1,
            show_bones: false,
            bone_strength: 1.0,
            lit_bone: None,
            hot_handle: None,
            tool: Tool::Stretch,
            ground: None,
            light: Light::default(),
        };
        let pixels = pixels(&gpu, &renderer, &frame).unwrap();
        let (all, _) = pixels.as_chunks::<4>();
        // Even in full light it is still yellowish.
        let pale = all.iter().filter(|[r, _, b, _]| *r > 200 && *r > b + 15);
        let white = all.iter().filter(|[r, g, b, _]| r.min(g).min(b) > &250);
        let (pale, white) = (pale.count(), white.count());
        assert!(pale > 1000 && white == 0, "{pale} and {white}");
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn looks_stay_on_joints_that_turn() {
        const CREATURE: &str = "creature bent {
  anatomy {
    bone body {
      points = [(0, 0.216, 0.05), (0, 0.218, -0.1)]
      radius = 0.038
      solid = 0
    }
    bone arm {
      parent = body.points[1]
      points = [(0.05, 0, 0), (0.2, 0.05, 0)]
      radius = 0.03
      solid = 0
    }
  }
}

carving {
  turn arm.0 (0, 0, 40)
  mask skin kept look #20C040 0.25 0.4 everywhere 1
CLAY}
";
        // Bones with clay on them find their skin at rest in another way than those without.
        let clay = "  inflate 0.02 1\n    arm.0 0.9 0 0\n    arm.0 0.95 0 0\n";
        let folder = std::env::temp_dir().join(format!("flesh-bent-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let gpu = Gpu::open(&wgpu::Instance::default(), None).unwrap();
        for clay in ["", clay] {
            let path = folder.join("bent.flesh");
            std::fs::write(&path, CREATURE.replace("CLAY", clay)).unwrap();
            let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
            studio.show_masks(false);
            studio.finish_clay();
            studio.finish_tint();
            let renderer = Renderer::new(&gpu, SNAPSHOT, &studio);
            for yaw in [0.0, 2.0, 4.0] {
                let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
                camera.yaw = yaw;
                let frame = Frame {
                    camera,
                    size: [240, 160],
                    samples: 1,
                    show_bones: false,
                    bone_strength: 1.0,
                    lit_bone: None,
                    hot_handle: None,
                    tool: Tool::Stretch,
                    ground: None,
                    light: Light::default(),
                };
                let pixels = pixels(&gpu, &renderer, &frame).unwrap();
                let (all, _) = pixels.as_chunks::<4>();
                let green = all.iter().filter(|[r, g, ..]| g > r && *g > 60).count();
                let red = all
                    .iter()
                    .filter(|[r, g, ..]| *r > 40 && *r > 2 * g.min(&127));
                let red = red.count();
                assert!(green > 2000, "{green} at {yaw} with {clay:?}");
                assert!(red < green / 500, "{red} of {green} at {yaw} with {clay:?}");
            }
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// `FLESH_FILE` is the creature.
    #[test]
    #[ignore = "only tells how long looks take"]
    fn time_looks() {
        let path = std::env::var("FLESH_FILE").unwrap();
        let document = Document::open(path.as_ref()).unwrap();
        let mut studio = Studio::open(document).unwrap();
        studio.finish_clay();
        for one in 0..=studio.masks().len() {
            // All of them together come last.
            let labels = match studio.masks().get(one) {
                Some(label) => vec![label.clone()],
                None => studio.masks().to_vec(),
            };
            let names: Vec<_> = labels.iter().map(|label| label.name.clone()).collect();
            let source = studio.new_source().unwrap();
            let coats = coats(&source.field, &labels, &source.strokes, Coats::default());
            // Tests make do with coarser ones.
            for along in [224.0, 896.0] {
                let since = std::time::Instant::now();
                let is_off = AtomicBool::new(false);
                let tint = Tint::new(&source.field, &source.strokes, &coats, along, None, &is_off);
                let bricks = tint.unwrap().bricks;
                let on_plates = bricks.iter().filter(|brick| brick.plate.is_some());
                eprintln!(
                    "{names:?} at {along}: {:.1?}, {} bricks, {} of them on hard parts",
                    since.elapsed(),
                    bricks.len(),
                    on_plates.count(),
                );
            }
        }
    }

    #[test]
    fn a_stroke_only_redoes_the_looks_near_it() {
        let (mut studio, camera, path) = beast("tints");
        studio.finish_tint();
        assert!(studio.tint().is_none());
        let place = |x: f32, y: f32| Vec3::new(x, y, 0.0);
        stroke(
            &mut studio,
            &camera,
            place(0.03, 0.0),
            place(0.05, 0.0),
            false,
        );
        studio.finish_tint();
        assert!(studio.tint().is_none(), "a mask alone has no look");
        let gold = Finish {
            color: [200, 150, 20],
            ..Finish::SCAR
        };
        studio.set_mask_finish(Some(gold));
        studio.finish_tint();
        let first = studio.tint().unwrap().clone();
        assert!(!first.bricks.is_empty());

        let mut brushes = studio.brushes().with(Brush::Clay, 0.02, 0.5);
        brushes.cuts = true;
        studio.set_brushes(brushes);
        assert!(studio.sculpt_press(&camera, camera.ray(0.0, 0.0), false, false));
        for i in 1..=10 {
            studio.sculpt_drag(camera.eye(), camera.ray(0.0, 0.01 * i as f32));
        }
        studio.sculpt_release();
        stroke(
            &mut studio,
            &camera,
            place(0.06, 0.0),
            place(0.09, 0.0),
            false,
        );
        let source = studio.new_source().unwrap();
        let old = studio.tints.source.clone().unwrap();
        assert!(source.touched_since(&old).is_some(), "it starts afresh");
        studio.finish_tint();
        let quick = sorted(studio.tint().unwrap());
        assert!(quick.len() > first.bricks.len());

        studio.tints.memory = Arc::default();
        studio.finish_tint();
        let fresh = sorted(studio.tint().unwrap());
        assert_eq!(quick.len(), fresh.len());
        for (a, b) in quick.iter().zip(&fresh) {
            assert_eq!((&a.plate, a.at), (&b.plate, b.at));
            assert_eq!(a.colors, b.colors);
            assert_eq!(a.surfaces, b.surfaces);
        }

        // Saved ones are there again when the creature is opened.
        let shelves = path.parent().unwrap().join("shelves");
        let tend = |studio: &mut Studio, is_done: &dyn Fn(&Studio) -> bool| {
            let start = std::time::Instant::now();
            while !is_done(studio) {
                assert!(start.elapsed().as_secs() < 60, "it never came");
                studio.tend_clay();
                studio.tend_tint();
                thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        studio.in_background = true;
        studio.shelves = Some(shelves.clone());
        studio.save().unwrap();
        let mut again = Studio::open_quickly(Document::open(&path).unwrap()).unwrap();
        again.shelves = Some(shelves);
        tend(&mut studio, &|studio| {
            let texts = studio.clean_texts().unwrap();
            studio.shelf().unwrap().take_looks(texts).is_some()
        });
        assert_eq!(again.clean_texts(), studio.clean_texts());
        tend(&mut again, &|studio| {
            studio.tint().is_some() && !studio.is_tinting()
        });
        assert!(!again.tints.is_unkept, "it was worked out anew");
        let kept = sorted(again.tint().unwrap());
        assert_eq!(kept.len(), fresh.len());
        for (a, b) in kept.iter().zip(&fresh) {
            assert_eq!((&a.plate, a.at), (&b.plate, b.at));
            assert_eq!((&a.colors, &a.surfaces), (&b.colors, &b.surfaces));
        }

        // Everything taken back leaves nothing behind.
        while studio.can_undo() {
            studio.undo();
        }
        studio.finish_tint();
        assert!(studio.tint().is_none());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
