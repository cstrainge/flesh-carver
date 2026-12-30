//! Opening, saving and exporting, and the questions about it.

use std::{error::Error, sync::Mutex};

use rayon::prelude::*;

use super::{opening::Source, *};
use crate::{
    engines::{self, Engine, EngineKind, Project},
    export::Exported,
};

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
        if self.is_bare || !self.studio.is_unsaved() {
            self.go_on();
        }
    }

    /// Does what was waiting, whether the creature is saved or not.
    pub(super) fn go_on(&mut self) {
        match self.next.take() {
            // The creature comes in the next step.
            Some(next) if self.waits_for_trip(&next) => {}
            Some(Next::New(clay)) => self.bring(Source::New(clay), None),
            Some(Next::From(name)) => match prefabs::model(&name) {
                // That one is ready already.
                Some(path) if shelf::is_sample(&path) => self.bring(Source::Demo, None),
                Some(path) => self.bring(Source::From(path), None),
                None => self.say(format!("{name} is not there anymore")),
            },
            Some(Next::Demo) => self.bring(Source::Demo, None),
            Some(Next::Open(path)) => self.bring(Source::Open(path), None),
            Some(Next::Quit) => {
                self.end_trip();
                self.keeper.finish();
                self.portrait.finish();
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
                self.bring(Source::Restore(leftover.work.clone()), Some(leftover));
            }
            Answer::ThrowAway => self.crashed.remove(0).throw_away(),
            Answer::Later => self.crashed.clear(),
        }
        self.redraw();
    }

    /// What was left behind by a crash is on the table again.
    pub(super) fn bring_back(&mut self, leftover: Leftover) {
        self.keeper.take_over(leftover);
        // Letting go of the others means they are offered the next time.
        let others = std::mem::take(&mut self.crashed);
        let mut back = "It's back. Press Save to keep it.".to_owned();
        if !others.is_empty() {
            back += " There is more from other windows, and you are asked about that at the next \
                     start.";
        }
        if let Some(missing) = self.missing() {
            back = format!("{back} {missing}");
        }
        self.say(back);
    }

    /// Puts a creature on the table, and leaves everything around it as it is.
    pub(super) fn lay_down(&mut self, creature: Creature) {
        self.studio = creature.studio;
        // That was about the one before.
        self.writing = None;
        self.path = creature.path;
        self.is_new = creature.is_new;
        self.is_sample = creature.is_sample;
        self.is_bare = false;
        self.is_unseen = self.waits_for_picture;
        self.notices = creature.notices;
        self.ground = None;
        self.tall = None;
        self.measuring = None;
        // Even the same file may have changed.
        self.reload = Reload::default();
        self.take_up_layer();
        if let Some(missing) = self.missing() {
            self.say(missing);
        }
        self.changed = true;
        self.redraw();
    }

    /// What to say about parts that cannot be shown.
    pub(super) fn missing(&self) -> Option<String> {
        let missing = missing(&self.notices)?;
        Some(match self.is_new {
            true => missing,
            false => format!("{missing} The file on disk is untouched."),
        })
    }

    /// Puts another creature on the table, whatever is on it.
    pub(super) fn show(&mut self, creature: Creature) {
        self.stop_playing();
        self.animate.forget();
        let starts_empty = creature.is_new && !creature.is_sample;
        self.message = None;
        self.lay_down(creature);
        // At first it is there to be looked at.
        self.show_bones = false;
        self.home = self.framed(first_view(&self.studio, starts_empty));
        self.camera = self.home;
        self.looks.clear();
        self.spot = None;
        self.turn = None;
        self.gliding = None;
        self.parked = None;
        self.aim = None;
        self.tool = first_tool(starts_empty);
        self.close_choices();
        self.hovered = None;
        self.selected = None;
        self.naming = None;
        self.save_error = None;
        self.hear_shown();
    }

    /// Linux may have nothing that shows a file dialog.
    pub fn miss_dialog(&mut self) {
        self.say("No file picked. If no window to pick one opened, install zenity and try again.");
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
        wants: Wants,
        picked: impl FnOnce(PathBuf) -> Picked + Send + 'static,
    ) {
        self.errands.push(Errand::File {
            dialog: Box::new(dialog),
            wants,
            picked: Box::new(picked),
        });
    }

    pub(super) fn browse(&mut self) {
        self.ask_for_file(self.dialog(), Wants::Open, Picked::Open);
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
        self.ask_for_file(
            self.dialog().set_file_name(name),
            Wants::Save,
            Picked::SaveAs,
        );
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
            self.keep_layer();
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
        self.ask_for_file(name, Wants::Save, Picked::Piece);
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
        if self.is_drawing || self.prefabs.is_empty() {
            return;
        }
        let is_soon = |prefab: &&Prefab| matches!(prefab.picture, Picture::Soon);
        let mut wanted = self.prefabs.iter().filter(is_soon);
        if !self.has_looked {
            // Reading them all can take a moment, but not as long as drawing one.
            self.has_looked = true;
            let wanted: Vec<_> = wanted.filter_map(Prefab::sketch).collect();
            self.is_drawing = true;
            self.errands.push(Errand::Work(Box::new(move || {
                Picked::Drawn(wanted.into_par_iter().map(prefabs::Sketch::find).collect())
            })));
        } else if let Some((path, does)) =
            wanted.find_map(|prefab| Some((prefab.drawn_from.clone()?, prefab.does)))
        {
            self.is_drawing = true;
            let is_watched = self.is_watched.clone();
            self.errands.push(Errand::Work(Box::new(move || {
                let picture = prefabs::draw(&path, does, &is_watched);
                Picked::Drawn(vec![(path, picture)])
            })));
        }
    }

    pub(super) fn close_choices(&mut self) {
        self.choices = None;
        self.prefabs = Vec::new();
        self.has_looked = false;
        // The graphics card is needed for something else now.
        let before = std::mem::replace(&mut self.is_watched, Arc::new(AtomicBool::new(true)));
        before.store(false, Ordering::Relaxed);
    }

    pub(super) fn ask_where_to_keep_body(&mut self) {
        let dialog = self.bare_dialog().add_filter("Creatures", &["flesh"]);
        // Where the app looks for them.
        let folder = prefabs::own_models();
        let dialog = match std::fs::create_dir_all(&folder) {
            Ok(()) => dialog.set_directory(folder),
            Err(_) => dialog,
        };
        let name = dialog.set_file_name(format!("{}.flesh", self.name()));
        self.ask_for_file(name, Wants::Save, Picked::Body);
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
        self.say(match path.parent() == Some(&prefabs::own_models()) {
            true => format!("You can start from {name} now, in the start screen under Yours."),
            false => format!("{name} is saved, but the start screen only shows those in the Starter Models folder."),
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
            .add_filter("GLB, for Godot and other engines", &["glb"])
            .add_filter("OBJ, only the quads", &["obj"])
            .set_file_name(format!("{}.fbx", self.name()));
        self.ask_for_file(dialog, Wants::Save, move |path| Picked::Export {
            path,
            order,
        });
    }

    pub(super) fn ask_where_to_print(&mut self) {
        let dialog = self
            .bare_dialog()
            .add_filter("STL, for any slicer", &["stl"])
            .set_file_name(format!("{}.stl", self.name()));
        let print = self.print;
        self.ask_for_file(dialog, Wants::Save, move |path| Picked::Print {
            path,
            print,
        });
    }

    /// Writes the creature as a solid, the way it stands there.
    pub(super) fn print(&mut self, mut path: PathBuf, print: Print) {
        if path.extension().is_none() {
            path.set_extension("stl");
        }
        self.studio.finish_clay();
        let flesh = self.studio.standing_flesh();
        let scars = self.studio.strokes().to_vec();
        let work = self.begin(if print.most.is_some() {
            "Cutting it into pieces"
        } else {
            "Casting it in one piece"
        });
        self.errands.push(Errand::Work(Box::new(move || {
            let told = export::print(&flesh, &scars, &print, &path);
            let told = told.unwrap_or_else(|error| format!("Nothing was exported: {error}"));
            drop(work);
            Picked::Exported(told)
        })));
    }

    /// Sends the creature where it went last time, with nothing to answer.
    pub(super) fn send_to_game(&mut self) {
        let last = self
            .prefs
            .folders()
            .project
            .and_then(|last| Project::open(&last).ok());
        match last {
            Some(project) => self.send(project, None),
            // The first time, or the project is gone.
            None => self.ask_where_to_send(),
        }
    }

    pub(super) fn ask_where_to_send(&mut self) {
        if !self.can_send() {
            return;
        }
        let endings = EngineKind::ALL.map(EngineKind::ending);
        let mut dialog = rfd::AsyncFileDialog::new()
            .set_title("Which game? Pick its .uproject, its project.godot or a Unity scene")
            .add_filter("Unreal, Godot or Unity project", &endings);
        // Next to the last one, or where Unreal puts them. The others have no such place.
        let last = self.prefs.folders().project;
        let last = last.and_then(|last| last.parent().map(Path::to_owned));
        let usual = last.unwrap_or(shelf::documents().join("Unreal Projects"));
        if usual.is_dir() {
            dialog = dialog.set_directory(usual);
        }
        self.ask_for_file(dialog, Wants::Open, Picked::Project);
    }

    pub(super) fn pick_project(&mut self, path: &Path) {
        match Project::open(path) {
            Ok(project) => {
                self.prefs.set_project(project.folder());
                self.send(project, None);
            }
            Err(error) => self.say(format!("Nothing was sent: {error}")),
        }
    }

    pub(super) fn ask_for_new_project(&mut self, kind: EngineKind) {
        if !self.can_send() {
            return;
        }
        if kind == EngineKind::Unity {
            return self.say("Make the project in Unity Hub, then send the creature there.");
        }
        let called = kind.name();
        if Engine::find(kind, self.prefs.folders().engine(kind)).is_none() {
            let dialog = rfd::AsyncFileDialog::new();
            let (dialog, wants) = match kind {
                EngineKind::Unreal => {
                    self.say("Unreal is hiding. Show me the folder it is in, such as UE_5.9.");
                    (
                        dialog.set_title("Which folder is Unreal in?"),
                        Wants::Folder,
                    )
                }
                EngineKind::Godot | EngineKind::Unity => {
                    self.say("Godot can be anywhere. Show me the program, just this once.");
                    (dialog.set_title("Where is the Godot program?"), Wants::Open)
                }
            };
            return self.ask_for_file(dialog, wants, move |path| Picked::Engine(kind, path));
        }
        let usual = match kind {
            // Where Unreal puts them.
            EngineKind::Unreal => shelf::documents().join("Unreal Projects"),
            EngineKind::Godot | EngineKind::Unity => shelf::documents().join("Godot Projects"),
        };
        let ending = kind.ending();
        let mut dialog = rfd::AsyncFileDialog::new()
            .set_title(format!("Name the new {called} project"))
            .add_filter(format!("{called} project"), &[ending])
            .set_file_name(format!("{}.{ending}", engines::name(self.name())));
        if std::fs::create_dir_all(&usual).is_ok() {
            dialog = dialog.set_directory(usual);
        }
        self.ask_for_file(dialog, Wants::Save, move |path| {
            Picked::NewProject(kind, path)
        });
    }

    /// Remembers where an engine is, and goes on to what that was for.
    pub(super) fn pick_engine(&mut self, kind: EngineKind, path: &Path) {
        match (Engine::picked(kind, path), kind) {
            (Some(engine), _) => {
                self.prefs.set_engine(kind, engine.place());
                self.ask_for_new_project(kind);
            }
            (None, EngineKind::Unreal) => {
                self.say("There is no Unreal in that folder. Nothing was made.");
            }
            (None, EngineKind::Godot | EngineKind::Unity) => {
                self.say("That is not Godot. Nothing was made.")
            }
        }
    }

    /// Makes a project, and opens it once the creature is in there.
    pub(super) fn make_project(&mut self, kind: EngineKind, path: &Path) {
        if !self.can_send() {
            return;
        }
        let Some(engine) = Engine::find(kind, self.prefs.folders().engine(kind)) else {
            return self.ask_for_new_project(kind);
        };
        match engine.create(path) {
            Ok(project) => {
                self.prefs.set_project(project.folder());
                self.send(project, Some(engine));
            }
            Err(error) => self.say(format!("No project was made: {error}")),
        }
    }

    /// Shows what is being done until the result is dropped.
    fn begin(&mut self, doing: &str) -> Arc<Work> {
        let work = Arc::new(Work {
            doing: Mutex::new(doing.to_owned()),
            since: self.now(),
        });
        self.works.push(Arc::downgrade(&work));
        self.redraw();
        work
    }

    fn can_send(&mut self) -> bool {
        if self.is_kept_by_slider() {
            return false;
        }
        if self.is_new {
            // Engines tell creatures apart by their names, and all new ones have the same.
            self.say("Save it first. The game needs a name to know it by.");
            return false;
        }
        if Arc::strong_count(&self.sending) > 1 {
            self.say("The last one is still on its way to the game.");
            return false;
        }
        true
    }

    /// An `engine` opens the project afterwards.
    fn send(&mut self, project: Project, engine: Option<Engine>) {
        if !self.can_send() {
            return;
        }
        let (name, to) = (engines::name(self.name()), project.name());
        let side = self.order.side / 1024;
        self.say(format!(
            "Sending {name} to {to} with {side}K textures. That takes a minute or two."
        ));
        let settings = project.settings(Settings {
            side: self.order.side,
            ..Settings::default()
        });
        let called = project.kind().name();
        let path = project.file(&name);
        let write = self.exporter(name.clone(), path, settings);
        let sending = self.sending.clone();
        let makes_new = engine.is_some();
        self.errands.push(Errand::Work(Box::new(move || {
            let send = || -> Result<(bool, bool), Box<dyn Error>> {
                let is_changed = project.prepare()?;
                project.hold(&name)?;
                project.release(&name, &write()?.moves)?;
                // A new one that does not open can be opened by hand.
                let opens = engine.is_some_and(|engine| engine.edit(&project).is_ok());
                Ok((is_changed && !makes_new, opens))
            };
            let told = match send() {
                Ok((_, true)) => format!(
                    "{name} is in {to}, and {called} is opening it. The first start takes a while."
                ),
                Ok((false, _)) => {
                    format!("{name} is in {to}. {called} takes it in when it is open.")
                }
                Ok((true, _)) => format!(
                    "{name} is in {to}, with a plugin that takes it in. If {called} is open, \
                     restart it once."
                ),
                Err(error) => format!("Nothing was sent: {error}"),
            };
            drop(sending);
            Picked::Exported(told)
        })));
    }

    /// Writes the creature for other tools. That takes a minute or more, so it happens on
    /// the side.
    pub(super) fn export(&mut self, mut path: PathBuf, order: Parcel) {
        if path.extension().is_none() {
            path.set_extension("fbx");
        }
        let settings = Settings {
            in_layers: order.in_layers,
            for_unreal: order.for_unreal,
            side: order.side,
            ..Settings::default()
        };
        let write = self.exporter(self.name().to_owned(), path, settings);
        self.errands.push(Errand::Work(Box::new(move || {
            let told = write().map_or_else(
                |error| format!("Nothing was exported: {error}"),
                |exported| exported.told,
            );
            Picked::Exported(told)
        })));
    }

    /// What writes the creature as it is now, at its real size, whatever is done to it
    /// meanwhile.
    fn exporter(
        &mut self,
        name: String,
        path: PathBuf,
        settings: Settings,
    ) -> impl FnOnce() -> Result<Exported, Box<dyn Error>> + Send + use<> {
        let armature = self.studio.shown_armature().clone();
        let original = self.studio.original();
        let size = Size {
            scale: self.studio.scale(),
            unit: None,
        };
        self.studio.finish_clay();
        let flesh = self.studio.resting_flesh();
        let work = self.begin("Turning flesh into quads");
        let moves = self.studio.moves().to_vec();
        let floor = self.studio.standing_on();
        let scars = self.studio.strokes().to_vec();
        let masks = self.studio.masks().to_vec();
        move || {
            export(
                &name,
                &armature,
                original.as_ref(),
                &flesh,
                &moves,
                Some(&floor),
                &scars,
                &masks,
                &path,
                &Settings { size, ..settings },
                &|doing| work.is(doing),
            )
        }
    }

    pub(super) fn finish_saving(&mut self, saved: Result<(), SaveError>) {
        self.is_unchecked = true;
        match saved {
            Ok(()) => {
                self.is_new = false;
                self.save_error = None;
                self.message = None;
                // A crash before the next image must not offer older work.
                self.check_unsaved_now();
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

/// Something that takes a while and is done on the side.
pub(super) struct Work {
    doing: Mutex<String>,
    since: Instant,
}

impl Work {
    fn is(&self, doing: String) {
        *self.doing.lock().expect("nobody panics") = doing;
    }

    /// What to show at this moment.
    pub fn told(&self, now: Instant) -> String {
        let doing = self.doing.lock().expect("nobody panics");
        match now.saturating_duration_since(self.since).as_secs() {
            0 => format!("{doing}..."),
            seconds => format!("{doing}... {}:{:02}", seconds / 60, seconds % 60),
        }
    }
}

/// What to say about parts of a creature that cannot be shown. `None` if there are none.
pub(super) fn missing(notices: &[String]) -> Option<String> {
    let first = notices.first()?;
    // Where in the file that is says nothing to an artist.
    let first = first.find('`').map_or(&**first, |start| &first[start..]);
    Some(match notices.len() - 1 {
        0 => format!("{first}."),
        1 => format!("{first}. 1 more thing is missing."),
        more => format!("{first}. {more} more things are missing."),
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::app::{first_view, start_in};

    #[test]
    fn exports_tell_what_they_do_and_what_stays_behind() {
        let folder = std::env::temp_dir().join(format!("flesh-tells-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("worm.flesh");
        let worm = "creature worm {\n  anatomy {\n    bone body {\n      \
                    points = [(0, 0, 0), (0, 0.4, 0), (0, 0.8, 0)]\n      \
                    radius = [0.2, 0.18, 0.1]\n    }\n  }\n}\n";
        fs::write(&path, worm).unwrap();
        let creature = Creature::open(&path, &[]).unwrap();
        let camera = first_view(&creature.studio, false);
        let mut app = start_in(None, creature, camera, true);
        let flesh = app.studio.resting_flesh();
        let run = [Vec3::new(0.2, 0.4, 0.0), Vec3::new(0.4, 0.4, 0.0)];
        let lock = flesh_kernel::Scar::lock(0.02, 0.5, &flesh, &run).unwrap();
        assert!(export::left_behind(&[vec![lock.clone()]]).is_some());
        assert!(export::left_behind(app.studio.strokes()).is_none());
        let row = lock.clone().with_row(flesh_kernel::FeatherRow {
            count: 3,
            quills: std::sync::Arc::default(),
        });
        let told = export::left_behind(&[vec![row]]).unwrap();
        assert!(told.contains("eathers"), "{told}");
        let told = export::print(
            &flesh,
            &[vec![lock.clone()]],
            &Print::default(),
            &folder.join("worm.stl"),
        );
        let told = told.unwrap();
        assert!(!told.contains("hair"), "{told}");
        // It reaches from the side of the worm to the tip of the hair, 0.6 of 0.98 m.
        let bytes = fs::read(folder.join("worm.stl")).unwrap();
        let wide = bytes[84..]
            .chunks(50)
            .map(|face| f32::from_le_bytes(face[12..16].try_into().unwrap()));
        let [low, high] = wide.fold([0.0_f32; 2], |[low, high], x| [low.min(x), high.max(x)]);
        assert!(high - low > 50.0, "no hair from {low} to {high}");

        app.errands();
        let order = Parcel {
            side: 64,
            ..app.order
        };
        app.export(folder.join("worm.fbx"), order);
        let now = app.now() + Duration::from_secs(75);
        app.go_on_to(now);
        let shown = app.desk().message.map(str::to_owned);
        assert_eq!(shown.as_deref(), Some("Turning flesh into quads... 1:15"));
        assert!(app.next_change(now).is_some(), "the seconds go on");
        for errand in app.errands() {
            if let Errand::Work(work) = errand {
                app.pick_up(work());
            }
        }
        app.go_on_to(app.now());
        let shown = app.desk().message.unwrap();
        assert!(shown.starts_with("Exported worm.fbx"), "{shown}");

        // Its hair comes along in what can show it, and a plain mesh says that it doesn't.
        for (file, has_hair) in [
            ("furry.fbx", true),
            ("furry.glb", true),
            ("furry.obj", false),
        ] {
            let path = folder.join(file);
            let told = export::export(
                "worm",
                app.studio.armature(),
                None,
                &flesh,
                &[],
                None,
                &[vec![lock.clone()]],
                &[],
                &path,
                &export::Settings {
                    side: 64,
                    ..export::Settings::default()
                },
                &|_| (),
            );
            let told = told.unwrap().told;
            assert_eq!(told.contains("hair"), !has_hair, "{told}");
            let bytes = fs::read(&path).unwrap();
            let is_in = bytes.windows(4).any(|part| part == b"hair");
            assert_eq!(is_in, has_hair, "{file}");
            if file.ends_with(".glb") {
                let text = String::from_utf8_lossy(&bytes);
                let pictures = text.split("\"uri\":\"").skip(1);
                let pictures: Vec<_> = pictures.filter_map(|rest| rest.split('"').next()).collect();
                assert!(pictures.len() > 3);
                for picture in pictures {
                    assert!(folder.join(picture).exists(), "{picture} is missing");
                }
            }
        }
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_creature_goes_to_a_game_in_one_go() {
        let folder = std::env::temp_dir().join(format!("flesh-send-{}", std::process::id()));
        let game = folder.join("Game");
        fs::create_dir_all(&game).unwrap();
        fs::write(game.join("Game.uproject"), "{}").unwrap();
        let project = Project::open(&game).unwrap();
        let path = folder.join("my worm.flesh");
        let worm = "creature worm {\n  anatomy {\n    bone body {\n      \
                    points = [(0, 0, 0), (0, 0.4, 0), (0, 0.8, 0)]\n      \
                    radius = [0.2, 0.18, 0.1]\n    }\n  }\n}\n";
        fs::write(&path, worm).unwrap();
        let creature = Creature::open(&path, &[]).unwrap();
        let camera = first_view(&creature.studio, false);
        let mut app = start_in(None, creature, camera, true);
        app.order.side = 64;
        app.errands();

        app.is_new = true;
        app.make_project(EngineKind::Unreal, &folder.join("Other.uproject"));
        assert!(!folder.join("Other").exists(), "it has no name yet");
        app.send(project.clone(), None);
        assert!(app.errands().is_empty(), "it has no name yet");
        app.is_new = false;
        app.send(project.clone(), None);
        let work = app.errands();
        app.send(project.clone(), None);
        assert!(app.errands().is_empty(), "one is still on its way");

        let ready = project.file("my_worm").with_file_name("ready");
        assert!(!ready.exists());
        for errand in work {
            let Errand::Work(work) = errand else {
                panic!("it needs nothing else");
            };
            let Picked::Exported(told) = work() else {
                panic!("it says how it went");
            };
            assert!(told.contains("restart"), "{told}");
        }
        assert!(ready.exists() && project.file("my_worm").exists());
        app.send(project, None);
        assert_eq!(app.errands().len(), 1, "the next one can go");
        fs::remove_dir_all(folder).unwrap();
    }
}
