//! Finds a command by what someone types who may not know what it is called here.
//!
//! What people call things is in `help/find.txt`, so that anyone can add to it.

use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

use crate::commands::Command;

/// A command that fits, and the words it was found by if those are not in its name.
pub struct Found<'a> {
    pub command: &'a Command,
    pub why: Option<String>,
    /// What part of the whole list it is in. Only while nothing is typed.
    pub title: Option<String>,
}

/// How many of those that were used last come before the others.
const LAST: usize = 5;

/// They say nothing about what someone wants.
const SAYS_NOTHING: &str = "a an the this that these those there here to of on in into at for from \
    with and or so but if i im my me we you your it its is are am be was were has have had do does \
    did dont doesnt how what where which who why when can cant could should would will want wanna \
    need needs like just please some any thing things thingy stuff something somehow way really \
    fuck fucking fucked shit shitty damn goddamn bloody hell oh ok hey now";
/// They say a little.
const SAYS_LITTLE: &str = "make makes making made get gets getting got put puts give gives let go \
    goes going change use set add new more less him her his them their he she they one all not no \
    too very bit model creature off out up down";

static NOTHING: LazyLock<HashSet<&str>> =
    LazyLock::new(|| SAYS_NOTHING.split_whitespace().collect());
static LITTLE: LazyLock<HashSet<String>> =
    LazyLock::new(|| SAYS_LITTLE.split_whitespace().map(stem).collect());
static BOOK: LazyLock<Book> = LazyLock::new(|| Book::read(include_str!("../help/find.txt")));

#[derive(Default)]
struct Book {
    lines: HashMap<String, Vec<Phrase>>,
    /// The start of a name, and what everything that starts like it is called too.
    starts: Vec<(String, Vec<Phrase>)>,
    /// Which groups of words that mean the same a word is in.
    same: HashMap<String, Vec<usize>>,
}

#[derive(Clone)]
struct Phrase {
    text: String,
    words: Vec<String>,
}

impl Phrase {
    fn new(text: &str) -> Self {
        let text = text.trim().to_owned();
        let words = stems(&text);
        Self { text, words }
    }
}

impl Book {
    fn read(text: &str) -> Self {
        let mut book = Self::default();
        let mut groups = 0;
        // What is above the first empty line but one explains the file.
        for line in text.lines().skip_while(|line| !line.starts_with("~ ")) {
            if let Some(same) = line.strip_prefix("~ ") {
                for word in stems(same) {
                    let own = book.same.entry(word).or_default();
                    if own.last() != Some(&groups) {
                        own.push(groups);
                    }
                }
                groups += 1;
            } else if let Some((name, tags)) = line.split_once(" = ") {
                let tags = phrases(tags);
                match name.strip_suffix('*') {
                    Some(start) => book.starts.push((start.to_owned(), tags)),
                    None => book.lines.entry(name.to_owned()).or_default().extend(tags),
                }
            }
        }
        book
    }

    fn of(&self, label: &str) -> Vec<Phrase> {
        // "*: Thickness" is there for "Finger: Thickness" and the like.
        let any = match label.split_once(": ") {
            Some((_, name)) => format!("*: {name}"),
            None => format!("*: {label}"),
        };
        let whole = [label, &any]
            .into_iter()
            .filter_map(|it| self.lines.get(it));
        let starts = self.starts.iter();
        let starts = starts.filter(|(start, _)| label.starts_with(start) || any.starts_with(start));
        let all = whole.chain(starts.map(|(_, tags)| tags));
        all.flatten().cloned().collect()
    }

    fn mean_the_same(&self, one: &str, other: &str) -> bool {
        let groups = |word| self.same.get(word).map_or(&[][..], Vec::as_slice);
        groups(one)
            .iter()
            .any(|group| groups(other).contains(group))
    }
}

fn phrases(tags: &str) -> Vec<Phrase> {
    let tags = tags.split(',').map(Phrase::new);
    tags.filter(|tag| !tag.words.is_empty()).collect()
}

/// The words without their endings. Those that say nothing are left out, unless there are no
/// others.
fn stems(text: &str) -> Vec<String> {
    let text = text.to_lowercase().replace(['\'', '\u{2019}'], "");
    let words = text.split(|c: char| !c.is_alphanumeric());
    let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
    let telling = words.iter().filter(|word| !NOTHING.contains(**word));
    let telling: Vec<String> = telling.map(|word| stem(word)).collect();
    if telling.is_empty() {
        words.into_iter().map(stem).collect()
    } else {
        telling
    }
}

/// "scales", "scaling" and "scale" are the same word.
fn stem(word: &str) -> String {
    let mut word = word.to_owned();
    if !word.is_ascii() {
        return word;
    }
    if let Some(start) = word.strip_suffix("ies").filter(|start| start.len() > 2) {
        word = format!("{start}y");
    }
    if word.len() > 3 && word.ends_with('s') && !word.ends_with("ss") {
        word.pop();
    }
    if word.len() > 7 && word.ends_with("tor") {
        word.truncate(word.len() - 2);
    }
    for ending in ["ing", "ed", "er"] {
        if let Some(start) = word.strip_suffix(ending).filter(|start| start.len() > 2) {
            word.truncate(start.len());
            // "bigger" is "big", but "taller" is not "tal".
            let mut last = word.bytes().rev();
            let (end, before) = (last.next(), last.next());
            if end == before && !matches!(end, Some(b'l' | b's')) {
                word.pop();
            }
            break;
        }
    }
    // "veiny" and "scaley" are "vein" and "scale".
    if word.len() > 4 && word.ends_with('y') {
        word.pop();
        let mut last = word.bytes().rev();
        if last.next() == last.next() {
            word.pop();
        }
    }
    if word.len() > 3 && word.ends_with('e') {
        word.pop();
    }
    word
}

/// How many letters are wrong, missing, too many or swapped with the next one.
fn slips(one: &str, other: &str) -> usize {
    let (one, other): (Vec<char>, Vec<char>) = (one.chars().collect(), other.chars().collect());
    let mut rows = vec![vec![0; other.len() + 1]; one.len() + 1];
    for i in 0..=one.len() {
        for j in 0..=other.len() {
            rows[i][j] = if i == 0 || j == 0 {
                i + j
            } else {
                let is_same = one[i - 1] == other[j - 1];
                let mut least = rows[i - 1][j - 1] + usize::from(!is_same);
                least = least.min(rows[i - 1][j] + 1).min(rows[i][j - 1] + 1);
                if i > 1 && j > 1 && one[i - 1] == other[j - 2] && one[i - 2] == other[j - 1] {
                    least = least.min(rows[i - 2][j - 2] + 1);
                }
                least
            };
        }
    }
    rows[one.len()][other.len()]
}

/// How well a typed word fits one of ours, from 0 to 1.
fn fits(typed: &str, ours: &str) -> f32 {
    if typed == ours {
        1.0
    } else if ours.starts_with(typed) {
        // Someone may still be typing.
        if typed.len() > 2 { 0.85 } else { 0.6 }
    } else if BOOK.mean_the_same(typed, ours) {
        0.8
    } else if (typed.len() > 4 && ours.contains(typed)) || (ours.len() > 4 && typed.contains(ours))
    {
        0.6
    } else {
        0.0
    }
}

/// A typed word with what it stands for among our words, and how much it says.
struct Typed {
    ours: HashMap<String, f32>,
    weight: f32,
}

impl Typed {
    fn new(word: &str, known: &HashMap<&str, usize>, count: usize) -> Self {
        let fitting = known.keys().map(|ours| (*ours, fits(word, ours)));
        let mut ours: HashMap<String, f32> = fitting
            .filter(|(_, fit)| *fit > 0.0)
            .map(|(ours, fit)| (ours.to_owned(), fit))
            .collect();
        let letters = word.chars().count();
        if ours.is_empty() && letters > 3 && !word.chars().any(|c| c.is_ascii_digit()) {
            let allowed = if letters > 6 { 2 } else { 1 };
            let near = |ours: &str| {
                // What is still being typed can have a mistake as well.
                let start: String = ours.chars().take(letters).collect();
                let whole = slips(word, ours);
                let least = if letters > 4 {
                    whole.min(slips(word, &start) + 1)
                } else {
                    whole
                };
                (ours.chars().count() > 2 && least <= allowed).then_some(least)
            };
            let near: Vec<_> = known
                .keys()
                .filter_map(|it| Some((*it, near(it)?)))
                .collect();
            let least = near.iter().map(|(_, slips)| *slips).min();
            let nearest = near.into_iter().filter(|(_, slips)| Some(*slips) == least);
            ours.extend(nearest.map(|(ours, _)| (ours.to_owned(), 0.7)));
        }
        let uses = ours.iter().filter(|(_, fit)| **fit > 0.65);
        let uses: usize = uses.map(|(ours, _)| known[&**ours]).sum();
        let mut weight = (1.0 + count as f32 / uses.max(1) as f32).ln();
        if ours.is_empty() {
            weight = 2.5;
        }
        if LITTLE.contains(word) {
            weight *= 0.25;
        }
        Self { ours, weight }
    }

    fn fit(&self, words: &[String]) -> f32 {
        let fits = words.iter().filter_map(|word| self.ours.get(word));
        fits.copied().fold(0.0, f32::max)
    }
}

/// How much of what was typed is in these words, from 0 to 1.
fn covered(typed: &[Typed], words: &[String]) -> f32 {
    let all: f32 = typed.iter().map(|it| it.weight).sum();
    typed
        .iter()
        .map(|it| it.weight * it.fit(words))
        .sum::<f32>()
        / all.max(1e-3)
}

/// How much of these words was typed, from 0 to 1.
fn used(typed: &[Typed], words: &[String]) -> f32 {
    let is_used = |word: &&String| typed.iter().any(|it| it.ours.contains_key(*word));
    words.iter().filter(is_used).count() as f32 / words.len().max(1) as f32
}

struct Entry<'a> {
    command: &'a Command,
    /// The whole label, and what is after the group in it.
    label: Vec<String>,
    name: Vec<String>,
    more: Vec<String>,
    tags: Vec<Phrase>,
}

impl<'a> Entry<'a> {
    fn new(command: &'a Command) -> Self {
        let name = command
            .label
            .split_once(": ")
            .map_or(&*command.label, |it| it.1);
        let mut tags = BOOK.of(&command.label);
        tags.extend(phrases(&command.words));
        Self {
            command,
            label: stems(&command.label),
            name: stems(name),
            more: stems(&command.more),
            tags,
        }
    }

    fn words(&self) -> HashSet<&str> {
        let tags = self.tags.iter().flat_map(|tag| &tag.words);
        let all = self.label.iter().chain(tags).chain(&self.more);
        all.map(String::as_str).collect()
    }

    /// How well it fits, and the tag that it fits by.
    fn score(&self, typed: &[Typed]) -> (f32, Option<&Phrase>) {
        let of = |words: &[String], core: &[String]| {
            covered(typed, words) * (0.65 + 0.35 * used(typed, core))
        };
        let by_name = 1.15 * of(&self.label, &self.name);
        let by_tag = self
            .tags
            .iter()
            .map(|tag| (of(&tag.words, &tag.words), tag));
        let by_tag = by_tag.max_by(|a, b| {
            a.0.total_cmp(&b.0)
                .then(b.1.text.len().cmp(&a.1.text.len()))
        });
        // What was typed may be spread over the name and several tags.
        let mut all = self.label.clone();
        all.extend(self.tags.iter().flat_map(|tag| tag.words.iter().cloned()));
        let spread = covered(typed, &all);
        let (tag_score, tag) = by_tag.map_or((0.0, None), |(score, tag)| (score, Some(tag)));
        let told = 0.4 * covered(typed, &self.more);
        let best = by_name.max(tag_score).max(0.7 * spread).max(told);
        // One that only repeats the name explains nothing.
        let is_news = |tag: &&Phrase| tag.words.iter().any(|word| !self.label.contains(word));
        let tag = tag.filter(|_| tag_score > by_name && tag_score > 0.2);
        let tag = tag.filter(is_news);
        (best + 0.15 * spread + 0.1 * told, tag)
    }
}

/// The commands that fit what was typed, best first. With nothing typed, all that can be done
/// right now, starting with those that were used last, and each part under its title.
pub fn find<'a>(list: &'a [Command], text: &str, recent: &[String]) -> Vec<Found<'a>> {
    let age = |command: &Command| recent.iter().position(|label| *label == command.label);
    if text.trim().is_empty() {
        let can = list.iter().filter(|command| command.why_not.is_none());
        let mut can: Vec<_> = can
            .map(|command| match age(command).filter(|age| *age < LAST) {
                Some(age) => ((0, age), "Used last".to_owned(), command),
                None => {
                    let (place, title) = command.heading();
                    ((1 + place, 0), title, command)
                }
            })
            .collect();
        // What a panel shows stays in the order that it has there.
        let titles: Vec<String> = can.iter().map(|it| it.1.clone()).collect();
        can.sort_by_key(|((place, age), title, _)| {
            (*place, *age, titles.iter().position(|it| it == title))
        });
        let found = can.into_iter().map(|(_, title, command)| Found {
            command,
            why: None,
            title: Some(title),
        });
        return found.collect();
    }
    let entries: Vec<Entry<'_>> = list.iter().map(Entry::new).collect();
    let mut known: HashMap<&str, usize> = HashMap::new();
    for word in entries.iter().flat_map(Entry::words) {
        *known.entry(word).or_default() += 1;
    }
    let typed = stems(text);
    let typed: Vec<Typed> = typed
        .iter()
        .map(|word| Typed::new(word, &known, list.len()))
        .collect();
    let mut found: Vec<(f32, Found<'_>)> = entries
        .iter()
        .map(|entry| {
            let (mut score, tag) = entry.score(&typed);
            if score > 0.0
                && let Some(age) = age(entry.command)
            {
                score += 0.05 / (1 + age) as f32;
            }
            if entry.command.why_not.is_some() {
                score *= 0.9;
            }
            // The tool itself before what it lets you set.
            if score > 0.0 && entry.command.label.starts_with("Tool: ") {
                score += 0.04;
            }
            let why = tag.map(|tag| tag.text.clone());
            let command = entry.command;
            (
                score,
                Found {
                    command,
                    why,
                    title: None,
                },
            )
        })
        .collect();
    let best = found.iter().map(|(score, _)| *score).fold(0.0, f32::max);
    found.retain(|(score, _)| *score > 0.12 && *score > 0.35 * best);
    // It keeps the order of those that fit as well.
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    if found.is_empty() {
        return by_first_letters(list, text);
    }
    found.into_iter().map(|(_, found)| found).collect()
}

/// "ncr" is short for "New creature".
fn by_first_letters<'a>(list: &'a [Command], text: &str) -> Vec<Found<'a>> {
    let text = text.trim().to_lowercase();
    let is_short_for = |label: &str| {
        let label = label.to_lowercase();
        let mut letters = label.chars();
        text.chars().count() > 1
            && label.chars().next() == text.chars().next()
            && text.chars().all(|c| letters.any(|letter| letter == c))
    };
    let fit = list.iter().filter(|command| is_short_for(&command.label));
    fit.map(|command| Found {
        command,
        why: None,
        title: None,
    })
    .collect()
}

/// Whether someone who does not know its name can find it.
#[cfg(test)]
pub fn has_tags(command: &Command) -> bool {
    !BOOK.of(&command.label).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endings_do_not_matter() {
        for (one, other) in [
            ("scales", "scaling"),
            ("bigger", "big"),
            ("muscles", "muscle"),
            ("cutting", "cut"),
            ("bodies", "body"),
            ("longer", "long"),
            ("furry", "fur"),
            ("scaley", "scales"),
        ] {
            assert_eq!(stem(one), stem(other));
        }
    }

    #[test]
    fn a_swap_is_one_slip() {
        assert_eq!(slips("muslce", "muscle"), 1);
        assert_eq!(slips("smoth", "smooth"), 1);
        assert_eq!(slips("", "ab"), 2);
    }
}
