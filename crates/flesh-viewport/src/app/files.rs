//! Opening, saving and exporting, and the questions about it.

use super::*;

impl App {
    /// Takes the keyboard from the field that has it. The panels hand over what was typed when
    /// they are drawn next, and then the rest follows.
    pub(super) fn finish_typing(&mut self, then: AfterTyping) {
        self.leave_field();
        self.after_typing = Some(then);
        self.redraw();
    }

    pub(super) fn leave_field(&mut self) {
        self.leaves_field = true;
    }

    /// Goes on to something else, but first asks about work that would be lost.
    pub(super) fn put_away(&mut self, next: Next) {
        if self.is_typing {
            return self.finish_typing(AfterTyping::PutAway(next));
        }
        if self.is_kept_by_slider() {
            return;
        }
        self.let_go();
        self.finish_tuning();
        self.next = Some(next);
        if !self.studio.is_unsaved() {
            self.go_on();
        }
    }

    /// Does what was waiting, whether the creature is saved or not.
    pub(super) fn go_on(&mut self) {
        match self.next.take() {
            // The creature comes in the next step.
            Some(next) if self.waits_for_trip(&next) => {}
            Some(Next::New(clay)) => self.show(Creature::start(clay)),
            Some(Next::From(name)) => {
                let path = prefabs::body(&name).ok_or(format!("there is no body called {name}"));
                self.show(
                    path.map_err(Into::into)
                        .and_then(|path| Creature::start_from(&path)),
                );
            }
            Some(Next::Demo) => self.show(Ok(Creature::demo())),
            Some(Next::Open(path)) => self.show(Creature::open(&path, &[])),
            Some(Next::Quit) => {
                self.end_trip();
                self.keeper.finish();
                self.is_done = true;
            }
            None => {}
        }
    }

    /// Does what the artist wants with the first thing that a crash left behind.
    pub(super) fn recover(&mut self, answer: Answer) {
        if self.crashed.is_empty() {
            return;
        }
        match answer {
            Answer::BringBack => {
                let leftover = self.crashed.remove(0);
                match Creature::restore(leftover.work.clone()) {
                    Ok(creature) => {
                        self.show(Ok(creature));
                        self.keeper.take_over(leftover);
                        // Letting go of the others means they are offered the next time.
                        let others = std::mem::take(&mut self.crashed);
                        self.say(if others.is_empty() {
                            "It's back. Press Save to keep it."
                        } else {
                            "It's back. Press Save to keep it. There is more from other \
                             windows, and you are asked about that at the next start."
                        });
                    }
                    Err(error) => {
                        self.say(format!("It could not be brought back: {error}"));
                    }
                }
            }
            Answer::ThrowAway => self.crashed.remove(0).throw_away(),
            Answer::Later => self.crashed.clear(),
        }
        self.redraw();
    }

    /// Puts another creature on the table, whatever is on it.
    pub(super) fn show(&mut self, creature: Result<Creature, Box<dyn std::error::Error>>) {
        let creature = match creature {
            Ok(creature) => creature,
            Err(error) => return self.say(error.to_string()),
        };
        self.stop_playing();
        self.animate.forget();
        self.studio = creature.studio;
        self.path = creature.path;
        self.is_new = creature.is_new;
        let starts_empty = creature.is_new && !creature.is_sample;
        self.notices = creature.notices;
        self.home = self.framed(first_view(&self.studio, starts_empty));
        self.camera = self.home;
        self.looks.clear();
        self.spot = None;
        self.turn = None;
        self.gliding = None;
        self.ground = None;
        self.tall = None;
        self.parked = None;
        self.aim = None;
        self.tool = first_tool(starts_empty);
        self.close_choices();
        self.has_begun = true;
        self.hovered = None;
        self.selected = None;
        self.naming = None;
        self.save_error = None;
        // Even the same file may have changed.
        self.reload = Reload::default();
        self.message = None;
        self.changed = true;
        self.redraw();
        self.hear_shown();
    }

    pub(super) fn dialog(&self) -> rfd::AsyncFileDialog {
        self.bare_dialog().add_filter("Creatures", &["flesh"])
    }

    /// A dialog that starts where the creature is.
    pub(super) fn bare_dialog(&self) -> rfd::AsyncFileDialog {
        let folder = self.path.as_ref().and_then(|path| path.parent());
        let folder = folder.map_or_else(shelf::shelf, |folder| folder.to_owned());
        let mut dialog = rfd::AsyncFileDialog::new();
        if folder.is_dir() {
            dialog = dialog.set_directory(folder);
        }
        dialog
    }

    /// Asks for a file without holding up the window.
    pub(super) fn ask_for_file(
        &mut self,
        dialog: rfd::AsyncFileDialog,
        saves: bool,
        picked: impl FnOnce(PathBuf) -> Picked + Send + 'static,
    ) {
        self.errands.push(Errand::File {
            dialog: Box::new(dialog),
            saves,
            picked: Box::new(picked),
        });
    }

    pub(super) fn browse(&mut self) {
        self.ask_for_file(self.dialog(), false, Picked::Open);
    }

    /// Saves the creature where it is. A new one first needs a name.
    pub(super) fn save(&mut self) {
        if self.is_kept_by_slider() {
            return;
        }
        if !self.studio.can_save() || self.is_new {
            return self.ask_where_to_save();
        }
        let saved = self.studio.save();
        self.finish_saving(saved);
    }

    pub(super) fn ask_where_to_save(&mut self) {
        if !self.studio.can_save() {
            return self
                .say("The demo arm cannot be saved. Start a new creature to keep your work.");
        }
        if self.is_kept_by_slider() {
            return;
        }
        let name = if self.is_new {
            // The dialog cannot start in a folder that is not there.
            if let Some(folder) = self.path.as_ref().and_then(|path| path.parent()) {
                let _ = std::fs::create_dir_all(folder);
            }
            format!("{}.flesh", self.name())
        } else {
            format!("{} copy.flesh", self.name())
        };
        self.ask_for_file(self.dialog().set_file_name(name), true, Picked::SaveAs);
    }

    pub(super) fn save_as(&mut self, picked: PathBuf) {
        let path = shelf::with_ending(&picked);
        if path != picked && path.exists() {
            // The dialog only asked about the name without the ending.
            let name = shelf::name(&path);
            return self.say(format!("There already is a {name}. Pick another name."));
        }
        let saved = self.studio.save_as(&path);
        if saved.is_ok() {
            self.path = Some(path);
        }
        self.finish_saving(saved);
    }

    pub(super) fn ask_where_to_keep(&mut self) {
        let joint = self
            .selected()
            .map(|handle| self.studio.handles()[handle].joint);
        self.keeping = joint.map(|joint| self.studio.armature().name(joint).to_owned());
        let dialog = self.bare_dialog().add_filter("Pieces", &["flesh"]);
        // Where the app looks for them.
        let dialog = match pieces::own_folder() {
            Some(folder) if std::fs::create_dir_all(&folder).is_ok() => {
                dialog.set_directory(folder)
            }
            _ => dialog,
        };
        let name = dialog.set_file_name("my_piece.flesh");
        self.ask_for_file(name, true, Picked::Piece);
    }

    /// Writes the limb that was selected as a piece, and has it ready to drag out.
    pub(super) fn keep_piece(&mut self, picked: &Path) {
        let path = shelf::with_ending(picked);
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        if path != picked && path.exists() {
            return self.say(format!("There already is a {name}. Pick another name."));
        }
        let joint = self.keeping.take();
        let joint = joint.and_then(|joint| self.studio.handle_named(&joint));
        let text = joint.and_then(|joint| self.studio.as_piece(joint, &name));
        // One that cannot be used is better not written.
        let is_good = |text: &String| pieces::read(&name, text).is_ok();
        let Some(text) = text.filter(is_good) else {
            return self.say("This limb cannot be a piece. Nothing was saved.");
        };
        if let Err(error) = std::fs::write(&path, text) {
            return self.say(format!("Nothing was saved: {error}"));
        }
        self.studio.find_pieces();
        let is_found = self.studio.piece_names().any(|piece| piece == name);
        if is_found {
            self.studio.set_piece(&name);
        }
        self.say(match is_found {
            true => format!("{name} is in the Pieces tool now, for every creature."),
            false => format!("{name} is saved, but the app only finds pieces in their folder."),
        });
    }

    /// Has the next picture drawn that is not there yet. One at a time, and only while
    /// somebody looks at them, so that the graphics card stays free.
    pub(super) fn draw_next(&mut self) {
        let is_soon = |prefab: &&Prefab| matches!(prefab.picture, Picture::Soon);
        let next = self.prefabs.iter().find(is_soon);
        if let Some(path) = next.and_then(|prefab| prefab.path.clone())
            && !self.is_drawing
        {
            self.is_drawing = true;
            self.errands.push(Errand::Work(Box::new(move || {
                let picture = prefabs::draw(&path);
                Picked::Drawn(path, picture)
            })));
        }
    }

    pub(super) fn close_choices(&mut self) {
        self.choices = None;
        self.prefabs = Vec::new();
    }

    pub(super) fn ask_where_to_keep_body(&mut self) {
        let dialog = self.bare_dialog().add_filter("Creatures", &["flesh"]);
        // Where the app looks for them.
        let folder = prefabs::own_bodies();
        let dialog = match std::fs::create_dir_all(&folder) {
            Ok(()) => dialog.set_directory(folder),
            Err(_) => dialog,
        };
        let name = dialog.set_file_name(format!("{}.flesh", self.name()));
        self.ask_for_file(name, true, Picked::Body);
    }

    /// Writes the creature as one to start others from. It stays the one that is worked on,
    /// saved or not.
    pub(super) fn keep_body(&mut self, picked: &Path) {
        let path = shelf::with_ending(picked);
        let name = shelf::name(&path);
        if path != picked && path.exists() {
            return self.say(format!("There already is a {name}. Pick another name."));
        }
        let Some([text, _]) = self.studio.contents() else {
            return self.say("This creature cannot be kept. Nothing was saved.");
        };
        if let Err(error) = std::fs::write(&path, text) {
            return self.say(format!("Nothing was saved: {error}"));
        }
        self.say(match path.parent() == Some(&prefabs::own_bodies()) {
            true => format!("You can start from {name} now, under Prefabs."),
            false => format!("{name} is saved, but the app only finds prefabs in their folder."),
        });
    }

    pub(super) fn ask_where_to_export(&mut self) {
        let order = self.order;
        if self.is_kept_by_slider() {
            return;
        }
        let dialog = self
            .bare_dialog()
            .add_filter("FBX, with bones", &["fbx"])
            .add_filter("OBJ, only the quads", &["obj"])
            .set_file_name(format!("{}.fbx", self.name()));
        self.ask_for_file(dialog, true, move |path| Picked::Export { path, order });
    }

    pub(super) fn ask_where_to_print(&mut self) {
        let dialog = self
            .bare_dialog()
            .add_filter("STL, for any slicer", &["stl"])
            .set_file_name(format!("{}.stl", self.name()));
        let print = self.print;
        self.ask_for_file(dialog, true, move |path| Picked::Print { path, print });
    }

    /// Writes the creature as a solid, the way it stands there.
    pub(super) fn print(&mut self, mut path: PathBuf, print: Print) {
        if path.extension().is_none() {
            path.set_extension("stl");
        }
        self.say("Casting it in one piece...");
        self.studio.finish_clay();
        let flesh = self.studio.standing_flesh();
        self.errands.push(Errand::Work(Box::new(move || {
            let told = export::print(&flesh, &print, &path);
            let told = told.unwrap_or_else(|error| format!("Nothing was exported: {error}"));
            Picked::Exported(told)
        })));
    }

    /// Writes the creature for other tools. That takes a minute or more, so it happens on
    /// the side.
    pub(super) fn export(&mut self, mut path: PathBuf, order: Parcel) {
        if path.extension().is_none() {
            path.set_extension("fbx");
        }
        self.say("Turning flesh into quads...");
        let (name, armature) = (self.name().to_owned(), self.studio.shown_armature().clone());
        let original = self.studio.original();
        let size = Size {
            scale: self.studio.scale(),
            unit: None,
        };
        self.studio.finish_clay();
        let flesh = self.studio.resting_flesh();
        let moves = self.studio.moves().to_vec();
        let floor = self.studio.standing_on();
        let scars = self.studio.strokes().to_vec();
        let masks = self.studio.masks().to_vec();
        self.errands.push(Errand::Work(Box::new(move || {
            let settings = Settings {
                in_layers: order.in_layers,
                for_unreal: order.for_unreal,
                side: order.side,
                size,
                ..Settings::default()
            };
            let told = export(
                &name,
                &armature,
                original.as_ref(),
                &flesh,
                &moves,
                Some(&floor),
                &scars,
                &masks,
                &path,
                &settings,
            );
            let told = told.map_or_else(
                |error| format!("Nothing was exported: {error}"),
                |exported| exported.told,
            );
            Picked::Exported(told)
        })));
    }

    pub(super) fn finish_saving(&mut self, saved: Result<(), SaveError>) {
        self.is_unchecked = true;
        match saved {
            Ok(()) => {
                self.is_new = false;
                self.save_error = None;
                self.message = None;
                // A crash before the next image must not offer older work.
                self.check_unsaved();
                if let Some(older) = self.studio.take_merged() {
                    let older = older.file_name().unwrap_or_default().to_string_lossy();
                    self.say(format!(
                        "Everything is in one file now. {older} is not needed any more."
                    ));
                }
                self.go_on();
            }
            Err(error) => {
                eprintln!("{error}");
                let why = match error {
                    SaveError::ChangedOnDisk(_) => {
                        self.check_file();
                        format!("{error}. Save as keeps yours under another name.")
                    }
                    SaveError::Write(..) => error.to_string(),
                };
                self.next = None;
                self.say(why.clone());
                self.save_error = Some(why);
            }
        }
    }
}
