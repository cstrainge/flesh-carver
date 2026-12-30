//! What to do when the creature's file is changed by hand while it is on the table.
//!
//! With nothing unsaved, the creature changes along with its file. Otherwise the artist picks
//! one. A file with a mistake in it never replaces anything.

use std::{path::PathBuf, sync::Arc};

use super::{App, Errand};
use crate::{shelf, watch::Watch};

#[derive(Default)]
pub(super) struct Reload {
    /// The file that is being watched, for as long as the other half is there.
    watched: Option<(PathBuf, Arc<()>)>,
    /// Whether the file has to be compared with the creature.
    is_due: bool,
    /// Whether the artist has to say which one to keep.
    pub(super) asks: bool,
    /// What is wrong with the file, while something is.
    mistake: Option<String>,
}

impl App {
    /// Has the file on the table watched, and no other.
    pub(super) fn watch(&mut self) {
        let path = self.path.as_ref().filter(|_| !self.is_new);
        let watched = self.reload.watched.as_ref();
        if path == watched.map(|(path, _)| path) {
            return;
        }
        self.reload = Reload::default();
        if let Some(path) = path.cloned() {
            let (watch, wanted) = Watch::start(&path);
            self.reload.watched = Some((path, wanted));
            self.errands.push(Errand::Watch(watch));
        }
    }

    /// Goes on with the file if it was changed, as soon as the hand is still.
    pub(super) fn reload(&mut self) {
        let is_asking = self.next.is_some() || !self.crashed.is_empty() || self.is_bare;
        // A slider or an expression in the making comes first.
        let is_making = self.studio.is_shaping() || self.studio.shaped().is_some();
        let is_busy = self.is_busy() || self.is_typing || is_making;
        if !self.reload.is_due || is_asking || is_busy {
            return;
        }
        self.reload.is_due = false;
        self.redraw();
        if !self.studio.is_changed_on_disk() {
            // Written by the app itself, or put back to how it was.
            if self.reload.asks || self.reload.mistake.is_some() {
                self.save_error = None;
            }
            self.reload.asks = false;
            return self.set_mistake(None);
        }
        // It may not know yet about the last edit.
        self.check_unsaved_now();
        if self.is_unsaved {
            // A choice between this creature and none is not worth asking about.
            let read = self.path.as_deref().map(shelf::read_again);
            self.reload.asks = matches!(read, Some(Ok(_)));
            if let Some(Err(error)) = read {
                self.set_mistake(Some(error.to_string()));
            } else {
                self.set_mistake(None);
            }
            return;
        }
        self.take_theirs();
    }

    /// Compares the file with the creature before the next drawing.
    pub(super) fn check_file(&mut self) {
        self.reload.is_due = true;
        self.redraw();
    }

    pub(super) fn take_theirs(&mut self) {
        self.reload.asks = false;
        // In a trip, what the file had comes in the next step.
        let Some(path) = self.path.as_ref().filter(|_| !self.travel.is_replay) else {
            return;
        };
        let (document, notices) = match shelf::read_again(path) {
            Ok(read) => read,
            Err(error) => return self.set_mistake(Some(error.to_string())),
        };
        self.check_unsaved_now();
        let had_unsaved = self.is_unsaved;
        self.stop_playing();
        let layer = self.studio.layer_name();
        if !self.studio.reread(document) {
            return self.set_mistake(Some("There is nothing to draw in it.".to_owned()));
        }
        // If it is still there.
        if layer.is_some() {
            self.studio.pick_layer(layer.as_deref());
        }
        self.set_mistake(None);
        self.notices = notices;
        self.save_error = None;
        self.is_unsaved = false;
        // They count joints, and there may be fewer now.
        self.hovered = None;
        self.lit_bone = None;
        self.splits = None;
        self.bends = None;
        self.grip = None;
        self.limit = None;
        self.doomed.clear();
        self.clicked = None;
        self.changed = true;
        self.hear_reread();
        self.say(if had_unsaved {
            "This is the one from the file. Undo brings yours back."
        } else {
            "The file was changed, so the creature changed too. Undo goes back."
        });
    }

    pub(super) fn keep_mine(&mut self) {
        self.reload.asks = false;
        self.studio.overrule_disk();
        self.save_error = None;
        self.is_unchecked = true;
        self.say("Yours stays. Save puts it in the file, over what is there now.");
    }

    pub(super) fn decide_later(&mut self) {
        self.reload.asks = false;
        self.say("The file stays as it is. You are asked again when you save.");
    }

    /// Tells what is wrong with the file, and goes on telling until it is right.
    fn set_mistake(&mut self, mistake: Option<String>) {
        if let Some(old) = self.reload.mistake.take() {
            self.notices.retain(|notice| *notice != old);
        }
        let (Some(mistake), Some(path)) = (mistake, &self.path) else {
            return;
        };
        // The folder would only push the line out of sight.
        let file = path.file_name().unwrap_or_default().to_string_lossy();
        let mistake = mistake.replace(&*path.to_string_lossy(), &file);
        self.say(format!(
            "The file has a mistake, so the creature stays as it was. {mistake}"
        ));
        self.notices.insert(0, mistake.clone());
        self.reload.mistake = Some(mistake);
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path, time::Instant};

    use super::*;
    use crate::{
        app::{Picked, first_view, start_in},
        desk::Action,
        hand::Key,
        shelf::Creature,
    };

    const WORM: &str = "// My worm.
creature worm {
  anatomy {
    bone body {
      points = [(0, 0, 0), (0, 0.4, 0), (0, 0.8, 0)]
      radius = [0.2, 0.18, 0.1]
    }
  }
}
";

    struct Table {
        app: App,
        path: PathBuf,
    }

    impl Table {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("reload-{name}-{}", std::process::id()));
            fs::create_dir_all(&folder).unwrap();
            let path = folder.join("worm.flesh");
            fs::write(&path, WORM).unwrap();
            let creature = Creature::open(&path, &[]).unwrap();
            let camera = first_view(&creature.studio, false);
            let mut app = start_in(None, creature, camera, true);
            app.go_on_to(Instant::now());
            assert!(matches!(app.errands()[..], [Errand::Watch(_)]));
            let mut table = Self { app, path };
            table.touch();
            assert!(table.app.message.is_none(), "nothing has changed yet");
            table
        }

        fn touch(&mut self) {
            self.app.pick_up(Picked::Touched);
            self.app.go_on_to(Instant::now());
        }

        /// Changes the file by hand, as it is now.
        fn edit(&mut self, from: &str, to: &str) {
            let text = self.text();
            assert!(text.contains(from), "{text}");
            fs::write(&self.path, text.replacen(from, to, 1)).unwrap();
            self.touch();
        }

        fn text(&self) -> String {
            fs::read_to_string(&self.path).unwrap()
        }

        fn top(&self) -> f32 {
            self.app.studio.handles().last().unwrap().position.y
        }

        fn command(&mut self, action: Action) {
            self.app.answer(vec![action], None, false);
            self.app.go_on_to(Instant::now());
            self.settle();
        }

        /// Something that is not saved.
        fn work(&mut self) {
            self.app.studio.set_mirror(!self.app.studio.is_mirrored());
            self.app.changed = true;
            self.app.go_on_to(Instant::now());
            self.settle();
            assert!(self.app.is_unsaved());
        }

        /// Waits until it knows whether there is something to save.
        fn settle(&mut self) {
            for _ in 0..5000 {
                // Drawing takes note of a change, and nothing draws here.
                let has_changed = self.app.changed().is_some();
                if self.app.writing.is_none() && !self.app.is_unchecked && !has_changed {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
                self.app.go_on_to(Instant::now());
            }
            panic!("it never gets to know whether there is something to save");
        }
    }

    impl Drop for Table {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(self.path.parent().unwrap_or(Path::new("")));
        }
    }

    #[test]
    fn the_creature_changes_along_with_its_file() {
        let mut table = Table::new("along");
        table.app.camera.yaw += 0.5;
        let camera = table.app.camera;
        table.app.selected = Some("body.2".to_owned());
        table.edit("0.8, 0)]", "0.8, 0), (0, 1.2, 0)]");
        table.edit("0.1]", "0.1, 0.05]");
        assert!((table.top() - 1.2).abs() < 1e-3);
        assert!(!table.app.is_unsaved() && !table.app.asks_which());
        assert_eq!(table.app.camera, camera);
        assert_eq!(table.app.selected.as_deref(), Some("body.2"));

        // One step back, and it can be saved like that.
        let edited = table.text();
        table.command(Action::Undo);
        table.command(Action::Undo);
        assert!((table.top() - 0.8).abs() < 1e-3);
        assert!(table.app.is_unsaved());
        assert!(!table.app.studio.can_undo());
        table.command(Action::Save);
        assert!(!table.app.is_unsaved(), "{:?}", table.app.save_error);
        assert_eq!(table.text().matches("(0, ").count(), 3);
        table.touch();
        assert!(!table.app.is_unsaved() && table.app.studio.can_redo());
        table.command(Action::Redo);
        table.command(Action::Redo);
        assert!((table.top() - 1.2).abs() < 1e-3);
        table.command(Action::Save);
        assert_eq!(table.text().matches("(0, ").count(), 4);
        assert!(table.text().starts_with("// My worm.") && edited.starts_with("// My worm."));
    }

    #[test]
    fn the_edit_layer_in_hand_is_the_same_the_next_time() {
        let mut table = Table::new("layer");
        let in_hand = |table: &Table| table.app.studio.layer_in_hand().map(|layer| layer.label);
        table.command(Action::NewLayer);
        let layer = in_hand(&table);
        assert!(layer.is_some());
        table.command(Action::Save);
        let open = |table: &mut Table| {
            let creature = Creature::open(&table.path, &[]).unwrap();
            assert!(creature.studio.layer_in_hand().is_none());
            table.app.lay_down(creature);
        };
        open(&mut table);
        assert_eq!(in_hand(&table), layer);
        assert!(!table.app.is_unsaved());
        table.edit("0.8, 0)", "0.9, 0)");
        assert_eq!(in_hand(&table), layer);

        table.command(Action::PickLayer(None));
        open(&mut table);
        assert_eq!(in_hand(&table), None);

        // It says that it is gone, and how to get it back.
        let name = table.app.studio.edit_layers()[0].name.clone();
        assert!(table.app.studio.edit_layers()[0].is_empty);
        table.command(Action::DeleteSlider(name));
        let (message, _) = table.app.message.clone().unwrap();
        assert!(
            message.starts_with("Deleted") && message.contains("Undo"),
            "{message}"
        );
        assert!(table.app.studio.edit_layers().is_empty());
    }

    #[test]
    fn a_mistake_leaves_the_creature_alone_and_says_where_it_is() {
        for is_unsaved in [false, true] {
            let mut table = Table::new(&format!("mistake-{is_unsaved}"));
            if is_unsaved {
                table.work();
            }
            table.edit("(0, 0.8, 0)]", "(0, 0.9, ");
            assert!((table.top() - 0.8).abs() < 1e-3);
            assert!(!table.app.asks_which());
            let notice = table.app.notices[0].clone();
            assert!(notice.starts_with("worm.flesh:"), "{notice}");
            assert!(table.app.message.as_ref().unwrap().0.contains(&notice));
            // Nothing may write over it.
            let broken = table.text();
            table.command(Action::Save);
            assert_eq!(table.text(), broken);

            table.edit("(0, 0.9, ", "(0, 0.9, 0)]");
            assert_eq!(table.app.asks_which(), is_unsaved);
            assert!(table.app.notices.is_empty(), "{:?}", table.app.notices);
            if !is_unsaved {
                assert!((table.top() - 0.9).abs() < 1e-3);
            }
        }
    }

    #[test]
    fn unsaved_work_is_never_replaced_without_asking() {
        let mut table = Table::new("asking");
        table.work();
        table.edit("0.8, 0)", "0.9, 0)");
        assert!(table.app.asks_which() && (table.top() - 0.8).abs() < 1e-3);
        // Putting the file back answers it.
        table.edit("0.9, 0)", "0.8, 0)");
        assert!(!table.app.asks_which());

        table.edit("0.8, 0)", "0.9, 0)");
        table.app.key(Key::Escape);
        assert!(!table.app.asks_which());
        table.command(Action::Save);
        assert!(table.app.asks_which(), "it asks again");
        assert!(table.text().contains("0.9, 0)"));
        table.command(Action::KeepMine);
        assert!(table.text().contains("0.9, 0)"), "only Save writes");
        table.command(Action::Save);
        assert!(!table.app.is_unsaved() && !table.app.asks_which());
        assert!(table.text().contains("0.8, 0)") && !table.text().contains("0.9, 0)"));
    }

    #[test]
    fn taking_the_file_can_be_undone() {
        let mut table = Table::new("taking");
        table.work();
        table.edit("0.8, 0)", "0.9, 0)");
        table.app.key(Key::Enter);
        table.app.go_on_to(Instant::now());
        assert!((table.top() - 0.9).abs() < 1e-3);
        assert!(!table.app.is_unsaved() && !table.app.studio.is_mirrored());
        table.command(Action::Undo);
        assert!((table.top() - 0.8).abs() < 1e-3);
        assert!(table.app.is_unsaved() && table.app.studio.is_mirrored());
    }

    #[test]
    fn a_slider_or_an_expression_in_the_making_comes_first() {
        let mut table = Table::new("slider");
        assert!(table.app.studio.start_slider(None));
        table.edit("0.8, 0)", "0.9, 0)");
        assert!((table.top() - 0.8).abs() < 1e-3);
        table.app.studio.cancel_slider();
        table.app.go_on_to(Instant::now());
        assert!((table.top() - 0.9).abs() < 1e-3);

        assert!(table.app.studio.new_expression("grin"));
        table.edit("0.9, 0)", "0.8, 0)");
        assert!((table.top() - 0.9).abs() < 1e-3);
        table.app.studio.cancel_expression();
        table.app.changed = true;
        table.app.go_on_to(Instant::now());
        assert!((table.top() - 0.8).abs() < 1e-3);
    }

    #[test]
    fn sculpting_from_the_file_is_the_same_as_after_opening_it() {
        let arm = include_str!("../../samples/arm.flesh");
        let mut table = Table::new("sculpting");
        fs::write(&table.path, arm).unwrap();
        table.touch();
        table.app.studio.finish_clay();
        let opened = Creature::open(&table.path, &[]).unwrap();
        let mut opened = opened.studio;
        opened.finish_clay();
        let studio = &table.app.studio;
        assert_eq!(studio.strokes().len(), opened.strokes().len());
        for handle in opened.handles() {
            for x in -4..=4 {
                let p = handle.position + flesh_kernel::Vec3::new(x as f32 * 0.02, 0.013, 0.02);
                let [a, b] =
                    [studio, &opened].map(|studio| studio.resting_flesh().distance(p).value);
                assert!((a - b).abs() < 1e-6, "{a} and {b} at {p}");
            }
        }
        // A stroke more than the worm had can still be undone, down to the worm.
        table.command(Action::Undo);
        assert_eq!(table.app.studio.strokes().len(), 0);
        assert!((table.top() - 0.8).abs() < 1e-3);
    }
}
