//! Getting work back after a crash.
//!
//! While there is unsaved work, a hidden copy of it stays in a folder of the app's own.
//! It goes away as soon as the creature is saved or the app quits, so one that is still
//! there without its app was left by a crash. The artist's own files are never touched.
//!
//! Each running app holds a lock next to its copy. The system lets go of that when the
//! app ends, however it ends, and that is how a crash is told from a second window.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
    thread::JoinHandle,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use egui::{Button, Context, Id, Margin, RichText, vec2};
use flesh_creature::Draft;

use crate::{shelf, ui};

/// The first line of every copy. One from another version is left alone.
const HEADER: &str = "FleshCarver recovery 1\n";

/// Unsaved work, and where it belongs.
#[derive(Clone, Debug, PartialEq)]
pub struct Work {
    pub path: PathBuf,
    /// Whether that file does not exist yet.
    pub is_new: bool,
    pub draft: Draft,
}

/// What a crash left behind. No other window can take it as long as this is held.
pub struct Leftover {
    pub work: Work,
    age: Duration,
    place: Place,
}

/// What the artist wants to do with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    BringBack,
    ThrowAway,
    /// It is offered again the next time.
    Later,
}

/// Keeps the copy of what this app works on. The writing happens on the side, so the
/// hand never waits for the disk.
pub struct Keeper {
    jobs: Option<Sender<Job>>,
    writer: Option<JoinHandle<()>>,
}

enum Job {
    Keep(Work),
    /// Nothing would be lost now.
    Forget,
    /// This is on the table again. It can go once that has a copy of its own.
    TakeOver(Leftover),
}

/// A copy on disk, with its lock.
struct Place {
    copy: PathBuf,
    lock: File,
}

/// The folder for copies. Nobody has to look in there.
pub fn folder() -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).filter(|value| !value.is_empty());
    let home = || var("HOME").map(PathBuf::from);
    let data = if cfg!(windows) {
        var("LOCALAPPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        home().map(|home| home.join("Library").join("Application Support"))
    } else {
        let state = var("XDG_STATE_HOME").map(PathBuf::from);
        state.or_else(|| Some(home()?.join(".local").join("state")))
    };
    Some(data?.join("FleshCarver").join("Recovery"))
}

/// All that crashes left behind, the newest first.
pub fn leftovers(folder: &Path) -> Vec<Leftover> {
    let copies = fs::read_dir(folder).into_iter().flatten();
    let copies = copies.filter_map(|entry| Some(entry.ok()?.path()));
    let mut found: Vec<Leftover> = copies
        .filter(|path| path.extension().is_some_and(|end| end == "copy"))
        .filter_map(|copy| {
            let place = Place::take(copy)?;
            let work = Work::read(&fs::read_to_string(&place.copy).ok()?)?;
            let changed = fs::metadata(&place.copy).and_then(|file| file.modified());
            let age = changed.ok().and_then(|then| then.elapsed().ok());
            Some(Leftover {
                work,
                age: age.unwrap_or_default(),
                place,
            })
        })
        .collect();
    found.sort_by_key(|leftover| leftover.age);
    found
}

impl Leftover {
    pub fn throw_away(self) {
        self.place.clear();
    }
}

impl Place {
    /// Takes a copy, or the place for one, unless a running app has it.
    fn take(copy: PathBuf) -> Option<Self> {
        let mut options = OpenOptions::new();
        let options = options.create(true).truncate(false).write(true);
        let lock = options.open(copy.with_extension("lock")).ok()?;
        lock.try_lock().ok()?;
        Some(Self { copy, lock })
    }

    fn write(&self, text: &str) -> io::Result<()> {
        // In one step, so that a crash right now leaves the copy before this one.
        let draft = self.copy.with_extension("writing");
        let mut file = File::create(&draft)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&draft, &self.copy)
    }

    /// Removes the copy and all that goes with it.
    fn clear(self) {
        let _ = fs::remove_file(&self.copy);
        let _ = fs::remove_file(self.copy.with_extension("writing"));
        // Windows does not remove a file that is open.
        drop(self.lock);
        let _ = fs::remove_file(self.copy.with_extension("lock"));
    }
}

impl Keeper {
    /// Without a folder, nothing is kept.
    pub fn start(folder: Option<PathBuf>) -> Self {
        let (jobs, work) = mpsc::channel();
        let writer = folder.and_then(|folder| {
            let writer = std::thread::Builder::new().name("recovery".into());
            writer.spawn(move || keep(&folder, &work)).ok()
        });
        Self {
            jobs: writer.is_some().then_some(jobs),
            writer,
        }
    }

    /// Keeps a copy of unsaved work instead of the one before. `None` if there is none.
    pub fn keep(&self, work: Option<Work>) {
        self.send(work.map_or(Job::Forget, Job::Keep));
    }

    /// Holds on to what was brought back until it has a new copy or is saved.
    pub fn take_over(&self, leftover: Leftover) {
        self.send(Job::TakeOver(leftover));
    }

    fn send(&self, job: Job) {
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(job);
        }
    }

    /// Removes the copy for good, because the app is quitting. Call this only if nothing
    /// is lost by that.
    pub fn finish(&mut self) {
        self.send(Job::Forget);
        self.jobs = None;
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
    }
}

/// Does the jobs until there are no more.
fn keep(folder: &Path, jobs: &Receiver<Job>) {
    let mut place: Option<Place> = None;
    let mut old: Vec<Leftover> = Vec::new();
    let mut written = String::new();
    let mut has_failed = false;
    while let Ok(job) = jobs.recv() {
        // If the disk is slow, only the newest work matters.
        let mut last = None;
        for job in std::iter::once(job).chain(jobs.try_iter()) {
            match job {
                Job::TakeOver(leftover) => old.push(leftover),
                job => last = Some(job),
            }
        }
        match last {
            Some(Job::Keep(work)) => {
                let text = work.write();
                if text == written {
                    continue;
                }
                match write(folder, &mut place, &text) {
                    Ok(()) => {
                        written = text;
                        old.drain(..).for_each(Leftover::throw_away);
                    }
                    Err(error) if !has_failed => {
                        has_failed = true;
                        eprintln!("no copy is kept for after a crash: {error}");
                    }
                    Err(_) => {}
                }
            }
            Some(_) => {
                written.clear();
                place.take().into_iter().for_each(Place::clear);
                old.drain(..).for_each(Leftover::throw_away);
            }
            None => {}
        }
    }
}

fn write(folder: &Path, place: &mut Option<Place>, text: &str) -> io::Result<()> {
    if place.is_none() {
        fs::create_dir_all(folder)?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = now.unwrap_or_default().as_nanos();
        let name = format!("{}-{now}.copy", std::process::id());
        *place = Place::take(folder.join(name));
    }
    let place = place.as_ref().ok_or(io::ErrorKind::WouldBlock)?;
    place.write(text)
}

impl Work {
    /// All of it in one text. Each piece comes after its length, so that they can hold
    /// anything.
    fn write(&self) -> String {
        let path = self.path.to_string_lossy();
        // A path that is no proper text cannot be told apart from others like it.
        let is_new = self.is_new || self.path.to_str().is_none();
        let [flesh, carve] = &self.draft.texts;
        let [old_flesh, old_carve] = &self.draft.saved;
        let is_new = if is_new { "new" } else { "" };
        let mut text = HEADER.to_owned();
        for piece in [&*path, is_new, flesh, carve, old_flesh, old_carve] {
            text += &format!("{}\n{piece}\n", piece.len());
        }
        text
    }

    fn read(text: &str) -> Option<Self> {
        let mut rest = text.strip_prefix(HEADER)?;
        let mut piece = || {
            let (length, after) = rest.split_once('\n')?;
            let (piece, after) = after.split_at_checked(length.parse().ok()?)?;
            rest = after.strip_prefix('\n')?;
            Some(piece.to_owned())
        };
        Some(Self {
            path: piece()?.into(),
            is_new: piece()? == "new",
            draft: Draft {
                texts: [piece()?, piece()?],
                saved: [piece()?, piece()?],
            },
        })
    }
}

/// Offers what a crash left behind.
pub fn ask(context: &Context, leftover: &Leftover) -> Option<Answer> {
    let mut answer = None;
    let modal = egui::Modal::new(Id::unique("recovery"))
        .frame(ui::panel().inner_margin(Margin::same(24)))
        .backdrop_color(egui::Color32::from_black_alpha(140));
    modal.show(context, |ui| {
        ui.set_width(400.0);
        let name = shelf::name(&leftover.work.path);
        let title = format!("Bring back {name}?");
        ui.label(RichText::new(title).size(22.0).strong());
        let told = format!(
            "FleshCarver stopped before you saved. This is your work from {}.",
            ago(leftover.age)
        );
        ui.label(RichText::new(told).color(ui::DIM));
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let mut press = |button: Button<'_>, choice| {
                if ui.add(button.min_size(vec2(0.0, 36.0))).clicked() {
                    answer = Some(choice);
                }
            };
            press(
                Button::new("Bring it back").fill(ui::OXBLOOD),
                Answer::BringBack,
            );
            press(Button::new("Throw it away"), Answer::ThrowAway);
            press(Button::new("Ask me later"), Answer::Later);
        });
    });
    answer
}

fn ago(age: Duration) -> String {
    let minutes = age.as_secs() / 60;
    let (count, unit) = match minutes {
        0 => return "a moment ago".into(),
        1..60 => (minutes, "minute"),
        60..1440 => (minutes / 60, "hour"),
        _ => (minutes / 1440, "day"),
    };
    let s = if count == 1 { "" } else { "s" };
    format!("{count} {unit}{s} ago")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work(flesh: &str) -> Work {
        Work {
            path: "some where/mr. fang.flesh".into(),
            is_new: true,
            draft: Draft {
                texts: [flesh.into(), "scars\n3\n".into()],
                saved: [String::new(), "ä\n".into()],
            },
        }
    }

    fn place(name: &str) -> PathBuf {
        let folder = format!("flesh-recovery-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(folder);
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    fn files(folder: &Path) -> usize {
        fs::read_dir(folder).map_or(0, Iterator::count)
    }

    /// Ends the writer as a crash does: the lock goes, and nothing is cleaned up.
    fn crash(mut keeper: Keeper) {
        keeper.jobs = None;
        keeper.writer.take().unwrap().join().unwrap();
    }

    #[test]
    fn a_copy_reads_back_the_same_or_not_at_all() {
        let text = work("creature ö {}\n").write();
        assert_eq!(Work::read(&text), Some(work("creature ö {}\n")));
        for end in (0..text.len()).filter(|end| text.is_char_boundary(*end)) {
            assert_eq!(Work::read(&text[..end]), None);
        }
    }

    #[test]
    fn a_crash_leaves_the_newest_work_and_nothing_else_does() {
        let folder = place("crash");
        let keeper = Keeper::start(Some(folder.clone()));
        keeper.keep(Some(work("one")));
        keeper.keep(Some(work("two")));
        crash(keeper);
        let mut found = leftovers(&folder);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].work, work("two"));
        // A second window does not get to see it.
        assert!(leftovers(&folder).is_empty());

        // It stays until there is a new copy, even through another crash.
        let keeper = Keeper::start(Some(folder.clone()));
        keeper.take_over(found.remove(0));
        crash(keeper);
        let mut found = leftovers(&folder);
        assert_eq!(found.len(), 1);
        let keeper = Keeper::start(Some(folder.clone()));
        keeper.take_over(found.remove(0));
        keeper.keep(Some(work("three")));
        crash(keeper);
        let mut found = leftovers(&folder);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].work, work("three"));
        found.remove(0).throw_away();
        assert_eq!(files(&folder), 0);

        // Saving, and then quitting with something new thrown away.
        let mut keeper = Keeper::start(Some(folder.clone()));
        keeper.keep(Some(work("four")));
        keeper.keep(None);
        keeper.keep(Some(work("five")));
        keeper.finish();
        assert_eq!(files(&folder), 0);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_running_app_is_no_crash() {
        let folder = place("running");
        let mut keeper = Keeper::start(Some(folder.clone()));
        keeper.keep(Some(work("one")));
        let copy = || {
            let mut files = fs::read_dir(&folder).into_iter().flatten().flatten();
            files.any(|file| file.path().extension().is_some_and(|end| end == "copy"))
        };
        while !copy() {
            std::thread::yield_now();
        }
        assert!(leftovers(&folder).is_empty());
        keeper.finish();
        fs::remove_dir_all(folder).unwrap();
    }
}
