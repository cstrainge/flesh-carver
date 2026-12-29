//! A trip through the app: all that the hand did for a while, in a file, so that someone else
//! can do the same and see what happened.
//!
//! The file has one line of JSON for each [`Step`], after one for the [`Start`]. The app hands
//! its steps to a thread that writes them, and never waits for the disk. If the app crashes,
//! all but the last second is there. To go on the trip again, see [`replay`].

use std::{
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread::JoinHandle,
    time::{Duration, Instant},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use flesh_creature::Document;
use jiff::{ZonedDateTime, tz::Offset};
use serde::{Deserialize, Serialize};

use crate::{
    Light, OrbitCamera,
    desk::Action,
    hand::{Key, Modifiers, MouseButton, Pen, Sheet},
};

pub mod replay;

pub const ENDING: &str = "trip";
/// What this program writes. One that is higher may have lines that it cannot read.
const FORMAT: u32 = 1;
/// How long a line may wait before it is on disk.
const FLUSH: Duration = Duration::from_secs(1);

/// The first line.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Start {
    pub trip: u32,
    pub version: String,
    /// The commit that the program was built from, if it knows.
    pub build: String,
    pub system: String,
    /// When it was, in milliseconds since 1970, and how many seconds the clock on the wall
    /// was ahead of UTC.
    pub at: i64,
    pub ahead: i32,
    /// Whether shortcuts go with Cmd.
    pub has_cmd: bool,
    pub table: Table,
}

impl Start {
    pub(crate) fn now(build: &str, table: Table) -> Self {
        let now = ZonedDateTime::now();
        Self {
            trip: FORMAT,
            version: env!("CARGO_PKG_VERSION").to_owned(),
            build: build.to_owned(),
            system: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
            at: now.timestamp().as_millisecond(),
            ahead: now.offset().seconds(),
            has_cmd: cfg!(target_os = "macos"),
            table,
        }
    }

    /// What the clock on the wall said so many microseconds later, there or in UTC.
    pub fn clock(&self, at: u64, is_utc: bool) -> String {
        let ahead = if is_utc { 0 } else { self.ahead };
        let offset = Offset::from_seconds(ahead).unwrap_or(Offset::UTC);
        let time = jiff::Timestamp::from_millisecond(self.at + (at / 1000) as i64);
        let time = time.unwrap_or(jiff::Timestamp::UNIX_EPOCH);
        offset
            .to_datetime(time)
            .strftime("%Y-%m-%d %H:%M:%S")
            .to_string()
    }
}

/// The creature on the table, and all around it that matters for what the hand does.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Table {
    /// What its file is called, without the folder, which is nobody's business.
    pub name: String,
    pub is_new: bool,
    /// Whether it bends by itself when it is played, as the sample arm does.
    pub flexes: bool,
    pub is_unsaved: bool,
    /// How big the creature was when it was opened, which brushes go by.
    pub size: f32,
    /// The creature, and the block with its carving.
    pub texts: [String; 2],
    /// The names and texts of the files that it inherits.
    pub inherited: Vec<(String, String)>,
    pub camera: OrbitCamera,
    pub home: OrbitCamera,
    pub light: Option<Light>,
    /// Whether the panels lie beside the creature and not over it.
    pub has_own_place: bool,
    /// Whether it shows what creatures there are to choose from.
    pub is_choosing: bool,
    /// The first joints of the limbs that are sculpted together.
    pub linked: Vec<String>,
    /// The limb that others are to be made like.
    #[serde(default)]
    pub finished: Option<String>,
    #[serde(default)]
    pub starts_over: bool,
    /// What to ask for to have all tools set like this.
    pub settings: Vec<Action>,
}

/// Something that happened.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Step {
    Sheet(Sheet),
    Panels {
        is_covered: bool,
        is_typing: bool,
    },
    Held(Modifiers),
    Pen(Option<Pen>),
    Moved([f64; 2]),
    /// A button went down, or up.
    Button(MouseButton, bool),
    Wheel([f32; 2]),
    Pinch(f32),
    Key(Key),
    KeyUp(Key),
    LookAway,
    /// What the panels asked for, and whether a button of the mouse was still down then.
    Asked {
        actions: Vec<Action>,
        is_pressing: bool,
    },
    /// Everything went on to this moment, to make an image.
    Image,
    /// How long that took, in microseconds: until it was clear what to draw, and from there
    /// until all was handed to the graphics card and the window.
    Took {
        thinking: u32,
        drawing: u32,
    },
    Picked(Outcome),
    /// A file with this name was dropped on the window.
    Dropped(String),
    /// The window was asked to close.
    Closing,
    /// Another creature came on the table.
    Shown(Box<Table>),
    /// The creature's file was changed by something else, and this is what it has now.
    Reread([String; 2]),
    /// The creature after something was done to it, as what is different from before.
    Edit(Vec<Cut>),
    /// This moment sucks.
    Marked(usize),
    /// Why it does.
    Said {
        mark: usize,
        text: String,
    },
    /// What the window looked like, as a PNG in base 64.
    Picture {
        mark: usize,
        png: String,
    },
}

/// What came of a question for a file. Only its name counts, not where it was.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Outcome {
    Opened(String),
    SavedAs(String),
    Exported(String),
    Project(String),
    Piece(String),
    Body(String),
    Told(String),
    /// Something wrote to the creature's file.
    Touched,
}

/// A part of one of the two texts of a creature that became something else.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cut {
    pub text: usize,
    /// Which bytes went.
    pub from: usize,
    pub to: usize,
    pub now: String,
}

impl Cut {
    /// What makes one creature out of the other.
    pub fn between(old: &[String; 2], new: &[String; 2]) -> Vec<Self> {
        let texts = old.iter().zip(new).enumerate();
        texts
            .filter(|(_, (old, new))| old != new)
            .map(|(text, (old, new))| {
                let same = |a: &mut dyn Iterator<Item = (char, char)>| -> usize {
                    a.take_while(|(a, b)| a == b)
                        .map(|(a, _)| a.len_utf8())
                        .sum()
                };
                let from = same(&mut old.chars().zip(new.chars()));
                let (rest, now) = (&old[from..], &new[from..]);
                let end = same(&mut rest.chars().rev().zip(now.chars().rev()));
                Self {
                    text,
                    from,
                    to: old.len() - end,
                    now: now[..now.len() - end].to_owned(),
                }
            })
            .collect()
    }

    /// Does it to the texts, if it is about them.
    #[must_use]
    pub fn apply(&self, texts: &mut [String; 2]) -> bool {
        let Some(text) = texts.get_mut(self.text) else {
            return false;
        };
        let is_part = text.get(self.from..self.to).is_some();
        if is_part {
            text.replace_range(self.from..self.to, &self.now);
        }
        is_part
    }
}

/// A line after the first.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Line {
    /// Microseconds since the start.
    pub at: u64,
    pub step: Step,
}

/// Writes down a trip that is going on.
pub(crate) struct Trip {
    jobs: Sender<Job>,
    writer: JoinHandle<io::Result<()>>,
    pub path: PathBuf,
    began: Instant,
    /// Where the pointer went last with nothing in hand. Only the last place before
    /// something else happens matters.
    idle: Option<(u64, [f64; 2])>,
    pub marks: usize,
}

enum Job {
    Step(u64, Step),
    /// The whole creature. The thread finds out what is different.
    Texts(u64, Box<[String; 2]>),
    Picture(u64, usize, Vec<u8>),
    Finish,
}

impl Trip {
    /// Starts one in this folder, with a name that says when it was.
    pub fn start(folder: &Path, start: Start) -> io::Result<Self> {
        fs::create_dir_all(folder)?;
        let name = start.clock(0, false).replace(':', ".");
        let places = (1..).map(|i| match i {
            1 => folder.join(format!("{name}.{ENDING}")),
            i => folder.join(format!("{name} ({i}).{ENDING}")),
        });
        let mut places = places.map(|path| (File::create_new(&path), path));
        let is_taken = |made: &io::Result<File>| matches!(made, Err(error) if error.kind() == io::ErrorKind::AlreadyExists);
        let made = places.find(|(made, _)| !is_taken(made));
        let (file, path) = made.expect("there is always a higher number");
        let file = file?;
        let (jobs, work) = mpsc::channel();
        let writer = std::thread::Builder::new().name("trip".into());
        let writer = writer.spawn(move || write(file, start, &work))?;
        Ok(Self {
            jobs,
            writer,
            path,
            began: Instant::now(),
            idle: None,
            marks: 0,
        })
    }

    /// Writes down a step. Returns the moment that it counts for, which is the same when the
    /// trip is done again.
    pub fn hear(&mut self, step: Step) -> Instant {
        let at = self.micros();
        if let Some((at, to)) = self.idle.take() {
            self.send(Job::Step(at, Step::Moved(to)));
        }
        self.send(Job::Step(at, step));
        self.began + Duration::from_micros(at)
    }

    /// The same for a move of the pointer that does nothing yet.
    pub fn hear_idle(&mut self, to: [f64; 2]) -> Instant {
        let at = self.micros();
        self.idle = Some((at, to));
        self.began + Duration::from_micros(at)
    }

    pub fn keep(&mut self, texts: [String; 2]) {
        self.send(Job::Texts(self.micros(), Box::new(texts)));
    }

    /// Takes the picture for the last mark, whenever that is ready.
    pub fn shutter(&self) -> Shutter {
        Shutter {
            jobs: self.jobs.clone(),
            at: self.micros(),
            mark: self.marks,
        }
    }

    fn micros(&self) -> u64 {
        self.began.elapsed().as_micros() as u64
    }

    fn send(&self, job: Job) {
        // If the disk is full, the end of the trip says so.
        let _ = self.jobs.send(job);
    }

    /// Waits until all of it is on disk.
    pub fn finish(self) -> io::Result<PathBuf> {
        self.send(Job::Finish);
        let written = self.writer.join();
        written.unwrap_or_else(|_| Err(io::Error::other("the writer crashed")))?;
        Ok(self.path)
    }
}

/// Puts a picture of the window with a mark. It can go to another thread.
pub struct Shutter {
    jobs: Sender<Job>,
    at: u64,
    mark: usize,
}

impl Shutter {
    /// The widest that a picture has to be, in pixels.
    pub const WIDTH: u32 = 1280;

    /// Keeps an image of red, green, blue and alpha.
    pub fn keep(self, [width, height]: [u32; 2], pixels: &[u8]) {
        if let Ok(png) = crate::snapshot::png([width, height], pixels) {
            let _ = self.jobs.send(Job::Picture(self.at, self.mark, png));
        }
    }
}

/// Writes lines until the trip is over.
fn write(file: File, start: Start, work: &Receiver<Job>) -> io::Result<()> {
    let mut file = BufWriter::new(file);
    let mut texts = start.table.texts.clone();
    let line = |file: &mut BufWriter<File>, line: &[u8]| -> io::Result<()> {
        file.write_all(line)?;
        file.write_all(b"\n")
    };
    line(&mut file, &serde_json::to_vec(&start)?)?;
    file.flush()?;
    let mut flushed = Instant::now();
    let mut is_dirty = false;
    loop {
        let job = if is_dirty {
            work.recv_timeout(FLUSH.saturating_sub(flushed.elapsed()))
        } else {
            work.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        if is_dirty && flushed.elapsed() >= FLUSH {
            file.flush()?;
            is_dirty = false;
        }
        let (at, step) = match job {
            Ok(Job::Step(at, step)) => {
                if let Step::Shown(table) = &step {
                    texts.clone_from(&table.texts);
                }
                (at, step)
            }
            Ok(Job::Texts(at, new)) => {
                let cuts = Cut::between(&texts, &new);
                if cuts.is_empty() {
                    continue;
                }
                texts = *new;
                (at, Step::Edit(cuts))
            }
            Ok(Job::Picture(at, mark, png)) => {
                let png = STANDARD.encode(png);
                (at, Step::Picture { mark, png })
            }
            Err(RecvTimeoutError::Timeout) => continue,
            Ok(Job::Finish) | Err(RecvTimeoutError::Disconnected) => break,
        };
        line(&mut file, &serde_json::to_vec(&Line { at, step })?)?;
        if !is_dirty {
            (flushed, is_dirty) = (Instant::now(), true);
        }
    }
    file.flush()?;
    file.get_ref().sync_all()
}

/// The names and texts of the files that a creature inherits.
pub(crate) fn inherited(document: &Document) -> Vec<(String, String)> {
    document.inherited_files().collect()
}

/// Shows a file in its folder, ready to be dragged somewhere.
pub(crate) fn reveal(path: &Path) -> io::Result<()> {
    use std::process::Command;
    #[cfg(target_os = "macos")]
    let shown = Command::new("open").arg("-R").arg(path).spawn();
    #[cfg(windows)]
    let shown = {
        use std::os::windows::process::CommandExt;
        // It does not take apart its arguments like other programs.
        let select = format!("/select,\"{}\"", path.display());
        Command::new("explorer").raw_arg(select).spawn()
    };
    #[cfg(not(any(target_os = "macos", windows)))]
    let shown = {
        let folder = path.parent().unwrap_or(path);
        Command::new("xdg-open").arg(folder).spawn()
    };
    shown?.wait().map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_make_the_new_creature_from_the_old() {
        for (old, new) in [
            ("", "abc"),
            ("abc", ""),
            ("a scar here", "a scar and a scar here"),
            ("aaaa", "aa"),
            ("krähe", "kröhe"),
            ("same", "same"),
        ] {
            let mut texts = [old.to_owned(), "left alone".to_owned()];
            let to = [new.to_owned(), "left alone".to_owned()];
            let cuts = Cut::between(&texts, &to);
            assert_eq!(cuts.is_empty(), old == new);
            assert!(cuts.iter().all(|cut| cut.apply(&mut texts)));
            assert_eq!(texts, to);
        }
        let astray = Cut {
            text: 0,
            from: 5,
            to: 9,
            now: String::new(),
        };
        assert!(!astray.apply(&mut ["short".to_owned(), String::new()]));
    }
}
