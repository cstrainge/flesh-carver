//! The `carving` block at the end of a creature's file, as text.
//!
//! It can be thousands of lines long, so it never goes through the parser for the rest of
//! the file. [`split`] takes it out first, and [`join`] puts it back.
//!
//! People edit this by hand too. [`Layout`] remembers how they wrote it: their comments,
//! their order and their spacing. Saving only writes the lines anew that say something
//! else than before.

use std::collections::{BTreeMap, HashMap};

const OPEN: &str = "carving { // the pose, the masks and every stroke of sculpting";

/// The block as it is in a file.
#[derive(Debug, Default)]
pub(crate) struct Section {
    /// The number of the line it starts on.
    pub at: usize,
    open: String,
    /// What is in it, with the number of each line.
    pub lines: Vec<(usize, String)>,
    close: String,
    /// Whether it has a `}`.
    pub is_closed: bool,
    /// The blank lines above it.
    gap: Option<String>,
}

/// Takes the block out of a file. What is left is the first part. If there is more than
/// one, as after merging in git, they become one.
pub(crate) fn split(text: &str) -> Option<(String, Section)> {
    take_out(text, false, false).or_else(|| take_out(text, true, false))
}

/// The file with blank lines where the block was, so that all else is on the line where
/// people see it.
pub(crate) fn blanked(text: &str) -> Option<String> {
    let taken = take_out(text, false, true).or_else(|| take_out(text, true, true))?;
    Some(taken.0)
}

/// Finds the block outside of any braces. If a brace is missing above it, everything looks
/// like it is inside of some, and `by_margin` goes by where the line starts.
fn take_out(text: &str, by_margin: bool, keep_lines: bool) -> Option<(String, Section)> {
    let mut rest = String::new();
    let mut section: Option<Section> = None;
    let (mut is_inside, mut depth, mut cut) = (false, 0usize, 0);
    for (i, line) in text.split_inclusive('\n').enumerate() {
        let bare = without_comment(line).trim();
        if let Some(section) = section.as_mut().filter(|_| is_inside) {
            // Someone who lost the `}` did not mean the next creature to be a part of it.
            let is_next = ["creature ", "trait ", "scatter "]
                .iter()
                .any(|word| line.starts_with(word));
            if bare == "}" {
                section.close = line.trim_end().to_owned();
                section.is_closed = true;
                is_inside = false;
            } else if is_next {
                is_inside = false;
            } else {
                let line = line.trim_end_matches(['\r', '\n']).to_owned();
                section.lines.push((i + 1, line));
            }
            if !is_next {
                if keep_lines {
                    rest.push('\n');
                }
                continue;
            }
        }
        let after = bare.strip_prefix("carving").map(str::trim_start);
        let is_empty = after.is_some_and(|after| {
            let inner = after.strip_prefix('{').and_then(|a| a.strip_suffix('}'));
            inner.is_some_and(|inner| inner.trim().is_empty())
        });
        let is_out = depth == 0 || by_margin && line.starts_with("carving");
        if is_out && (after == Some("{") || is_empty) {
            cut = if section.is_none() { rest.len() } else { cut };
            let section = section.get_or_insert_with(|| Section {
                at: i + 1,
                open: match is_empty {
                    true => OPEN.to_owned(),
                    false => line.trim_end().to_owned(),
                },
                close: "}".to_owned(),
                ..Section::default()
            });
            section.is_closed = is_empty;
            is_inside = !is_empty;
            depth = 0;
            if keep_lines {
                rest.push('\n');
            }
            continue;
        }
        depth = depth_after(line, depth);
        rest.push_str(line);
    }
    let mut section = section?;
    if !keep_lines && rest[cut..].trim().is_empty() {
        rest.truncate(cut);
        let end = rest.trim_end().len();
        let end = rest[end..].find('\n').map_or(rest.len(), |i| end + i + 1);
        section.gap = Some(rest.split_off(end));
    }
    Some((rest, section))
}

fn without_comment(line: &str) -> &str {
    line.split("//").next().unwrap_or_default()
}

/// How many braces are open after a line of the rest of the file.
fn depth_after(line: &str, mut depth: usize) -> usize {
    let mut is_text = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => is_text = !is_text,
            _ if is_text => {}
            '/' if line[i..].starts_with("//") => break,
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    depth
}

/// Puts a block, which may be empty, at the end of the rest of the file.
pub(crate) fn join(rest: &str, section: &str, gap: Option<&str>) -> String {
    let mut text = rest.to_owned();
    if !section.is_empty() {
        let newline = line_break(rest);
        if !text.ends_with('\n') {
            text += newline;
        }
        text += gap.unwrap_or(newline);
        text += section;
    }
    text
}

fn line_break(text: &str) -> &'static str {
    match text.contains("\r\n") {
        true => "\r\n",
        false => "\n",
    }
}

fn indent(line: &str) -> &str {
    &line[..line.len() - line.trim_start().len()]
}

/// One step of indentation, as the rest of the file has it.
fn step(rest: &str) -> &str {
    let mut indents = rest.lines().filter(|line| !line.trim().is_empty());
    let first = indents.find_map(|line| Some(indent(line)).filter(|i| !i.is_empty()));
    first.unwrap_or("  ")
}

/// What an entry is, and which other entries it keeps its order with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// There is one with this key, in any place.
    Setting(String),
    Mask,
    Stroke,
}

/// Something to write: a line, or a stroke with its points. Points start with a space.
#[derive(Clone, Debug)]
pub(super) struct Entry {
    pub kind: Kind,
    pub text: String,
}

/// An entry as someone wrote it.
#[derive(Clone, Debug)]
pub(super) struct Written {
    /// The number of its first line.
    pub at: usize,
    /// What the app would have written. Empty if it says nothing.
    pub entry: Entry,
    /// Comments, blank lines, and what makes no sense, from above it.
    pub before: Vec<String>,
    pub lines: Vec<String>,
    /// The comment after its first line.
    pub note: String,
    /// What goes along if the rest is written anew.
    pub extra: Vec<String>,
}

/// How the block was written when it was read.
#[derive(Clone, Debug, Default)]
pub(super) struct Layout {
    open: Option<String>,
    close: Option<String>,
    pub gap: Option<String>,
    pub written: Vec<Written>,
    /// What comes after the last entry.
    pub tail: Vec<String>,
}

/// Where an entry goes that was not there.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
    Start,
    Before(usize),
    After(usize),
    End,
}

impl Section {
    /// The older kind of file, which held this and nothing else, as a block in a file with
    /// this `rest`.
    pub fn from_carve_file(text: &str, rest: &str) -> Self {
        if let Some((_, section)) = split(text) {
            return section;
        }
        let step = step(rest);
        let lines = text.lines().enumerate().filter(|(_, line)| {
            // It says that this is a file.
            *line != "// Scars and pose. FleshCarver keeps this file up to date."
        });
        let lines = lines.map(|(i, line)| {
            let depth = match line.starts_with(char::is_whitespace) {
                true => 2,
                false => 1,
            };
            let line = match line.trim() {
                "" => String::new(),
                line => step.repeat(depth) + line,
            };
            (i + 1, line)
        });
        Section {
            at: 1,
            open: OPEN.to_owned(),
            lines: lines.collect(),
            close: "}".to_owned(),
            is_closed: true,
            gap: None,
        }
    }

    /// The block as it is.
    pub fn text(&self, rest: &str) -> String {
        let lines = self.lines.iter().map(|(_, line)| &**line);
        let lines = std::iter::once(&*self.open).chain(lines);
        finish(lines.chain([&*self.close]), rest)
    }

    pub(super) fn layout(&self, written: Vec<Written>, tail: Vec<String>) -> Layout {
        Layout {
            open: Some(self.open.clone()),
            close: Some(self.close.clone()),
            gap: self.gap.clone(),
            written,
            tail,
        }
    }
}

fn finish<'a>(lines: impl Iterator<Item = &'a str>, rest: &str) -> String {
    let newline = line_break(rest);
    let mut text = String::new();
    for line in lines {
        text += line;
        text += newline;
    }
    text
}

impl Layout {
    /// Writes the block with these entries. Empty if there is nothing to put in one, unless
    /// it `must` be there.
    pub fn text(&self, entries: &[Entry], rest: &str, must: bool) -> String {
        let lines = self.merge(entries, step(rest));
        let was_empty = self.open.is_some() && self.written.is_empty();
        if lines.iter().all(|line| line.trim().is_empty()) && !must && !was_empty {
            return String::new();
        }
        let lines = lines.iter().map(|line| &**line);
        let open = self.open.as_deref().unwrap_or(OPEN);
        let close = self.close.as_deref().unwrap_or("}");
        finish(std::iter::once(open).chain(lines).chain([close]), rest)
    }

    fn merge(&self, new: &[Entry], step: &str) -> Vec<String> {
        let first = self.written.first().and_then(|w| w.lines.first());
        let outer = first.map_or(step, |line| indent(line));
        let mut points = self.written.iter().filter_map(|w| w.lines.get(1));
        let inner = points.next().map(|line| indent(line));
        let inner = inner.filter(|inner| inner.len() > outer.len());
        let inner = inner.map_or_else(|| format!("{outer}{step}"), str::to_owned);
        let write = |out: &mut Vec<String>, entry: &Entry, note: &str| {
            for (i, line) in entry.text.lines().enumerate() {
                let indent = if line.starts_with(' ') { &inner } else { outer };
                let mut line = format!("{indent}{}", line.trim_start());
                if i == 0 && !note.is_empty() {
                    line = format!("{line} {note}");
                }
                out.push(line);
            }
        };

        let pairs = self.pair_up(new);
        let mut stays = vec![None; self.written.len()];
        for (new, old) in pairs.iter().enumerate() {
            if let Some(old) = old {
                stays[*old] = Some(new);
            }
        }
        let added = self.places(new, &pairs, &stays);
        let mut out = Vec::new();
        let add = |out: &mut Vec<String>, place| {
            for i in added.get(&place).into_iter().flatten() {
                write(out, &new[*i], "");
            }
        };
        add(&mut out, Place::Start);
        for (i, old) in self.written.iter().enumerate() {
            add(&mut out, Place::Before(i));
            match stays[i].map(|new_one: usize| &new[new_one]) {
                Some(entry) => {
                    out.extend_from_slice(&old.before);
                    if entry.text == old.entry.text {
                        out.extend_from_slice(&old.lines);
                    } else {
                        write(&mut out, entry, &old.note);
                        out.extend_from_slice(&old.extra);
                    }
                }
                None => {
                    // The comment right above goes too, as in the rest of the file.
                    let is_comment = |line: &&String| line.trim_start().starts_with("//");
                    let own = old.before.iter().rev().take_while(is_comment).count();
                    out.extend_from_slice(&old.before[..old.before.len() - own]);
                }
            }
            add(&mut out, Place::After(i));
        }
        add(&mut out, Place::End);
        out.extend_from_slice(&self.tail);
        out
    }

    /// Finds what was written before for each new entry, whether or not it says the same.
    fn pair_up(&self, new: &[Entry]) -> Vec<Option<usize>> {
        let mut pairs = vec![None; new.len()];
        let mut settings = HashMap::new();
        for (i, old) in self.written.iter().enumerate() {
            if let Kind::Setting(key) = &old.entry.kind {
                settings.entry(key).or_insert(i);
            }
        }
        for (pair, entry) in pairs.iter_mut().zip(new) {
            if let Kind::Setting(key) = &entry.kind {
                *pair = settings.remove(key);
            }
        }
        for kind in [Kind::Mask, Kind::Stroke] {
            let old = self.written.iter().map(|old| &old.entry);
            self.align(
                &numbers(old, &kind),
                &numbers(new.iter(), &kind),
                new,
                &mut pairs,
            );
        }
        pairs
    }

    /// Pairs up entries that have an order, so that none cross.
    fn align(&self, old: &[usize], new: &[usize], all: &[Entry], pairs: &mut [Option<usize>]) {
        let text = |i: usize| &*self.written[i].entry.text;
        let is_same = |(old, new): &(&usize, &usize)| text(**old) == all[**new].text;
        let head = old.iter().zip(new).take_while(is_same).count();
        let (old_rest, new_rest) = (&old[head..], &new[head..]);
        let ends = old_rest.iter().rev().zip(new_rest.iter().rev());
        let tail = ends.take_while(is_same).count();
        let middle = &old_rest[..old_rest.len() - tail];
        let mut known: HashMap<&str, Vec<usize>> = HashMap::new();
        for (at, i) in middle.iter().enumerate() {
            known.entry(text(*i)).or_default().push(at);
        }
        // How far both sides are done.
        let (mut old_at, mut new_at) = (0, 0);
        let count = new_rest.len() - tail;
        for at in 0..=count {
            let next = if at == count {
                Some(middle.len())
            } else {
                let places = known.get(&*all[new_rest[at]].text);
                places.and_then(|places| {
                    let done = places.partition_point(|place| *place < old_at);
                    places.get(done).copied()
                })
            };
            let Some(next) = next else { continue };
            // What lies between two that are the same has changed.
            let changed = middle[old_at..next].iter().zip(&new_rest[new_at..at]);
            changed.for_each(|(old, new)| pairs[*new] = Some(*old));
            if at < count {
                pairs[new_rest[at]] = Some(middle[next]);
            }
            (old_at, new_at) = (next + 1, at + 1);
        }
        let head = old[..head].iter().zip(new);
        let tail = old.iter().rev().zip(new.iter().rev()).take(tail);
        head.chain(tail)
            .for_each(|(old, new)| pairs[*new] = Some(*old));
    }

    /// Puts what was not there next to its own kind.
    fn places(
        &self,
        new: &[Entry],
        pairs: &[Option<usize>],
        stays: &[Option<usize>],
    ) -> BTreeMap<Place, Vec<usize>> {
        let first = |is_it: fn(&Kind) -> bool| {
            let mut old = self.written.iter().zip(stays);
            let at = old.position(|(old, stays)| stays.is_some() && is_it(&old.entry.kind));
            at.map_or(Place::End, Place::Before)
        };
        let stroke = first(|kind| *kind == Kind::Stroke);
        let mask = match first(|kind| *kind == Kind::Mask) {
            Place::End => stroke,
            place => place,
        };
        let mut last = [Place::Start, mask, stroke];
        let mut added: BTreeMap<Place, Vec<usize>> = BTreeMap::new();
        for (i, entry) in new.iter().enumerate() {
            let last = &mut last[match entry.kind {
                Kind::Setting(_) => 0,
                Kind::Mask => 1,
                Kind::Stroke => 2,
            }];
            match pairs[i] {
                Some(old) => *last = Place::After(old),
                None => added.entry(*last).or_default().push(i),
            }
        }
        added
    }
}

fn numbers<'a>(entries: impl Iterator<Item = &'a Entry>, kind: &Kind) -> Vec<usize> {
    let entries = entries.enumerate();
    let entries = entries.filter(|(_, entry)| entry.kind == *kind);
    entries.map(|(i, _)| i).collect()
}
