//! Edits that change one part of a file and leave every other byte alone.
//!
//! Artists work by dragging in the viewport, and the file is what they diff in
//! git. So each edit touches as few lines as it can, matches the file's own
//! indentation, and rounds numbers to what a person would have written.
//!
//! Build one or more [`Edit`]s from nodes of a [`Tree`], then call
//! [`Tree::apply`] to get the new tree.
//!
//! ```
//! use flesh_syntax::ast::{Expr, File, Item};
//! use flesh_syntax::{Edit, parse};
//!
//! let src = "creature imp {\n  anatomy {\n    bone horn {\n      tilt = lean * 2 // sassy\n    }\n  }\n}\n";
//! let tree = parse(src).tree;
//! let Some(Item::Creature(imp)) = File::new(&tree).items().next() else { panic!() };
//! let tilt = imp.primitives().next().unwrap().properties().next().unwrap();
//!
//! // The drag is kept as an offset, so the `lean` slider still works.
//! let edit = Edit::nudge(tilt.value().unwrap(), 0.25).unwrap();
//! let tree = tree.apply(vec![edit]).unwrap();
//! assert_eq!(tree.text(), src.replace("lean * 2", "lean * 2 + 0.25"));
//! ```

use crate::ast::{AssignOp, Assignment, BinaryOp, Creature, Expr, Slider};
use crate::error::ParseError;
use crate::tree::{Element, Kind, Node, Token, Tree};
use std::fmt;
use std::ops::Range;

/// A number as the file should show it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Num {
    pub value: f64,
    /// Whether to write the `deg` unit.
    pub degrees: bool,
}

impl Num {
    pub fn degrees(value: f64) -> Self {
        Num {
            value,
            degrees: true,
        }
    }
}

impl From<f64> for Num {
    fn from(value: f64) -> Self {
        Num {
            value,
            degrees: false,
        }
    }
}

/// Rounds to four decimals, or to three significant digits if that keeps more.
/// This hides float noise such as `0.30000000000000004` from diffs.
impl fmt::Display for Num {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let leading_zeros = -self.value.abs().log10().floor();
        let decimals = if leading_zeros.is_finite() {
            leading_zeros as i32 + 2
        } else {
            0
        };
        let mut text = format!("{:.*}", decimals.clamp(4, 300) as usize, self.value);
        text.truncate(text.trim_end_matches('0').trim_end_matches('.').len());
        let text = if text == "-0" { "0" } else { &text };
        write!(f, "{text}{}", if self.degrees { "deg" } else { "" })
    }
}

/// A replacement for one stretch of a file. See [`Tree::apply`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    span: Range<usize>,
    text: String,
}

/// Why [`Tree::apply`] refused some edits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditError {
    /// Two edits change the same text.
    Overlap,
    /// The edited file would have syntax errors.
    Invalid(Vec<ParseError>),
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EditError::Overlap => write!(f, "two edits change the same text"),
            EditError::Invalid(errors) => {
                write!(f, "the edit would break the file")?;
                errors.first().map_or(Ok(()), |e| write!(f, ": {e}"))
            }
        }
    }
}

impl std::error::Error for EditError {}

impl Tree {
    /// Applies edits built from this tree's nodes, all at once.
    ///
    /// Refuses to produce a file with syntax errors, so a bad edit cannot
    /// damage what the artist has saved. A file that already has errors must be
    /// fixed before it can be edited this way.
    pub fn apply(&self, mut edits: Vec<Edit>) -> Result<Tree, EditError> {
        // The sort is stable, so insertions at one place keep their order.
        edits.sort_by_key(|e| (e.span.start, e.span.end));
        if edits
            .windows(2)
            .any(|two| two[1].span.start < two[0].span.end)
        {
            return Err(EditError::Overlap);
        }
        // Dragging something about does this many times for every move of the pointer.
        let numbers: Vec<_> = edits
            .iter()
            .map(|e| (e.span.clone(), e.text.as_str()))
            .collect();
        if let Some(tree) = self.with_numbers(&numbers) {
            return Ok(tree);
        }
        let mut text = String::with_capacity(self.source().len());
        let mut done = 0;
        for edit in &edits {
            text.push_str(&self.source()[done..edit.span.start]);
            text.push_str(&edit.text);
            done = edit.span.end;
        }
        text.push_str(&self.source()[done..]);
        let parsed = crate::parse(&text);
        if parsed.errors.is_empty() {
            Ok(parsed.tree)
        } else {
            Err(EditError::Invalid(parsed.errors))
        }
    }
}

impl Edit {
    /// Replaces a whole value, such as a slider's default or a material name.
    /// Returns `None` if `value` is only part of a larger expression.
    pub fn replace(value: Node<'_>, text: impl Into<String>) -> Option<Edit> {
        is_whole_value(value).then(|| Edit {
            span: value.span(),
            text: text.into(),
        })
    }

    /// Replaces a whole value with a number. Returns `None` if the number is
    /// not finite, or for the reason in [`Edit::replace`].
    pub fn set(value: Node<'_>, number: impl Into<Num>) -> Option<Edit> {
        let number = number.into();
        number
            .value
            .is_finite()
            .then(|| Edit::replace(value, number.to_string()))?
    }

    /// Moves a value by `delta` and keeps any formula behind it.
    ///
    /// A plain number is changed in place. A formula such as `-0.08 * hunch`
    /// gains an offset, `-0.08 * hunch + 0.02`, and later nudges change that
    /// offset instead of adding more. This is what a drag should use, because
    /// the sliders that drive the value go on working.
    ///
    /// Returns `None` if the value cannot take a number (a tuple, for example),
    /// if the units disagree, or for a reason in [`Edit::set`].
    pub fn nudge(value: Node<'_>, delta: impl Into<Num>) -> Option<Edit> {
        let delta = delta.into();
        if !delta.value.is_finite() || !is_whole_value(value) {
            return None;
        }
        if let Some(old) = constant(value) {
            return Edit::set(value, sum(old, delta)?);
        }
        match value.expr()? {
            Expr::Binary {
                op: op @ (BinaryOp::Add | BinaryOp::Sub),
                lhs,
                rhs,
            } => {
                if let Some(mut old) = constant(rhs) {
                    if op == BinaryOp::Sub {
                        old.value = -old.value;
                    }
                    let span = lhs.span().end..value.span().end;
                    // A comment between the operator and the number stays put,
                    // and the new offset goes after both.
                    if !value.tree().source()[span.clone()].contains("//") {
                        return Some(Edit {
                            span,
                            text: offset(sum(old, delta)?),
                        });
                    }
                }
            }
            Expr::Color(_) | Expr::Str(_) | Expr::Bool(_) | Expr::Tuple(_) | Expr::List(_) => {
                return None;
            }
            _ => {}
        }
        let end = value.span().end;
        Some(Edit {
            span: end..end,
            text: offset(delta),
        })
    }

    /// Sets a property in a block, adding a line for it if it is not there.
    /// `block` is the node of a primitive, material, scatter or override.
    pub fn set_property(block: Node<'_>, name: &str, value: impl fmt::Display) -> Option<Edit> {
        let properties = || block.children().filter_map(Assignment::cast);
        let existing = properties()
            .filter(|a| a.target().is_some_and(|t| t.text() == name))
            .last();
        if let Some(existing) = existing {
            let old = existing.value()?;
            if existing.op()? == AssignOp::Set {
                return Edit::replace(old, value.to_string());
            }
            // Setting a value outright replaces an adjustment such as `*=`.
            let span = existing.op_token()?.span().start..old.span().end;
            return Some(Edit {
                span,
                text: format!("= {value}"),
            });
        }
        let last = properties().last();
        // Line the `=` up with the property above.
        let width = last.and_then(|l| {
            let gap = l.op_token()?.span().start - l.node().span().start;
            Some(gap + usize::from(l.op()? != AssignOp::Set))
        });
        let padding = width
            .unwrap_or(0)
            .saturating_sub(name.chars().count())
            .max(1);
        let line = format!("{name}{:padding$}= {value}", "");
        insert(block, last.map(Assignment::node), &[(0, line)])
    }

    /// Adds a line at the end of a block, such as `radius *= 1.2`.
    pub fn add_line(block: Node<'_>, line: &str) -> Option<Edit> {
        let last = block.children().filter_map(Assignment::cast).last();
        insert(block, last.map(Assignment::node), &[(0, line.to_owned())])
    }

    /// Adds a line below another one, with the same spacing.
    pub fn add_below(line: Node<'_>, text: &str) -> Option<Edit> {
        insert(line.parent()?, Some(line), &[(0, text.to_owned())])
    }

    /// Adds a primitive at the end of a creature's `anatomy`, creating the
    /// section if there is none.
    pub fn add_primitive(
        creature: Creature<'_>,
        kind: &str,
        name: &str,
        properties: &[(&str, &str)],
    ) -> Option<Edit> {
        let width = properties
            .iter()
            .map(|(n, _)| n.chars().count())
            .max()
            .unwrap_or(0);
        let mut lines = vec![(0, format!("{kind} {name} {{"))];
        lines.extend(
            properties
                .iter()
                .map(|(n, v)| (1, format!("{n:width$} = {v}"))),
        );
        lines.push((0, "}".to_owned()));
        add_to_section(creature, Kind::AnatomySection, lines, true)
    }

    /// Adds a line such as `size = 2` at the end of a creature's `params`, creating the
    /// section if there is none.
    pub fn add_param(creature: Creature<'_>, line: &str) -> Option<Edit> {
        let lines = vec![(0, line.to_owned())];
        add_to_section(creature, Kind::ParamsSection, lines, false)
    }

    /// Adds a block with these lines at the end of a creature's `sliders`, creating the
    /// section if there is none.
    pub fn add_slider(creature: Creature<'_>, name: &str, lines: &[String]) -> Option<Edit> {
        let lines = slider_block(name, lines);
        add_to_section(creature, Kind::SlidersSection, lines, true)
    }

    /// Adds a line such as `scale = 50` at the end of a creature's `size`, creating the section
    /// if there is none.
    pub fn add_size(creature: Creature<'_>, line: &str) -> Option<Edit> {
        let lines = vec![(0, line.to_owned())];
        add_to_section(creature, Kind::SizeSection, lines, false)
    }

    /// Writes the block of a slider anew, with these lines and none of the old ones.
    pub fn rewrite_slider(slider: Slider<'_>, lines: &[String]) -> Option<Edit> {
        let block = slider.node();
        let source = block.tree().source();
        let outer = indent(source, block.span().start);
        let step = first_indent(source);
        let lines = slider_block(slider.name()?, lines).into_iter();
        let lines = lines.enumerate().map(|(i, (depth, line))| match i {
            0 => line,
            _ => format!("{outer}{}{line}", step.repeat(depth)),
        });
        Some(Edit {
            span: block.span(),
            text: lines.collect::<Vec<_>>().join(line_break(source)),
        })
    }

    /// Writes a block anew. The text is that of a whole block, as from [`Node::text`].
    pub fn rewrite(block: Node<'_>, text: impl Into<String>) -> Edit {
        Edit {
            span: block.span(),
            text: text.into(),
        }
    }

    /// Calls a part something else in one place. Every other mention needs an edit of
    /// its own. Returns `None` if `name` is not a name.
    pub fn rename(name: Token<'_>, to: &str) -> Option<Edit> {
        (name.kind() == Kind::Ident).then(|| Edit {
            span: name.span(),
            text: to.to_owned(),
        })
    }

    /// Puts a copy of a block below it. `edits` are built from the block's own nodes,
    /// and change the copy instead. Returns `None` if they overlap or are outside of it.
    pub fn copy(block: Node<'_>, mut edits: Vec<Edit>) -> Option<Edit> {
        let source = block.tree().source();
        let span = block.span();
        edits.sort_by_key(|edit| (edit.span.start, edit.span.end));
        let mut text = String::new();
        let mut done = span.start;
        for edit in &edits {
            if edit.span.start < done || edit.span.end > span.end {
                return None;
            }
            text.push_str(&source[done..edit.span.start]);
            text.push_str(&edit.text);
            done = edit.span.end;
        }
        text.push_str(&source[done..span.end]);
        let line = &source[start_of_line(source, span.start)..span.start];
        let indent = &line[..line.len() - line.trim_start().len()];
        Some(Edit {
            span: span.end..span.end,
            text: format!("\n\n{indent}{text}"),
        })
    }

    /// Deletes a statement or block, along with a comment on its line and any
    /// comment lines directly above it.
    ///
    /// Other parts may still refer to what was deleted. That is not checked.
    pub fn remove(statement: Node<'_>) -> Edit {
        let source = statement.tree().source();
        let mut span = statement.span();
        let line_start = start_of_line(source, span.start);
        let line_end = end_of_line(source, span.end);
        let after = source[span.end..line_end].trim();
        let alone = source[line_start..span.start].trim().is_empty()
            && (after.is_empty() || after.starts_with("//"));
        if !alone {
            return Edit {
                span,
                text: String::new(),
            };
        }

        span = line_start..line_end;
        let line_above = |start: usize| {
            let end = start.checked_sub(1)?;
            let start = start_of_line(source, end);
            Some((start, source[start..end].trim()))
        };
        while let Some((start, text)) = line_above(span.start)
            && text.starts_with("//")
        {
            span.start = start;
        }
        // Do not leave two blank lines, or one against a brace.
        let next_end = end_of_line(source, span.end);
        let below = source[span.end..next_end].trim();
        match line_above(span.start) {
            Some((start, "")) if below.is_empty() || below.starts_with('}') => span.start = start,
            Some((_, above)) if above.ends_with('{') && below.is_empty() => span.end = next_end,
            _ => {}
        }
        Edit {
            span,
            text: String::new(),
        }
    }
}

/// Whether a node stands on its own as a value, so that replacing it with any
/// other expression cannot change what the text around it means.
fn is_whole_value(node: Node<'_>) -> bool {
    let Some(parent) = node.parent() else {
        return false;
    };
    let is_first = || {
        parent
            .children()
            .find(|n| n.kind().is_expr())
            .is_some_and(|n| n == node)
    };
    node.kind().is_expr()
        && match parent.kind() {
            Kind::Binary | Kind::Unary | Kind::Field | Kind::Call | Kind::Scatter => false,
            Kind::Assignment | Kind::Index => !is_first(),
            _ => true,
        }
}

/// The value of a number, with or without a leading `-`.
fn constant(node: Node<'_>) -> Option<Num> {
    match node.expr()? {
        Expr::Number { value, degrees } => Some(Num { value, degrees }),
        Expr::Neg(inner) => match inner.expr()? {
            Expr::Number { value, degrees } => Some(Num {
                value: -value,
                degrees,
            }),
            _ => None,
        },
        _ => None,
    }
}

fn sum(a: Num, b: Num) -> Option<Num> {
    let value = a.value + b.value;
    (a.degrees == b.degrees && value.is_finite()).then_some(Num {
        value,
        degrees: a.degrees,
    })
}

/// The text that adds `num` to the end of a formula. Empty if it rounds to zero.
fn offset(num: Num) -> String {
    let size = Num {
        value: num.value.abs(),
        ..num
    };
    // `a - a` leaves float noise, which must not turn into a real offset.
    if size.value < 1e-9 {
        String::new()
    } else if num.value < 0.0 {
        format!(" - {size}")
    } else {
        format!(" + {size}")
    }
}

fn slider_block(name: &str, lines: &[String]) -> Vec<(usize, String)> {
    let mut block = vec![(0, format!("{name} {{"))];
    block.extend(lines.iter().map(|line| (1, line.clone())));
    block.push((0, "}".to_owned()));
    block
}

/// Adds lines at the end of a section of a creature, creating it if there is none. `apart`
/// leaves a blank line above them.
fn add_to_section(
    creature: Creature<'_>,
    kind: Kind,
    mut lines: Vec<(usize, String)>,
    apart: bool,
) -> Option<Edit> {
    let title = match kind {
        Kind::ParamsSection => "params {",
        Kind::SlidersSection => "sliders {",
        Kind::SizeSection => "size {",
        _ => "anatomy {",
    };
    let node = creature.node();
    let (block, after) = match node.children().filter(|n| n.kind() == kind).last() {
        Some(section) => {
            let after = section.children().last();
            if after.is_some() && apart {
                lines.insert(0, (0, String::new()));
            }
            (section, after)
        }
        None => {
            lines.iter_mut().for_each(|(depth, _)| *depth += 1);
            lines.insert(0, (0, title.to_owned()));
            lines.push((0, "}".to_owned()));
            let after = node.children().filter(|n| n.kind() != Kind::Bases).last();
            if after.is_some() {
                lines.insert(0, (0, String::new()));
            }
            (node, after)
        }
    };
    insert(block, after, &lines)
}

fn start_of_line(source: &str, at: usize) -> usize {
    source[..at].rfind('\n').map_or(0, |i| i + 1)
}

/// The end of the line holding `at`, after its line break.
fn end_of_line(source: &str, at: usize) -> usize {
    source[at..].find('\n').map_or(source.len(), |i| at + i + 1)
}

/// The spacing at the start of the line holding `at`.
fn indent(source: &str, at: usize) -> &str {
    let line = &source[start_of_line(source, at)..];
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

fn line_break(source: &str) -> &str {
    match source.contains("\r\n") {
        true => "\r\n",
        false => "\n",
    }
}

/// One step of indentation is whatever the first indented line uses.
fn first_indent(source: &str) -> &str {
    let mut indents = source.lines().map(|line| indent(line, 0));
    indents.find(|i| !i.is_empty()).unwrap_or("  ")
}

/// Adds lines to a block, after the child `after` or at the block's start.
/// Each line comes with its depth relative to the block's contents.
fn insert(block: Node<'_>, after: Option<Node<'_>>, lines: &[(usize, String)]) -> Option<Edit> {
    let source = block.tree().source();
    let newline = line_break(source);
    let step = first_indent(source);
    let outer = indent(source, block.span().start);

    let mut elements = block.elements();
    let mut at = elements.by_ref().find_map(|e| match (e, after) {
        (Element::Node(n), Some(after)) if n == after => Some(n.span().end),
        (Element::Token(t), None) if t.kind() == Kind::LBrace => Some(t.span().end),
        _ => None,
    })?;
    // Skip past a comment on the same line, and see what the line ends with.
    let mut line_ends = false;
    for element in elements {
        let Element::Token(token) = element else {
            break;
        };
        match token.kind() {
            Kind::Space => {}
            Kind::Comment => at = token.span().end,
            Kind::Newline => {
                line_ends = true;
                break;
            }
            _ => break,
        }
    }

    let sibling = after.map(|n| n.span().start).filter(|&start| {
        source[start_of_line(source, start)..start]
            .trim()
            .is_empty()
    });
    let inner = sibling.map_or_else(
        || format!("{outer}{step}"),
        |s| indent(source, s).to_owned(),
    );
    let mut text = String::new();
    for (depth, line) in lines {
        text.push_str(newline);
        if !line.is_empty() {
            text.push_str(&inner);
            text.push_str(&step.repeat(*depth));
            text.push_str(line);
        }
    }
    if !line_ends {
        // Whatever closes the block was on this line. Give it one of its own.
        text.push_str(newline);
        text.push_str(outer);
    }
    let rest = &source[at..];
    let spaces = if line_ends {
        0
    } else {
        rest.len() - rest.trim_start_matches(' ').len()
    };
    Some(Edit {
        span: at..at + spaces,
        text,
    })
}
