//! Goes on a [trip](super) again, step by step and without a window.
//!
//! The creature should become the same as it did then, and [`Went::strayed`] says when it does
//! not. That happens when the program was changed since, or when something mattered that the
//! recording does not know, such as what was undone from before it began. The trip then goes on
//! with the creature as it was recorded.

use std::{
    error::Error,
    fs::{self, File},
    io::{self, BufRead, BufReader},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use base64::{Engine, engine::general_purpose::STANDARD};

use super::{Cut, Line, Start, Step};
use crate::{
    Frame, Gpu, Renderer, SNAPSHOT,
    app::App,
    snapshot::{pixels, png},
};

/// How far two numbers may be apart in creatures that count as the same. Other computers
/// round in other ways.
const SLACK: f64 = 2e-3;

/// How wide the pictures are at most, in pixels.
const WIDTH: f64 = 1280.0;

pub struct Replay {
    pub start: Start,
    lines: std::vec::IntoIter<Result<Line, String>>,
    app: App,
    began: Instant,
    folder: Folder,
    /// The creature as it was recorded.
    texts: [String; 2],
    /// Whether that is still known.
    is_sure: bool,
}

/// A step, and how it went this time.
pub struct Went {
    pub line: Line,
    /// How long it took now.
    pub took: Duration,
    /// Whether the creature became another one than it was then, and how: the first line that
    /// differs, as it was then and as it is now.
    pub strayed: Option<[String; 2]>,
}

/// A folder that is gone afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new() -> io::Result<Self> {
        let parent = std::env::temp_dir();
        for i in 0.. {
            let folder = parent.join(format!("flesh-trip-{}-{i}", std::process::id()));
            match fs::create_dir(&folder) {
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                made => return made.map(|()| Self(folder)),
            }
        }
        unreachable!("there is always a higher number")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Replay {
    pub fn open(path: &Path) -> Result<Self, Box<dyn Error>> {
        let mut lines = BufReader::new(File::open(path)?).split(b'\n');
        let first = lines.next().ok_or("it is empty")??;
        let start: Start = serde_json::from_slice(&first)
            .map_err(|error| format!("it is no recording that this version can read: {error}"))?;
        let mut read = Vec::new();
        for line in lines {
            let line = line?;
            if !line.is_empty() {
                // The last one can be cut off by a crash. Others can be from a version that
                // knew something else.
                read.push(serde_json::from_slice(&line).map_err(|error| error.to_string()));
            }
        }
        let folder = Folder::new()?;
        let began = Instant::now();
        Ok(Self {
            app: App::on_trip(&start, &folder.0, began)?,
            texts: start.table.texts.clone(),
            lines: read.into_iter(),
            start,
            began,
            folder,
            is_sure: true,
        })
    }

    /// Does the next step, if there is one. An error is a line that cannot be read, and the
    /// trip goes on after it.
    pub fn step(&mut self) -> Option<Result<Went, String>> {
        let line = match self.lines.next()? {
            Ok(line) => line,
            Err(problem) => return Some(Err(problem)),
        };
        let now = self.began + Duration::from_micros(line.at);
        let started = Instant::now();
        self.app.redo_step(&line.step, now, &self.folder.0);
        let took = started.elapsed();
        let mut strayed = None;
        match &line.step {
            Step::Shown(table) => {
                self.texts.clone_from(&table.texts);
                self.is_sure = true;
            }
            Step::Edit(cuts) => {
                self.is_sure &= cuts.iter().all(|cut: &Cut| cut.apply(&mut self.texts));
                strayed = self.compare();
            }
            _ => {}
        }
        Some(Ok(Went {
            line,
            took,
            strayed,
        }))
    }

    /// Goes back to the recorded creature if this one is another.
    fn compare(&mut self) -> Option<[String; 2]> {
        let own = self.app.studio().contents()?;
        if !self.is_sure {
            return None;
        }
        let difference = difference(&self.texts, &own)?;
        self.app.become_like(&self.texts, &self.folder.0, true);
        Some(difference)
    }

    /// What was typed about a mark that is still to come, or that was the last step.
    pub fn why(&self, mark: usize) -> Option<&str> {
        let lines = self.lines.as_slice().iter().flatten();
        let mut said = lines.filter_map(|line| match &line.step {
            Step::Said { mark: about, text } if *about == mark => Some(&**text),
            _ => None,
        });
        said.next_back()
    }

    pub fn app(&self) -> &App {
        &self.app
    }

    /// The creature as it is now, as the text of its file.
    pub fn text(&self) -> String {
        let texts = self.app.studio().contents().unwrap_or_default();
        texts.join("\n")
    }

    /// Something to draw with, which takes a while to get ready.
    pub fn painter(&self) -> Result<Painter, Box<dyn Error>> {
        let gpu = Gpu::open(&wgpu::Instance::default(), None)?;
        let renderer = Renderer::new(&gpu, SNAPSHOT, self.app.studio());
        Ok(Painter { gpu, renderer })
    }

    /// Draws what the window would show now without its panels, as a PNG. A cross is where the
    /// pointer is, and `path` is where it went, in pixels of the window.
    pub fn paint(
        &mut self,
        painter: &mut Painter,
        path: &[[f64; 2]],
    ) -> Result<Vec<u8>, Box<dyn Error>> {
        let (frame, _) = self.app.frame();
        let longest = frame.size[0].max(frame.size[1]).max(1);
        let scale = (WIDTH / f64::from(longest)).min(1.0);
        let size = frame
            .size
            .map(|side| ((f64::from(side) * scale).round() as u32).max(1));
        painter.renderer.load(&painter.gpu, self.app.studio());
        let frame = Frame {
            size,
            samples: 2,
            ..frame
        };
        let mut image = pixels(&painter.gpu, &painter.renderer, &frame)?;
        for ends in path.windows(2) {
            let ends = [ends[0], ends[1]].map(|at| at.map(|at| at * scale));
            draw_line(&mut image, size, ends);
        }
        if let Some([x, y]) = path.last().map(|at| at.map(|at| at * scale)) {
            const ARM: f64 = 9.0;
            draw_line(&mut image, size, [[x - ARM, y], [x + ARM, y]]);
            draw_line(&mut image, size, [[x, y - ARM], [x, y + ARM]]);
        }
        Ok(png(size, &image)?)
    }
}

pub struct Painter {
    gpu: Gpu,
    renderer: Renderer,
}

/// The picture that was taken of the window then.
pub fn picture(png: &str) -> Option<Vec<u8>> {
    STANDARD.decode(png).ok()
}

fn draw_line(image: &mut [u8], [width, height]: [u32; 2], [a, b]: [[f64; 2]; 2]) {
    let away = [b[0] - a[0], b[1] - a[1]];
    let steps = away[0].hypot(away[1]).ceil().clamp(1.0, 10_000.0);
    for i in 0..=steps as u32 {
        let part = f64::from(i) / steps;
        let [x, y] = [0, 1].map(|axis| (a[axis] + part * away[axis]).round());
        // Two pixels wide, or it gets lost.
        for [x, y] in [[x, y], [x + 1.0, y], [x, y + 1.0]] {
            if x >= 0.0 && y >= 0.0 && x < f64::from(width) && y < f64::from(height) {
                let at = 4 * (y as usize * width as usize + x as usize);
                image[at..at + 4].copy_from_slice(&[0, 255, 220, 255]);
            }
        }
    }
}

/// The first line that is not the same in two creatures, apart from how numbers are rounded.
fn difference(then: &[String; 2], now: &[String; 2]) -> Option<[String; 2]> {
    then.iter().zip(now).find_map(|(then, now)| {
        let (mut then, mut now) = (then.lines(), now.lines());
        loop {
            let (a, b) = (then.next(), now.next());
            if a.is_none() && b.is_none() {
                return None;
            }
            let [a, b] = [a, b].map(Option::unwrap_or_default);
            if !is_alike(a, b) {
                return Some([a, b].map(|line| line.trim().to_owned()));
            }
        }
    })
}

fn is_alike(a: &str, b: &str) -> bool {
    let is_gap = |c: char| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    let (mut a_parts, mut b_parts) = (a.split(is_gap), b.split(is_gap));
    a == b
        || loop {
            match (a_parts.next(), b_parts.next()) {
                (None, None) => break true,
                (Some(a), Some(b)) if a == b => {}
                (Some(a), Some(b)) => match (a.parse::<f64>(), b.parse::<f64>()) {
                    (Ok(a), Ok(b)) if (a - b).abs() <= SLACK * a.abs().max(1.0) => {}
                    _ => break false,
                },
                _ => break false,
            }
        }
}

#[cfg(test)]
mod tests;
