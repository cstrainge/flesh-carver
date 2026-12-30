//! Has a small picture taken of the creature while nothing else goes on, and keeps it once the
//! file holds the same creature.

use super::*;
use crate::portrait::{self, Plate, Sitting};

/// How long everything has to be still before one is taken, if it can be kept right away or
/// somebody is about to leave.
const SOON: Duration = Duration::from_millis(500);
/// The same while there is unsaved work, which will most likely go on in a moment.
const PATIENT: Duration = Duration::from_secs(2);

/// The picture of the creature as it is now.
#[derive(Default)]
pub(super) struct Portrait {
    plate: Option<Arc<Plate>>,
    /// Where it is in the cache.
    kept_in: Option<PathBuf>,
    /// Writes the last one.
    writing: Option<std::thread::JoinHandle<()>>,
}

impl Portrait {
    /// The creature looks different now.
    pub fn forget(&mut self) {
        (self.plate, self.kept_in) = (None, None);
    }

    /// Waits for the last one, which takes no longer than writing a small file.
    pub fn finish(&mut self) {
        if let Some(writing) = self.writing.take() {
            let _ = writing.join();
        }
    }
}

impl App {
    /// How long everything has to be still before a picture should be taken of the creature.
    /// None if there is no need for one.
    pub fn portrait_after(&self) -> Option<Duration> {
        let studio = &self.studio;
        let is_done = self.portrait.kept_in.is_some() || self.portrait.plate.is_some();
        let is_there = studio.can_save()
            && !self.travel.is_replay
            && !self.is_bare
            && !self.is_unseen
            && !self.is_opening();
        // Paint belongs to the creature, but not the color that only shows where a mask is.
        let shows_mask = studio.shown_mask().is_some()
            && !studio
                .picked_mask()
                .is_some_and(|mask| studio.shows_look_of(mask));
        // Only the creature as it is, and all of it.
        let is_plain = self.notices.is_empty()
            && !self.is_busy()
            && !studio.is_remaking()
            && !studio.is_laying()
            && !studio.shows_take()
            && !shows_mask
            && studio.isolated().is_none()
            && studio.hidden_groups().is_empty();
        let is_soon = !self.is_unsaved || self.next.is_some();
        (!is_done && is_there && is_plain).then_some(if is_soon { SOON } else { PATIENT })
    }

    /// How to take the picture. None if there is one of this creature in the cache, and in clay
    /// of the color that the artist wants now.
    pub fn sit(&mut self) -> Option<Sitting> {
        let clay = self.clay;
        let file = self.portrait_file();
        self.portrait.kept_in = file.filter(|file| portrait::shows(file, clay));
        let is_kept = self.portrait.kept_in.is_some();
        if let Some((picture, creature)) = self.portrait.kept_in.clone().zip(self.path.clone()) {
            portrait::show_outside(picture, creature);
        }
        (!is_kept).then(|| Sitting {
            camera: portrait::view(&self.studio),
            clay,
        })
    }

    /// Takes over the picture, which may still have to be developed.
    pub fn hang(&mut self, plate: Arc<Plate>) {
        self.portrait.plate = Some(plate);
        self.keep_portrait();
    }

    /// Gives the picture its place in the cache if the file holds the creature in it.
    pub(super) fn keep_portrait(&mut self) {
        // What is on the table may be newer than what was drawn.
        if self.changed {
            return;
        }
        let Some(file) = self.portrait_file() else {
            return;
        };
        if self.portrait.kept_in.as_ref() == Some(&file) {
            return;
        }
        if let Some(plate) = &self.portrait.plate {
            let creature = self.path.clone().unwrap_or_default();
            let writing = plate.keep_in(file.clone(), creature);
            self.portrait.kept_in = Some(file);
            self.portrait.finish();
            self.portrait.writing = writing;
        } else {
            // One of how the file was before is of no use.
            self.portrait.kept_in = None;
        }
    }

    fn portrait_file(&self) -> Option<PathBuf> {
        let is_unsure = self.is_unchecked || self.writing.is_some();
        if self.is_unsaved || is_unsure || self.is_new {
            return None;
        }
        let [text, older] = self.studio.document()?.saved();
        // An older creature has the rest of it in another file until it is saved.
        older.is_empty().then(|| portrait::place(text.as_bytes()))?
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::{
        app::{first_view, start_in},
        snapshot,
    };

    #[test]
    fn a_picture_is_kept_with_the_file_that_it_is_of() {
        let folder = std::env::temp_dir().join(format!("flesh-portrait-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("worm.flesh");
        let worm = "creature sitting_worm {\n  anatomy {\n    bone body {\n      \
                    points = [(0, 0, 0), (0, 0.4, 0), (0, 0.8, 0)]\n      \
                    radius = [0.2, 0.18, 0.1]\n    }\n  }\n}\n";
        fs::write(&path, worm).unwrap();
        let creature = Creature::open(&path, &[]).unwrap();
        let camera = first_view(&creature.studio, false);
        let mut app = start_in(None, creature, camera, true);
        let taken = |png: &[u8]| {
            let plate = Arc::new(Plate::default());
            plate.expose(png.to_vec());
            plate
        };
        let step = |app: &mut App| {
            app.go_on_to(app.now());
            app.changed();
            // It looks for unsaved work on the side.
            while app.writing.is_some() || app.is_unchecked {
                std::thread::sleep(Duration::from_millis(1));
                app.go_on_to(app.now());
            }
        };
        let kept = || portrait::of(&path).map(|png| png.to_vec());

        step(&mut app);
        assert_eq!(app.portrait_after(), Some(SOON));
        assert!(app.sit().is_some());
        app.hang(taken(b"first"));
        app.portrait.finish();
        assert_eq!(kept().as_deref(), Some(&b"first"[..]));
        assert_eq!(app.portrait_after(), None, "one is enough");

        // It looks different, and the file does not know that yet.
        assert!(app.studio.set_fat(0.5));
        app.changed = true;
        step(&mut app);
        assert!(app.is_unsaved);
        assert_eq!(app.portrait_after(), Some(PATIENT));
        app.hang(taken(b"second"));
        app.portrait.finish();
        assert_eq!(kept().as_deref(), Some(&b"first"[..]));
        app.save();
        app.portrait.finish();
        assert_eq!(kept().as_deref(), Some(&b"second"[..]));

        // One in other clay is not good enough, and the same one is.
        let look = || fs::read(portrait::place(&fs::read(&path).unwrap()).unwrap()).unwrap();
        assert_eq!(look(), b"second");
        let note = portrait::note(crate::base_clay::STANDARD);
        let noted = snapshot::png_with([1, 1], &[0; 4], &[("Clay", &note)]);
        app.hang(taken(&noted.unwrap()));
        app.portrait.kept_in = None;
        app.keep_portrait();
        app.portrait.finish();
        app.portrait.forget();
        assert!(app.sit().is_none());
        app.portrait.forget();
        app.clay = [70, 68, 65];
        assert_eq!(app.sit().map(|sitting| sitting.clay), Some([70, 68, 65]));
        app.clay = crate::base_clay::STANDARD;

        // Saved before a picture could be taken, so there is none, and never an old one.
        assert!(app.studio.set_fat(0.0));
        app.changed = true;
        app.save();
        app.portrait.finish();
        assert_eq!(kept(), None);
        step(&mut app);
        assert_eq!(app.portrait_after(), Some(SOON));

        // The file as it was at first, from a backup.
        fs::write(&path, worm).unwrap();
        assert_eq!(kept().as_deref(), Some(&b"first"[..]));
        fs::remove_dir_all(folder).unwrap();
    }
}
