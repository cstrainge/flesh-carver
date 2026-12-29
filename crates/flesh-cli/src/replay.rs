//! `replay`: does again what somebody recorded in the window, and tells what happened.

use std::{fs, path::PathBuf, time::Duration};

use flesh_viewport::{
    desk::Action,
    hand::{Key, Modifiers},
    trip::{
        Outcome, Step,
        replay::{Painter, Replay, Went, picture},
    },
};

use crate::{
    Failure, Problem,
    args::{number, value},
    complain,
};

pub const USAGE: &str = "\
Usage: flesh-carver replay RECORDING.trip [options]

Does everything again that was done in the window while it was recorded, and tells what that
did, with the moments that were marked. No file but those in --out is written.

  --out DIR      Put the creature and pictures there for each mark: mark-1.flesh as it was,
                 mark-1-then.png is what the window showed, and mark-1-now.png is what this
                 version draws, with where the pointer went. Only the last needs a graphics
                 card
  --until MARK   Stop after this mark
  --no-drawing   Leave out the last kind of picture";

/// An image that takes longer than this is told.
const SLOW: Duration = Duration::from_millis(100);
/// How many lines of the creature's file are shown for each change, and how much of each.
const LINES: usize = 4;
const LETTERS: usize = 110;

pub fn run(args: Vec<String>) -> Result<(), Problem> {
    let mut path = None;
    let mut story = Story::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out" => story.out = Some(value(&arg, &mut args)?.into()),
            "--until" => story.until = Some(number(&arg, &value(&arg, &mut args)?)?),
            "--no-drawing" => story.draws = false,
            _ if arg.starts_with('-') || path.is_some() => {
                return Err(format!("unknown option {arg:?}").into());
            }
            _ => path = Some(PathBuf::from(arg)),
        }
    }
    let path = path.ok_or("which recording? Name a .trip file".to_owned())?;
    story.tell(&path).map_err(|error| {
        complain(&path.display().to_string(), &error.to_string());
        Problem::Failed
    })
}

/// What was told so far, and what is being done.
struct Story {
    out: Option<PathBuf>,
    until: Option<usize>,
    draws: bool,
    painter: Option<Painter>,
    /// The same thing done over and over is only told once: what it is, the last time in
    /// full, when it began, and how often.
    again: Option<(String, String, u64, usize)>,
    /// The button that is down: when that was, what it does, and the creature before.
    held: Option<(u64, String, String)>,
    /// Where the pointer went since the last press or longer rest.
    path: Vec<[f64; 2]>,
    with: Modifiers,
    is_typing: bool,
    message: Option<String>,
    /// How long every image took there, in microseconds, thinking and all.
    images: Vec<[u32; 2]>,
    /// The slowest since something was told.
    slowest: Option<[u32; 2]>,
    strayed: usize,
    unread: usize,
}

impl Default for Story {
    fn default() -> Self {
        Self {
            out: None,
            until: None,
            draws: true,
            painter: None,
            again: None,
            held: None,
            path: Vec::new(),
            with: Modifiers::default(),
            is_typing: false,
            message: None,
            images: Vec::new(),
            slowest: None,
            strayed: 0,
            unread: 0,
        }
    }
}

impl Story {
    fn tell(mut self, path: &std::path::Path) -> Result<(), Failure> {
        let mut replay = Replay::open(path)?;
        if let Some(out) = &self.out {
            fs::create_dir_all(out)?;
        }
        let start = &replay.start;
        println!(
            "Recorded on {} ({} UTC) with FleshCarver {} {} on {}",
            start.clock(0, false),
            start.clock(0, true),
            start.version,
            start.build,
            start.system
        );
        println!("On the table: {}\n", start.table.name);
        while let Some(step) = replay.step() {
            let went = match step {
                Ok(went) => went,
                Err(problem) => {
                    self.unread += 1;
                    if self.unread == 1 {
                        println!("  a line cannot be read: {problem}");
                    }
                    continue;
                }
            };
            self.follow(&mut replay, &went)?;
            if let (Step::Marked(mark), Some(until)) = (&went.line.step, self.until)
                && *mark >= until
            {
                break;
            }
        }
        self.settle(&replay);
        self.sum_up();
        Ok(())
    }

    fn follow(&mut self, replay: &mut Replay, went: &Went) -> Result<(), Failure> {
        let at = went.line.at;
        match &went.line.step {
            Step::Moved(to) => self.path.push(*to),
            Step::Held(held) => self.with = *held,
            Step::Panels { is_typing, .. } => self.is_typing = *is_typing,
            Step::Button(button, true) => {
                self.settle(replay);
                self.path.drain(..self.path.len().saturating_sub(1));
                let with = with(self.with);
                let deed = format!("{with}{button:?} button: {}", replay.app().deed());
                self.held = Some((at, deed, replay.text()));
            }
            Step::Button(_, false) => {
                let Some((since, deed, before)) = self.held.take() else {
                    return Ok(());
                };
                let seconds = (at - since) as f64 / 1e6;
                let way = match (self.path.first(), self.path.last()) {
                    (Some([x, y]), Some(to)) if [*x, *y] != *to => {
                        format!("from {x:.0}, {y:.0} to {:.0}, {:.0}", to[0], to[1])
                    }
                    (_, Some([x, y])) => format!("a click at {x:.0}, {y:.0}"),
                    _ => String::new(),
                };
                self.say(replay, since, &format!("{deed}, {way}, {seconds:.1} s"));
                tell_change(&before, &replay.text());
            }
            // Those that go into a field are nobody's business, and what came of them is told.
            Step::Key(_) if self.is_typing => {}
            Step::Key(key) => {
                self.settle(replay);
                let key = match key {
                    Key::Character(text) => text.to_uppercase(),
                    key => format!("{key:?}"),
                };
                self.say(replay, at, &format!("key {}{key}", with(self.with)));
            }
            Step::Wheel(_) => self.repeat(replay, at, "the wheel", "the wheel"),
            Step::Pinch(_) => self.repeat(replay, at, "a pinch", "a pinch"),
            Step::Asked { actions, .. } => {
                for action in actions {
                    if matches!(action, Action::Mark | Action::SayWhy(_) | Action::Search(_)) {
                        continue;
                    }
                    let whole = format!("{action:?}");
                    let end = whole.find(['(', ' ', '{']).unwrap_or(whole.len());
                    let whole = cut(&format!("panel: {whole}"));
                    self.repeat(replay, at, &format!("{action:?}")[..end], &whole);
                }
            }
            Step::Took { thinking, drawing } => {
                let took = [thinking + drawing, *thinking];
                self.images.push(took);
                self.slowest = self.slowest.max(Some(took));
            }
            Step::Sheet(sheet) => {
                let [width, height] = sheet.size;
                let text = format!("the view is {width} by {height}, scale {}", sheet.scale);
                self.repeat(replay, at, "the view is", &text);
            }
            Step::Picked(Outcome::Told(_)) => {}
            Step::Picked(outcome) => self.say(replay, at, &format!("file: {outcome:?}")),
            Step::Dropped(name) => self.say(replay, at, &format!("dropped {name}")),
            Step::Closing => self.say(replay, at, "closed the window"),
            Step::Shown(table) => {
                self.say(replay, at, &format!("on the table now: {}", table.name));
            }
            Step::Reread(_) => {
                self.say(
                    replay,
                    at,
                    "the creature's file was changed outside the app",
                );
            }
            Step::Marked(mark) => self.mark(replay, at, *mark)?,
            Step::Picture { mark, png } => {
                if let (Some(out), Some(png)) = (&self.out, picture(png)) {
                    fs::write(out.join(format!("mark-{mark}-then.png")), png)?;
                }
            }
            Step::Said { .. }
            | Step::Edit(_)
            | Step::Image
            | Step::Pen(_)
            | Step::KeyUp(_)
            | Step::LookAway => {}
        }
        if let Some([then, now]) = &went.strayed {
            self.strayed += 1;
            self.settle(replay);
            println!("  ! the creature became another one than it did there. The first line:");
            println!("    there: {}\n    here:  {}", cut(then), cut(now));
        }
        let message = replay.app().message().map(str::to_owned);
        if message != self.message {
            if let Some(message) = &message {
                self.settle(replay);
                println!("  it says: {message}");
            }
            self.message = message;
        }
        Ok(())
    }

    /// Tells something that is done many times in a row, once it is over.
    fn repeat(&mut self, replay: &Replay, at: u64, kind: &str, text: &str) {
        match &mut self.again {
            Some((own, last, _, count)) if own == kind => {
                text.clone_into(last);
                *count += 1;
            }
            _ => {
                self.settle(replay);
                self.again = Some((kind.to_owned(), text.to_owned(), at, 1));
            }
        }
    }

    /// Tells what was not told yet.
    fn settle(&mut self, replay: &Replay) {
        if let Some((_, text, at, count)) = self.again.take() {
            let times = match count {
                1 => String::new(),
                _ => format!(" (the last of {count})"),
            };
            println!("{} {text}{times}", clock(replay, at));
        }
        if let Some([all, thinking]) = self.slowest.take()
            && Duration::from_micros(all.into()) >= SLOW
        {
            let [all, thinking] = [all, thinking].map(|micros| micros / 1000);
            println!("  slow: an image took {all} ms there, {thinking} of it before drawing");
        }
    }

    fn say(&mut self, replay: &Replay, at: u64, text: &str) {
        self.settle(replay);
        println!("{} {text}", clock(replay, at));
    }

    fn mark(&mut self, replay: &mut Replay, at: u64, mark: usize) -> Result<(), Failure> {
        self.settle(replay);
        let why = replay.why(mark);
        let why = why.map_or(String::new(), |why| format!(" \"{why}\""));
        let utc = &replay.start.clock(at, true)[11..];
        println!(
            "\n=== MARK {mark} at {} ({utc} UTC){why}",
            clock(replay, at)
        );
        if let Some((since, deed, before)) = &self.held {
            let seconds = (at - since) as f64 / 1e6;
            println!("  in the middle of {deed}, for {seconds:.1} s");
            tell_change(before, &replay.text());
        }
        if let Some(out) = self.out.clone() {
            fs::write(out.join(format!("mark-{mark}.flesh")), replay.text())?;
            if self.draws
                && let Err(error) = self.draw(replay, &out.join(format!("mark-{mark}-now.png")))
            {
                self.draws = false;
                println!("  it cannot be drawn here: {error}");
            }
        }
        println!();
        Ok(())
    }

    fn draw(&mut self, replay: &mut Replay, to: &std::path::Path) -> Result<(), Failure> {
        if self.painter.is_none() {
            self.painter = Some(replay.painter()?);
        }
        if let Some(painter) = &mut self.painter {
            fs::write(to, replay.paint(painter, &self.path)?)?;
        }
        Ok(())
    }

    fn sum_up(&mut self) {
        self.images.sort_unstable();
        let millis = |share: usize| {
            let at = (self.images.len() * share / 100).min(self.images.len() - 1);
            f64::from(self.images[at][0]) / 1000.0
        };
        if !self.images.is_empty() {
            println!(
                "\n{} images there. Half took up to {:.1} ms, 95 of 100 up to {:.1}, the slowest \
                 {:.1}",
                self.images.len(),
                millis(50),
                millis(95),
                millis(100)
            );
        }
        match self.strayed {
            0 => println!("The creature was the same here as there after every edit."),
            n => println!("The creature was not the same here {n} times. Search for \"!\" above."),
        }
        if self.unread > 0 {
            println!("{} lines could not be read and were left out.", self.unread);
        }
    }
}

fn clock(replay: &Replay, at: u64) -> String {
    replay.start.clock(at, false)[11..].to_owned()
}

/// The keys that are held along with something, as they go in front of it.
fn with(held: Modifiers) -> String {
    let keys = [
        (held.control, "Ctrl+"),
        (held.logo, "Cmd+"),
        (held.alt, "Alt+"),
        (held.shift, "Shift+"),
    ];
    let keys = keys.into_iter().filter(|(is_held, _)| *is_held);
    keys.map(|(_, name)| name).collect()
}

fn cut(text: &str) -> String {
    match text.char_indices().nth(LETTERS) {
        Some((end, _)) => format!("{}...", &text[..end]),
        None => text.to_owned(),
    }
}

/// Shows which lines of the creature's file are others now.
fn tell_change(before: &str, after: &str) {
    if before == after {
        return println!("  the creature stayed the same");
    }
    let [before, after] = [before, after].map(|text| text.lines().collect::<Vec<_>>());
    let same = before.iter().zip(&after).take_while(|(a, b)| a == b);
    let first = same.count();
    let (before, after) = (&before[first..], &after[first..]);
    let same = before.iter().rev().zip(after.iter().rev());
    let last = same.take_while(|(a, b)| a == b).count();
    for (sign, lines) in [
        ("-", &before[..before.len() - last]),
        ("+", &after[..after.len() - last]),
    ] {
        for line in lines.iter().take(LINES) {
            println!("  {sign} {}", cut(line.trim()));
        }
        if lines.len() > LINES {
            println!("  {sign} and {} more lines", lines.len() - LINES);
        }
    }
}
