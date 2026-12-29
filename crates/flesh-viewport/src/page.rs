//! The help card of a tool: what it is for, how it is done step by step, and what even those
//! who know it may have missed.
//!
//! The texts are in the folder `help`, one file for each tool and one for all brushes, in this
//! much of Markdown: `# Title`, `## Heading`, `1.` steps, `-` points, `![what it shows](name)`
//! alone on a line, `**strong**` and `` `Key` ``. Keys are the ones that things have at first, and
//! [`Keymap::say`] turns them into what the artist has now.

use flesh_kernel::Brush;

use crate::{Tool, deed::Deed, keymap::Keymap};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Title(String),
    Heading(String),
    Text(String),
    Step(usize, String),
    Point(String),
    /// A picture by its name in [`picture`], and what it shows.
    Picture(String, String),
}

/// What there is a card about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Topic {
    pub tool: Tool,
    /// What the brush in hand does comes before the rest.
    pub brush: Option<Brush>,
}

const BRUSHES: &str = include_str!("../help/brushes.md");

fn source(tool: Tool) -> &'static str {
    match tool {
        Tool::Select => include_str!("../help/select.md"),
        Tool::Pose => include_str!("../help/pose.md"),
        Tool::Stretch => include_str!("../help/stretch.md"),
        Tool::Shape => include_str!("../help/shape.md"),
        Tool::Grow => include_str!("../help/grow.md"),
        Tool::Fan => include_str!("../help/pieces.md"),
        Tool::Web => include_str!("../help/web.md"),
        Tool::Muscle => include_str!("../help/muscle.md"),
        Tool::Fat => include_str!("../help/fat.md"),
        Tool::String => include_str!("../help/string.md"),
        Tool::Scar => include_str!("../help/scar.md"),
        Tool::Sculpt => include_str!("../help/sculpt.md"),
        Tool::Skin => include_str!("../help/skin.md"),
        Tool::Vein => include_str!("../help/veins.md"),
        Tool::Mask => include_str!("../help/mask.md"),
        Tool::Hair => include_str!("../help/hair.md"),
        Tool::Plate => include_str!("../help/plate.md"),
        Tool::Cut => include_str!("../help/cut.md"),
        Tool::Fuse => include_str!("../help/fuse.md"),
        Tool::Duplicate => include_str!("../help/duplicate.md"),
        Tool::Plug(tool) => &tool.about().help,
    }
}

/// How wide each picture is for its height. The card has to know before one is loaded.
pub const PICTURE_RATIO: f32 = 1000.0 / 428.0;

/// The picture of that name, as a WebP.
pub fn picture(name: &str) -> Option<&'static [u8]> {
    Some(match name {
        "select" => include_bytes!("../help/pictures/select.webp"),
        "pose" => include_bytes!("../help/pictures/pose.webp"),
        "grow" => include_bytes!("../help/pictures/grow.webp"),
        "sculpt" => include_bytes!("../help/pictures/sculpt.webp"),
        "muscle" => include_bytes!("../help/pictures/muscle.webp"),
        _ => return None,
    })
}

/// The whole card, with the keys as they are now.
pub fn page(topic: Topic, keymap: &Keymap) -> Vec<Block> {
    let mut page = Vec::new();
    if let Some(brush) = topic.brush {
        let deed = Deed::new(brush, false);
        page = section(&keymap.say(BRUSHES), deed.look().label);
    }
    page.extend(blocks(&keymap.say(source(topic.tool))));
    page
}

/// What a tool is for, from the top of its card.
pub fn purpose(tool: Tool) -> String {
    let texts = blocks(source(tool))
        .into_iter()
        .filter_map(|block| match block {
            Block::Text(text) => Some(text),
            _ => None,
        });
    texts.take(1).collect()
}

/// The part of a text under this title.
fn section(text: &str, title: &str) -> Vec<Block> {
    let is_title = |block: &Block| matches!(block, Block::Title(_));
    let all = blocks(text);
    let start = all
        .iter()
        .position(|block| *block == Block::Title(title.to_owned()));
    let Some(start) = start else {
        return Vec::new();
    };
    let rest = all[start + 1..].iter().position(is_title);
    let end = rest.map_or(all.len(), |rest| start + 1 + rest);
    all[start..end].to_vec()
}

fn blocks(text: &str) -> Vec<Block> {
    let mut step = 0;
    let mut blocks: Vec<Block> = Vec::new();
    // Whether the next line goes on with the last block.
    let mut goes_on = false;
    for line in text.lines().map(str::trim) {
        if line.is_empty() {
            goes_on = false;
            continue;
        }
        let number = line
            .split_once(". ")
            .filter(|(number, _)| number.parse::<usize>().is_ok());
        let picture = line
            .strip_prefix("![")
            .and_then(|line| line.strip_suffix(')')?.split_once("]("));
        let starts_over = line.starts_with('#');
        if starts_over {
            step = 0;
        }
        let block = if let Some(title) = line.strip_prefix("# ") {
            Block::Title(title.to_owned())
        } else if let Some(heading) = line.strip_prefix("## ") {
            Block::Heading(heading.to_owned())
        } else if let Some(point) = line.strip_prefix("- ") {
            Block::Point(point.to_owned())
        } else if let Some((_, text)) = number {
            step += 1;
            Block::Step(step, text.to_owned())
        } else if let Some((shows, name)) = picture {
            Block::Picture(name.to_owned(), shows.to_owned())
        } else {
            let last = blocks.last_mut().filter(|_| goes_on);
            if let Some(Block::Text(text) | Block::Point(text) | Block::Step(_, text)) = last {
                text.push(' ');
                text.push_str(line);
                continue;
            }
            Block::Text(line.to_owned())
        };
        goes_on = !starts_over && picture.is_none();
        blocks.push(block);
    }
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{help, keymap::is_for_texts};

    #[test]
    fn wrapped_lines_are_one_paragraph() {
        let text = "# One\nTwo\nthree\n\nfour\n- five\n  six\n1. seven\n3. eight";
        let all = [
            Block::Title("One".into()),
            Block::Text("Two three".into()),
            Block::Text("four".into()),
            Block::Point("five six".into()),
            Block::Step(1, "seven".into()),
            Block::Step(2, "eight".into()),
        ];
        assert_eq!(blocks(text), all);
    }

    #[test]
    fn every_tool_has_a_card_with_steps_and_tricks() {
        for tool in Tool::ALL {
            let page = page(Topic { tool, brush: None }, &Keymap::default());
            let title = Block::Title(tool.card().label.to_owned());
            assert_eq!(page[0], title);
            assert!(matches!(page[1], Block::Text(_)), "{tool:?} says what for");
            let count = |is: fn(&Block) -> bool| page.iter().filter(|block| is(block)).count();
            assert!(
                count(|block| matches!(block, Block::Step(..))) >= 2,
                "{tool:?}"
            );
            assert!(
                count(|block| matches!(block, Block::Point(_))) >= 2,
                "{tool:?}"
            );
        }
    }

    #[test]
    fn every_brush_has_a_card() {
        for deed in Deed::ROWS.iter().flatten().chain(&Deed::LAST) {
            let label = Deed::new(deed.brush, false).look().label;
            let about = section(BRUSHES, label);
            assert!(about.len() >= 3, "{label}: {about:?}");
            let other = deed.look().label;
            let says = format!("{about:?}");
            assert!(says.contains(other), "{label} does not mention {other}");
        }
    }

    /// Whoever writes a card finds out here that they made a mistake.
    #[test]
    fn the_cards_are_sound() {
        let texts = Tool::ALL.map(source).into_iter().chain([BRUSHES]);
        for block in texts.flat_map(blocks) {
            let text = match &block {
                Block::Picture(name, shows) => {
                    let picture = picture(name);
                    let picture = picture.unwrap_or_else(|| panic!("there is no picture {name}"));
                    // Where a lossy WebP says how big it is.
                    assert_eq!(&picture[12..16], b"VP8 ", "{name}");
                    let [width, height] =
                        [26, 28].map(|at| u16::from_le_bytes([picture[at], picture[at + 1]]));
                    let ratio = f32::from(width) / f32::from(height);
                    assert!(
                        (ratio - PICTURE_RATIO).abs() < 0.01,
                        "{name} is {width}x{height}"
                    );
                    shows
                }
                Block::Title(text)
                | Block::Heading(text)
                | Block::Text(text)
                | Block::Point(text)
                | Block::Step(_, text) => text,
            };
            assert!(text.matches("**").count() % 2 == 0, "{text}");
            assert!(text.matches('`').count() % 2 == 0, "{text}");
            for (style, key) in help::spans(text) {
                let is_known = is_for_texts(key);
                assert!(style != help::Style::Key || is_known, "{key} in: {text}");
            }
        }
    }
}
