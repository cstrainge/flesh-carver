//! Records a [trip](crate::trip) through the app, and goes on one again.
//!
//! Everything that comes in from the window is told to [`App::hear`] first. A new way in has to
//! do the same, or a trip that used it goes another way when it is replayed.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use flesh_creature::Draft;

use super::{App, Drag, Errand, Next, Picked, Tool};
use crate::{
    Studio,
    desk::Action,
    hand::Point,
    prefs::Preference,
    shelf::{self, Creature},
    trip::{self, Outcome, Shutter, Start, Step, Table, Trip, reveal},
};

/// A second press on the key for marks within this time asks why.
const WHY: Duration = Duration::from_secs(6);

/// What a trip needs to know from one step to the next.
pub(super) struct Travel {
    trip: Option<Trip>,
    /// Where trips go, and what the program was built from.
    folder: PathBuf,
    pub(super) build: String,
    /// The moment that it is, if that is not up to the clock.
    clock: Option<Instant>,
    /// Whether this is a trip that somebody else made. Then nothing outside changes.
    pub(super) is_replay: bool,
    /// Whether shortcuts go with Cmd.
    pub(super) has_cmd: bool,
    /// When the image began that is being made, and when it was clear what to draw.
    image: Option<(Instant, Option<Instant>)>,
    marked: Option<Instant>,
    asks_why: bool,
    wants_picture: bool,
}

impl Default for Travel {
    fn default() -> Self {
        Self {
            trip: None,
            folder: shelf::shelf().join("Recordings"),
            build: String::new(),
            clock: None,
            is_replay: false,
            has_cmd: cfg!(target_os = "macos"),
            image: None,
            marked: None,
            asks_why: false,
            wants_picture: false,
        }
    }
}

impl Travel {
    /// How many moments are marked, while a trip is recorded.
    pub(super) fn marks(&self) -> Option<usize> {
        self.trip.as_ref().map(|trip| trip.marks)
    }

    /// The mark that a word is being typed for.
    pub(super) fn why(&self) -> Option<usize> {
        self.marks().filter(|_| self.asks_why)
    }
}

impl App {
    /// The moment that it is. While a trip is recorded or replayed that is when the last step
    /// came, so that both see the same.
    pub(super) fn now(&self) -> Instant {
        self.travel.clock.unwrap_or_else(Instant::now)
    }

    /// Writes a step down, if a trip is being recorded.
    pub(super) fn hear(&mut self, step: impl FnOnce() -> Step) {
        if let Some(trip) = &mut self.travel.trip {
            self.travel.clock = Some(trip.hear(step()));
        }
    }

    pub(super) fn hear_move(&mut self, to: Point) {
        if let Some(trip) = &mut self.travel.trip {
            let place = [to.x, to.y];
            // With nothing in hand, only the last place before an image counts.
            self.travel.clock = Some(match (&self.drag, &self.aim) {
                (None, None) => trip.hear_idle(place),
                _ => trip.hear(Step::Moved(place)),
            });
        }
    }

    /// An image begins, and it is this moment in it.
    pub(super) fn hear_image(&mut self, now: Instant) -> Instant {
        if self.travel.trip.is_none() {
            return self.travel.clock.unwrap_or(now);
        }
        self.travel.image = Some((Instant::now(), None));
        self.hear(|| Step::Image);
        self.now()
    }

    /// It is clear what to draw.
    pub(super) fn hear_thought(&mut self) {
        if let Some((_, thought @ None)) = &mut self.travel.image {
            *thought = Some(Instant::now());
        }
    }

    /// Say so when all of an image was handed to the graphics card and the window.
    pub fn drawn(&mut self) {
        let Some((began, thought)) = self.travel.image.take() else {
            return;
        };
        let micros = |time: Duration| u32::try_from(time.as_micros()).unwrap_or(u32::MAX);
        let thought = thought.unwrap_or_else(Instant::now);
        self.hear(|| Step::Took {
            thinking: micros(thought - began),
            drawing: micros(thought.elapsed()),
        });
    }

    /// Whether each step has to be done before the next, to be the same in a replay.
    pub(super) fn is_on_trip(&self) -> bool {
        self.travel.trip.is_some() || self.travel.is_replay
    }

    /// Writes down what the creature is like now, if that is known.
    pub(super) fn hear_edit(&mut self, draft: Option<&Draft>) {
        if self.travel.trip.is_none() {
            return;
        }
        let texts = match draft {
            Some(draft) => Some(draft.texts.clone()),
            None => self.studio.clean_texts().cloned(),
        };
        if let (Some(trip), Some(texts)) = (&mut self.travel.trip, texts) {
            trip.keep(texts);
        }
    }

    pub(super) fn hear_picked(&mut self, picked: &Picked) {
        let name = |path: &PathBuf| {
            let name = path.file_name().unwrap_or_default();
            name.to_string_lossy().into_owned()
        };
        self.hear(|| match picked {
            Picked::Open(path) => Step::Picked(Outcome::Opened(name(path))),
            Picked::SaveAs(path) => Step::Picked(Outcome::SavedAs(name(path))),
            Picked::Export { path, .. } | Picked::Print { path, .. } => {
                Step::Picked(Outcome::Exported(name(path)))
            }
            Picked::Project(path) | Picked::Engine(_, path) | Picked::NewProject(_, path) => {
                Step::Picked(Outcome::Project(name(path)))
            }
            Picked::Piece(path) => Step::Picked(Outcome::Piece(name(path))),
            Picked::Body(path) => Step::Picked(Outcome::Body(name(path))),
            Picked::Exported(told) => Step::Picked(Outcome::Told(told.clone())),
            // It changes nothing yet. What the artist takes from it is in what they ask for then.
            Picked::PrefsTo { .. } | Picked::PrefsFrom(_) => {
                Step::Picked(Outcome::Told("The preferences.".to_owned()))
            }
            Picked::Touched | Picked::Drawn(..) | Picked::Made(_) => Step::Picked(Outcome::Touched),
            #[cfg(target_os = "macos")]
            Picked::Quit => Step::Closing,
        });
    }

    pub(super) fn hear_answer(&mut self, actions: &[Action], is_pressing: bool) {
        let ends_tuning = self.tuning.is_some() && !is_pressing;
        if actions.is_empty() && !ends_tuning && self.after_typing.is_none() {
            return;
        }
        self.hear(|| Step::Asked {
            // Only names of files, not where they are.
            actions: actions
                .iter()
                .map(|action| match action {
                    Action::Open(path) => Action::Open(path.file_name().unwrap_or_default().into()),
                    action => action.clone(),
                })
                .collect(),
            is_pressing,
        });
    }

    pub(super) fn hear_shown(&mut self) {
        if self.travel.trip.is_some()
            && let Some(table) = self.table()
        {
            self.hear(|| Step::Shown(Box::new(table)));
        }
    }

    pub(super) fn hear_reread(&mut self) {
        if let Some(texts) = self.studio.contents() {
            self.hear(|| Step::Reread(texts));
        }
    }

    /// Tells it what the program was built from, for the trips.
    pub fn set_build(&mut self, build: &str) {
        build.clone_into(&mut self.travel.build);
    }

    /// All that somebody needs to go on from here in the same way.
    fn table(&self) -> Option<Table> {
        let studio = &self.studio;
        let name = |path: &Path| shelf::name(path);
        let first = [Action::Pick(self.tool)];
        let feature = studio.feature().map(Action::Feature);
        let piece = studio.piece().map(|piece| Action::Piece(piece.to_owned()));
        let mask = studio.picked_mask().map(Action::PickMask);
        let settings = first.into_iter().chain(feature.or(piece)).chain(mask);
        let settings = settings.chain([
            Action::Sculpt(studio.brushes()),
            Action::PickStrokes(self.picks_strokes),
            Action::Brush(studio.brush()),
            Action::MaskBrush(studio.mask_brush()),
            Action::Muscles(studio.muscle_kind()),
            Action::Pull(studio.pull_kind()),
            Action::Growth(studio.growth()),
            Action::Drawn(studio.drawn()),
            Action::HideZone(studio.hide_zone()),
            Action::DrawRibs(studio.draws_ribs()),
            Action::ShapeSpot(studio.shapes_spot()),
            Action::FattenSpot(studio.fattens_spot()),
            Action::Stuff(studio.stuffs()),
            Action::PullSkin(studio.pulls_skin()),
            Action::PoseEyes(studio.eyes_together()),
            Action::LimbFollows(self.limb_follows),
            Action::Depth(studio.depth()),
            Action::Taper(self.studio.brushes().tapers),
            Action::ShowBones(self.show_bones),
            Action::ShowGround(self.shows_ground),
            Action::Latch(self.latched),
            Action::Prefer(Preference::Keymap(self.keymap.clone())),
            Action::BoneStrength(self.bone_strength),
            Action::Prefer(Preference::Clay(self.clay)),
        ]);
        let linked = studio.linked().into_iter();
        Some(Table {
            name: self.path.as_deref().map_or("creature".to_owned(), name),
            is_new: self.is_new,
            flexes: studio.flexes(),
            is_unsaved: studio.is_unsaved(),
            size: studio.size_at_first(),
            texts: studio.contents()?,
            inherited: trip::inherited(studio.document.as_ref()?),
            camera: self.camera,
            home: self.home,
            light: self.parked,
            has_own_place: self.has_own_place,
            is_choosing: self.choices.is_some(),
            starts_over: studio.starts_over() == Some(true),
            finished: studio
                .finished()
                .map(|limb| studio.armature().name(limb).to_owned()),
            linked: linked
                .map(|limb| studio.armature().name(limb).to_owned())
                .collect(),
            settings: settings.collect(),
        })
    }

    /// Records from here on. What is selected is let go first, because the trip starts with
    /// nothing in hand when it is replayed.
    pub(super) fn record(&mut self) {
        if self.travel.trip.is_some() || self.travel.is_replay || self.is_kept_by_slider() {
            return;
        }
        self.let_go();
        self.finish_tuning();
        self.deselect();
        // A check that is still on its way knows an older creature than the trip starts with.
        self.check_unsaved_now();
        let Some(table) = self.table() else {
            return self.say("This creature has no file, so there is nothing to record.");
        };
        let start = Start::now(&self.travel.build, table);
        match Trip::start(&self.travel.folder, start) {
            Ok(trip) => self.travel.trip = Some(trip),
            Err(error) => return self.say(format!("It cannot be recorded: {error}")),
        }
        // What the window said before.
        let (sheet, held, pen, cursor) = (self.sheet, self.pressed_keys, self.pen, self.cursor);
        let (is_covered, is_typing) = (self.is_covered, self.is_typing);
        self.hear(|| Step::Sheet(sheet));
        self.hear(|| Step::Panels {
            is_covered,
            is_typing,
        });
        self.hear(|| Step::Held(held));
        self.hear(|| Step::Pen(pen));
        self.hear(|| Step::Moved([cursor.x, cursor.y]));
        if let Some(layer) = self.studio.layer_name() {
            self.hear(|| Step::Asked {
                actions: vec![Action::PickLayer(Some(layer))],
                is_pressing: false,
            });
        }
        self.say(
            self.keymap
                .tell("Recording. Press `T` when something sucks."),
        );
    }

    /// Ends the recording and shows its file.
    pub(super) fn stop_recording(&mut self) {
        let Some(finished) = self.end_trip() else {
            return;
        };
        match finished {
            Ok(path) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                self.say(format!("The recording is saved: {name}"));
                self.errands.push(Errand::Work(Box::new(move || {
                    let name = path.display();
                    Picked::Exported(match reveal(&path) {
                        Ok(()) => format!("Send this file to Claude: {name}"),
                        Err(_) => format!("The recording is in {name}"),
                    })
                })));
            }
            Err(error) => self.say(format!("Some of the recording is missing: {error}")),
        }
    }

    /// The same without a word, for when the app quits.
    pub(super) fn end_trip(&mut self) -> Option<std::io::Result<PathBuf>> {
        let trip = self.travel.trip.take()?;
        self.travel.clock = None;
        self.travel.image = None;
        self.travel.marked = None;
        self.travel.asks_why = false;
        self.redraw();
        Some(trip.finish())
    }

    /// Marks this moment as one that sucks. Starts to record if nobody did, because then at
    /// least the creature as it is now is there to look at. Soon after another mark, asks for
    /// a word about that one instead.
    pub(super) fn mark(&mut self) {
        if self.travel.is_replay {
            return;
        }
        let is_late = self.travel.trip.is_none();
        if is_late {
            self.record();
        }
        let now = self.now();
        let is_again = |when: Instant| now.saturating_duration_since(when) < WHY;
        if self.travel.marked.is_some_and(is_again) {
            self.travel.asks_why = true;
            self.message = None;
            return self.redraw();
        }
        let Some(trip) = &mut self.travel.trip else {
            return;
        };
        trip.marks += 1;
        let mark = trip.marks;
        self.hear(|| Step::Marked(mark));
        self.travel.marked = Some(now);
        self.travel.wants_picture = true;
        self.say(self.keymap.tell(if is_late {
            "Marked, and recording from here on. Press `T` again to say why."
        } else {
            "Marked. Press `T` again to say why."
        }));
    }

    /// Takes a word about the last mark, or none if it is empty.
    pub(super) fn say_why(&mut self, text: &str) {
        self.travel.asks_why = false;
        self.travel.marked = None;
        let text = text.trim();
        if !text.is_empty()
            && let Some(mark) = self.travel.marks()
        {
            self.hear(|| Step::Said {
                mark,
                text: text.to_owned(),
            });
        }
        self.redraw();
    }

    /// Whether the next image that the window shows has to be kept with a mark, since this was
    /// last asked.
    pub fn shutter(&mut self) -> Option<Shutter> {
        let wants_picture = std::mem::take(&mut self.travel.wants_picture);
        let trip = self.travel.trip.as_ref().filter(|_| wants_picture)?;
        Some(trip.shutter())
    }

    /// Where recordings go from now on.
    pub fn set_trips(&mut self, folder: &Path) {
        folder.clone_into(&mut self.travel.folder);
    }

    /// Whether something is in hand right now.
    #[cfg(test)]
    pub(crate) fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// What somebody was doing when a trip began. All that it saves goes into the folder.
    pub(crate) fn on_trip(
        start: &Start,
        folder: &Path,
        began: Instant,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let table = &start.table;
        let mut app = super::start_in(None, creature(table, folder)?, table.camera, true);
        app.travel.is_replay = true;
        app.travel.has_cmd = start.has_cmd;
        app.travel.clock = Some(began);
        app.lay(table);
        Ok(app)
    }

    /// Sets everything around the creature as it was.
    fn lay(&mut self, table: &Table) {
        self.choices = None;
        self.has_own_place = table.has_own_place;
        for action in &table.settings {
            self.act(action.clone());
        }
        self.tuning = None;
        let linked = table.linked.iter();
        let linked: Vec<_> = linked
            .filter_map(|name| self.studio.armature().find(name))
            .collect();
        self.studio.link(&linked);
        let finished = table.finished.as_deref();
        let finished = finished.and_then(|name| self.studio.armature().find(name));
        self.studio.set_finished(finished);
        self.studio.set_starts_over(table.starts_over);
        self.camera = table.camera;
        self.home = table.home;
        self.parked = table.light;
        self.choices = table.is_choosing.then(Vec::new);
        self.message = None;
    }

    /// Does a step of a trip again, at this moment.
    pub(crate) fn redo_step(&mut self, step: &Step, now: Instant, folder: &Path) {
        self.travel.clock = Some(now);
        match step {
            Step::Sheet(sheet) => self.set_sheet(*sheet),
            Step::Panels {
                is_covered,
                is_typing,
            } => self.set_panels(*is_covered, *is_typing),
            Step::Held(held) => self.set_modifiers(*held),
            Step::Pen(pen) => self.set_pen(*pen),
            Step::Moved([x, y]) => self.moved(Point::new(*x, *y)),
            Step::Button(button, is_down) => self.button(*button, *is_down),
            Step::Wheel(by) => self.wheel(*by),
            Step::Pinch(amount) => self.pinch(*amount),
            Step::Key(key) => self.key(key.clone()),
            Step::KeyUp(key) => self.key_up(key),
            Step::LookAway => self.look_away(),
            Step::Asked {
                actions,
                is_pressing,
            } => self.answer(actions.clone(), None, *is_pressing),
            Step::Image => {
                self.go_on_to(now);
                let brush = self.desk().ring.map(|ring| ring.at);
                self.set_brush(brush);
            }
            Step::Took { .. } => {
                self.frame();
                self.changed();
                self.next_change(now);
            }
            Step::Picked(Outcome::SavedAs(name)) => self.save_as(folder.join(name)),
            Step::Picked(Outcome::Piece(name)) => self.keep_piece(&folder.join(name)),
            Step::Picked(Outcome::Body(name)) => self.keep_body(&folder.join(name)),
            Step::Picked(Outcome::Opened(name)) | Step::Dropped(name) => {
                self.drop_file(folder.join(name));
            }
            Step::Picked(_) => {}
            Step::Closing => self.quit(),
            Step::Shown(table) => match creature(table, folder) {
                Ok(creature) => {
                    self.show(creature);
                    self.lay(table);
                }
                Err(error) => self.say(error.to_string()),
            },
            Step::Reread(texts) => {
                self.become_like(texts, folder, false);
            }
            Step::Edit(_) | Step::Marked(_) | Step::Said { .. } | Step::Picture { .. } => {}
        }
        // Nobody is there to do them.
        self.errands.clear();
        self.leaves_field = false;
    }

    /// Makes the creature the same as this one, and keeps all else. Undo brings back what was
    /// there. Returns whether that worked.
    pub(crate) fn become_like(
        &mut self,
        texts: &[String; 2],
        folder: &Path,
        is_unsaved: bool,
    ) -> bool {
        let path = self.path.clone().unwrap_or(folder.join("creature.flesh"));
        let document = flesh_creature::Document::restore(
            &path,
            Draft {
                texts: texts.clone(),
                saved: self
                    .studio
                    .document
                    .as_ref()
                    .map(|own| own.saved())
                    .unwrap_or_default(),
            },
        );
        let is_done = document.is_ok_and(|document| self.studio.reread(document));
        if is_unsaved {
            self.studio.set_unsaved();
        }
        self.changed = true;
        is_done
    }

    /// Whether going on to something else has to wait for the trip to say what it was.
    pub(super) fn waits_for_trip(&self, next: &Next) -> bool {
        self.travel.is_replay && !matches!(next, Next::Quit)
    }

    /// What the app has to say right now.
    pub fn message(&self) -> Option<&str> {
        self.message.as_ref().map(|(text, _)| &**text)
    }

    /// In a word or two, what the hand is doing with the button down.
    pub fn deed(&self) -> &'static str {
        match self.drag {
            Some((_, Drag::Orbit)) => "turning the view",
            Some((_, Drag::Pan)) => "sliding the view",
            Some((_, Drag::Zoom)) => "zooming",
            Some((_, Drag::Box)) => "drawing a box around parts",
            Some((_, Drag::Done)) => "adding to what is selected",
            Some((_, Drag::Bare)) => "nothing, because nothing was picked",
            Some(_) => match self.tool {
                Tool::Select => "moving what is selected",
                tool => tool.card().label,
            },
            None if self.is_over_panel() => "on a panel",
            None => "nothing",
        }
    }
}

/// Puts a creature from a trip into the folder and opens it. It waits for its clay, so that it
/// is the same each time.
fn creature(table: &Table, folder: &Path) -> Result<Creature, Box<dyn std::error::Error>> {
    // The names come from someone else's file, and must not lead out of the folder.
    let place = |name: &str| {
        let name = Path::new(name).file_name().unwrap_or("creature".as_ref());
        let mut name = name.to_owned();
        name.push(".flesh");
        folder.join(name)
    };
    for (name, text) in &table.inherited {
        std::fs::write(place(name), text)?;
    }
    let path = place(&table.name);
    let mut saved = String::new();
    if !table.is_new {
        saved = table.texts.join("\n");
        std::fs::write(&path, &saved)?;
    }
    let draft = Draft {
        texts: table.texts.clone(),
        saved: [saved, String::new()],
    };
    let studio = Studio::restore(&path, draft)?;
    let mut studio = studio.ok_or("it has nothing to draw")?;
    if !table.is_unsaved {
        studio.set_clean();
    }
    studio.set_size_at_first(table.size);
    if table.flexes {
        studio.flex_when_played();
    }
    Ok(Creature {
        studio,
        path: Some(path),
        is_new: table.is_new,
        notices: Vec::new(),
        is_sample: false,
    })
}

#[cfg(test)]
impl App {
    /// Ends the trip and tells where it is.
    pub(crate) fn finish_trip(&mut self) -> PathBuf {
        self.end_trip().expect("it was recorded").unwrap()
    }
}
