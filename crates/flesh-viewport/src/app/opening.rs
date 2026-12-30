//! Creatures on their way to the table.
//!
//! All the work happens on another thread, so the window goes on meanwhile. A creature only
//! shows once it is whole: one without its sculpting looks like a broken file.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use flesh_creature::Clay;

use super::*;
use crate::{
    demo::clawed_arm,
    desk::Opening as Shown,
    recovery::{Leftover, Work},
};

/// What takes less than this comes without a word. A card that is gone at once only startles.
const SILENCE: Duration = Duration::from_millis(150);
/// For how long the card stays if it did show.
const LEAST: Duration = Duration::from_millis(400);
/// How often to tell how far it is.
const TICK: Duration = Duration::from_millis(50);

/// Where a creature comes from.
pub(super) enum Source {
    New(Clay),
    /// A new one that is like the one in this file.
    From(PathBuf),
    Demo,
    Open(PathBuf),
    /// What a crash left behind.
    Restore(Work),
    /// One that only lacks its sculpting.
    Finish(Box<Creature>),
}

/// How far a creature is. The thread that makes it writes, and the window reads.
#[derive(Clone, Default)]
pub struct Progress(Arc<Count>);

#[derive(Default)]
struct Count {
    done: AtomicUsize,
    all: AtomicUsize,
    is_off: AtomicBool,
}

impl Progress {
    pub fn set(&self, [done, all]: [usize; 2]) {
        self.0.done.store(done, Ordering::Relaxed);
        self.0.all.store(all, Ordering::Relaxed);
    }

    fn strokes(&self) -> [usize; 2] {
        [&self.0.done, &self.0.all].map(|count| count.load(Ordering::Relaxed))
    }

    fn stop(&self) {
        self.0.is_off.store(true, Ordering::Relaxed);
    }

    /// Whether nobody waits for it anymore.
    pub fn is_off(&self) -> bool {
        self.0.is_off.load(Ordering::Relaxed)
    }
}

/// A creature on its way.
pub(super) struct Opening {
    name: String,
    /// Tells it from others that were given up.
    number: usize,
    progress: Progress,
    /// When somebody asked for it. The sample arm gets ready before anybody does.
    asked: Option<Instant>,
    /// When the card came up.
    shown: Option<Instant>,
    /// It is ready, but may have to wait for the card.
    made: Option<Result<Box<Creature>, String>>,
    /// It is on the table, and the window draws its first picture.
    is_on_table: bool,
    leftover: Option<Leftover>,
}

impl Drop for Opening {
    fn drop(&mut self) {
        self.progress.stop();
    }
}

impl Source {
    fn name(&self) -> String {
        match self {
            Self::New(_) => "a new creature".into(),
            Self::From(path) | Self::Open(path) => shelf::name(path),
            Self::Demo => "the arm".into(),
            Self::Restore(work) => shelf::name(&work.path),
            Self::Finish(creature) if creature.is_sample => "the arm".into(),
            Self::Finish(creature) => creature.path.as_deref().map_or(String::new(), shelf::name),
        }
    }

    /// Does all of the work. Returns what is wrong with it if it cannot be opened, or nothing if
    /// it was given up.
    fn make(self, progress: &Progress) -> Option<Result<Box<Creature>, String>> {
        let made = match self {
            Self::New(clay) => Creature::start(clay),
            Self::From(path) => Creature::start_from(&path),
            Self::Demo => Ok(Creature::demo_quickly()),
            Self::Open(path) => Creature::open(&path, &[]),
            Self::Restore(work) => Creature::restore(work),
            Self::Finish(creature) => Ok(*creature),
        };
        let mut creature = match made {
            Ok(creature) => creature,
            Err(error) => return Some(Err(error.to_string())),
        };
        let is_whole = creature.studio.make_whole(progress);
        is_whole.then(|| Ok(Box::new(creature)))
    }
}

impl App {
    /// Has a creature made on the side. Whatever was on its way before is given up.
    pub(super) fn bring(&mut self, source: Source, leftover: Option<Leftover>) {
        self.message = None;
        self.close_choices();
        let now = Instant::now();
        // Whatever else is picked, the sample is not needed anymore.
        let spare = self.spare.take();
        if matches!(source, Source::Demo) {
            // It is there already, or nearly.
            if let Some(creature) = spare {
                let mut opening = self.opening_of(&source, None, Some(now));
                opening.made = Some(Ok(creature));
                self.opening = Some(opening);
                return self.tend_opening(now);
            }
            if let Some(opening) = self.opening.as_mut().filter(|it| it.asked.is_none()) {
                opening.asked = Some(now);
                return self.redraw();
            }
        }
        self.start_making(source, leftover, Some(now));
    }

    fn start_making(&mut self, source: Source, leftover: Option<Leftover>, asked: Option<Instant>) {
        let opening = self.opening_of(&source, leftover, asked);
        let (number, progress) = (opening.number, opening.progress.clone());
        self.opening = Some(opening);
        self.errands.push(Errand::Work(Box::new(move || {
            Picked::Made(Made {
                number,
                creature: source.make(&progress),
            })
        })));
        self.redraw();
    }

    fn opening_of(
        &mut self,
        source: &Source,
        leftover: Option<Leftover>,
        asked: Option<Instant>,
    ) -> Opening {
        self.openings += 1;
        Opening {
            name: source.name(),
            number: self.openings,
            progress: Progress::default(),
            asked,
            shown: None,
            made: None,
            is_on_table: false,
            leftover,
        }
    }

    /// Takes the creature off the table until it is whole, and has that done on the side. For a
    /// window that has just opened.
    pub(super) fn finish_first(&mut self, creature: Creature) {
        let asked = (!creature.is_sample).then(Instant::now);
        self.start_making(Source::Finish(Box::new(creature)), None, asked);
    }

    /// One of them is ready.
    pub(super) fn take_made(&mut self, made: Made) {
        // It may have been given up since.
        if let Some(opening) = &mut self.opening
            && opening.number == made.number
            && let Some(creature) = made.creature
        {
            opening.made = Some(creature);
            self.tend_opening(Instant::now());
        }
        self.redraw();
    }

    /// Goes on with the creature that is on its way. Call it with each image.
    pub(super) fn tend_opening(&mut self, now: Instant) {
        let Some(opening) = &mut self.opening else {
            return;
        };
        let is_late = opening.asked.is_some_and(|asked| now >= asked + SILENCE);
        if is_late && opening.shown.is_none() {
            opening.shown = Some(now);
        }
        match opening.made.take() {
            Some(Ok(creature)) if opening.asked.is_some() => {
                opening.is_on_table = true;
                self.show(*creature);
                let leftover = self.opening.as_mut().and_then(|it| it.leftover.take());
                if let Some(leftover) = leftover {
                    self.bring_back(leftover);
                }
            }
            // Nobody asked for the sample yet, and maybe nobody will. So it waits out of sight.
            Some(Ok(creature)) => {
                self.opening = None;
                self.spare = Some(creature);
            }
            Some(Err(why)) => {
                let name = opening.name.clone();
                self.leave_opening();
                self.say(format!(
                    "{name} cannot be opened: {why}. Nothing was changed on disk."
                ));
            }
            None => {}
        }
        if !self.waits_for_picture {
            self.picture_is_there(now);
        }
    }

    /// Say so when the window shows the creature that is on the table. Returns whether the
    /// window has to be drawn again, because nothing is in front of the creature anymore.
    pub fn picture_is_there(&mut self, now: Instant) -> bool {
        self.is_unseen &= self.is_bare;
        let is_done = self.opening.as_ref().is_some_and(|opening| {
            opening.is_on_table && opening.shown.is_none_or(|shown| now >= shown + LEAST)
        });
        if is_done {
            self.opening = None;
            self.redraw();
        }
        is_done
    }

    /// Says that somebody will call [`picture_is_there`](Self::picture_is_there).
    pub fn wait_for_picture(&mut self) {
        self.waits_for_picture = true;
    }

    /// Gives up on the creature that is on its way. The one from before is still there.
    pub(super) fn leave_opening(&mut self) {
        let Some(mut opening) = self.opening.take_if(|opening| !opening.is_on_table) else {
            return;
        };
        if let Some(leftover) = opening.leftover.take() {
            // The question about it comes up again.
            self.crashed.insert(0, leftover);
        }
        if self.is_bare {
            self.act(Action::Choose);
        }
        self.redraw();
    }

    /// Whether the hand has to wait for a creature.
    pub fn is_opening(&self) -> bool {
        self.opening.as_ref().is_some_and(|it| it.asked.is_some())
    }

    /// Whether the window has yet to show the creature that is on the table. That picture is
    /// worth waiting for, so it is sharp at once.
    pub fn is_unseen(&self) -> bool {
        self.is_unseen
    }

    /// Whether there is no creature yet, so there is nothing to draw.
    pub fn is_bare(&self) -> bool {
        self.is_bare
    }

    /// Whether what is on the table must not show, because it is only there in place of
    /// something else.
    pub fn hides_creature(&self) -> bool {
        self.is_bare || self.shows_opening()
    }

    fn shows_opening(&self) -> bool {
        self.opening.as_ref().is_some_and(|it| it.shown.is_some())
    }

    /// What the card says. Nothing while it is not worth one yet.
    pub(super) fn opening_shown(&self) -> Option<Shown<'_>> {
        let opening = self.opening.as_ref().filter(|it| it.shown.is_some())?;
        let what = match opening.progress.strokes() {
            _ if opening.is_on_table => "Drawing it.".into(),
            [_, 0] => "Reading its bones and flesh.".into(),
            [0, 1] => "Growing the sculpting, 1 stroke.".into(),
            [0, all] => format!("Growing the sculpting, {all} strokes."),
            [done, all] => format!("Growing the sculpting, {done} of {all} strokes."),
        };
        Some(Shown {
            name: &opening.name,
            what,
            can_stop: !opening.is_on_table,
        })
    }

    /// When to look at it again.
    pub(super) fn next_opening(&self, now: Instant) -> Option<Instant> {
        self.is_opening().then(|| now + TICK)
    }
}

/// What the other thread hands over.
pub struct Made {
    number: usize,
    creature: Option<Result<Box<Creature>, String>>,
}

impl std::fmt::Debug for Made {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Made({})", self.number)
    }
}

/// Something that takes the place of a creature that is not whole yet. It never shows.
pub(super) fn stand_in() -> Studio {
    let mut studio = Studio::new(clawed_arm());
    // There is nothing to lose.
    studio.set_clean();
    studio
}

#[cfg(test)]
impl App {
    /// Does what the window has done on the side, and waits for it.
    pub(crate) fn wait_for_creature(&mut self) {
        for errand in self.errands() {
            if let Errand::Work(work) = errand {
                self.pick_up(work());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::table;

    fn later(app: &mut App, millis: u64) {
        app.tend_opening(Instant::now() + Duration::from_millis(millis));
    }

    #[test]
    fn a_click_only_asks_for_a_creature() {
        let mut app = table();
        app.act(Action::Choose);
        app.wait_for_creature();
        let start = Instant::now();
        app.act(Action::Demo);
        // Doing its sculpting takes many times longer, on any computer.
        assert!(start.elapsed() < Duration::from_millis(500));
        assert!(app.choices.is_none(), "the first card is gone at once");
        assert!(app.is_opening() && app.desk().opening.is_none());
        later(&mut app, 200);
        assert!(app.hides_creature());
        assert_eq!(app.desk().opening.unwrap().name, "the arm");

        // It comes whole.
        app.wait_for_creature();
        assert_eq!(app.name(), "arm");
        assert!(!app.studio.is_remaking() && !app.studio.is_unveiling());
        assert!(!app.show_bones);
        later(&mut app, 1000);
        assert!(!app.is_opening() && !app.hides_creature());
    }

    #[test]
    fn the_card_waits_for_the_first_picture() {
        let mut app = table();
        app.wait_for_picture();
        app.act(Action::New(Clay::Ball));
        app.wait_for_creature();
        later(&mut app, 5000);
        assert!(app.is_opening());
        assert!(!app.desk().opening.unwrap().can_stop);
        // Otherwise the card would stay until the hand moves.
        assert!(app.picture_is_there(Instant::now() + Duration::from_secs(9)));
        assert!(!app.is_opening());
    }

    #[test]
    fn nothing_is_lost_by_giving_up() {
        let mut app = table();
        let before = app.path.clone();
        let tool = app.tool;
        app.act(Action::Demo);
        app.key(Key::Character("s".into()));
        assert_eq!(app.tool, tool, "keys are for nothing while it comes");
        app.key(Key::Escape);
        assert!(!app.is_opening());
        app.wait_for_creature();
        assert_eq!(app.path, before, "it may still arrive, and is not wanted");
    }

    #[test]
    fn a_file_that_cannot_be_read_says_so() {
        let folder = std::env::temp_dir().join(format!("flesh_broken_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("broken.flesh");
        std::fs::write(&file, "creature broken {").unwrap();
        let mut app = table();
        let before = app.path.clone();
        app.act(Action::Open(file));
        app.wait_for_creature();
        std::fs::remove_dir_all(folder).unwrap();
        assert!(!app.is_opening() && app.path == before);
        let told = app.message().unwrap();
        assert!(told.starts_with("broken cannot be opened") && told.contains("on disk"));
    }

    #[test]
    fn the_sample_gets_ready_before_anybody_asks() {
        let mut app = opened(Creature::demo_quickly());
        assert!(!app.is_opening() && app.hides_creature() && app.choices.is_some());
        app.wait_for_creature();
        assert!(app.is_bare() && app.choices.is_some(), "nobody picked it");
        assert_eq!(app.name(), "");
        assert!(app.title().ends_with(&app.version()), "{}", app.title());
        assert!(!app.is_unsaved(), "nobody is asked to save nothing");
        app.act(Action::Demo);
        assert!(!app.is_bare() && app.choices.is_none(), "it is there");
        assert!(app.errands().is_empty(), "nothing is made twice");
        assert_eq!(app.name(), "arm");
    }

    /// The window as it opens, with this creature on its way.
    fn opened(creature: Creature) -> App {
        let camera = first_view(&creature.studio, false);
        super::super::start_with(None, creature, camera)
    }

    #[test]
    fn leaving_the_first_card_gives_an_empty_creature() {
        let mut app = opened(Creature::demo_quickly());
        app.wait_for_creature();
        assert!(!app.desk().can_go_back, "there is nothing to go back to");
        app.key(Key::Escape);
        app.wait_for_creature();
        assert!(!app.is_bare() && app.choices.is_none());
        assert_eq!(app.name(), "creature");
        assert!(!app.studio.is_unsaved() && app.studio.can_save());
    }

    #[test]
    fn a_start_with_a_file_opens_only_that() {
        let folder = std::env::temp_dir().join(format!("flesh_first_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("hound.flesh");
        table().keep_body(&file);
        let open = || opened(Creature::open(&file, &[]).unwrap());
        let mut app = open();
        assert!(app.is_bare() && app.is_opening() && app.choices.is_none());
        app.wait_for_creature();
        assert!(!app.is_bare() && app.choices.is_none());
        assert_eq!(app.name(), "hound");

        // Who gives up on it can pick something else.
        let mut app = open();
        app.key(Key::Escape);
        assert!(app.is_bare() && app.choices.is_some());
        app.act(Action::New(Clay::Ball));
        app.wait_for_creature();
        std::fs::remove_dir_all(folder).unwrap();
        assert_eq!(app.name(), "creature");
    }

    #[test]
    fn new_asks_what_to_make_and_touches_nothing_before() {
        let mut app = table();
        app.act(Action::GoBack);
        let before = app.path.clone();
        app.studio.set_tight(0.3);
        app.studio.release_fat();
        assert!(app.studio.is_unsaved());
        crate::app::tests::command(&mut app, "n");
        assert!(app.choices.is_some() && app.desk().can_go_back && !app.asks_to_save());
        app.key(Key::Escape);
        assert!(app.choices.is_none() && !app.is_opening());
        assert_eq!(app.path, before);
        // The question about the work comes with the pick, and not before.
        app.act(Action::Choose);
        app.act(Action::New(Clay::Ball));
        assert!(app.asks_to_save() && !app.is_opening());
        app.act(Action::KeepWorking);
        assert!(app.choices.is_none() && app.studio.is_unsaved());
    }
}
