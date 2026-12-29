//! Splits source text into tokens. Every byte ends up in exactly one token.

use crate::Unit;
use crate::tree::{Kind, TokenData};
use std::ops::Range;

pub(crate) struct LexError {
    pub message: String,
    pub span: Range<usize>,
}

pub(crate) fn lex(source: &str) -> (Vec<TokenData>, Vec<LexError>) {
    let mut tokens = Vec::new();
    let mut errors = Vec::new();
    let mut pos = 0;
    while let Some(first) = source[pos..].chars().next() {
        let (kind, len, problem) = next_token(&source[pos..], first);
        let span = pos..pos + len;
        pos = span.end;
        if let Some(message) = problem {
            errors.push(LexError {
                message,
                span: span.clone(),
            });
        }
        tokens.push(TokenData { kind, span });
    }
    (tokens, errors)
}

/// Length of the prefix of `s` whose characters satisfy `pred`.
fn run(s: &str, pred: impl Fn(char) -> bool) -> usize {
    s.find(|c| !pred(c)).unwrap_or(s.len())
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Reads one token: its kind, its length in bytes, and what is wrong with it.
fn next_token(rest: &str, first: char) -> (Kind, usize, Option<String>) {
    // Two-character tokens go first so that `..` is not read as two dots.
    for (text, kind) in [
        ("..", Kind::DotDot),
        ("+=", Kind::PlusEq),
        ("-=", Kind::MinusEq),
        ("*=", Kind::StarEq),
        ("/=", Kind::SlashEq),
    ] {
        if rest.starts_with(text) {
            return (kind, 2, None);
        }
    }
    if rest.starts_with("//") {
        // Leave a CRLF line's `\r` to the spacing, outside the comment.
        let line = &rest[..run(rest, |c| c != '\n')];
        return (
            Kind::Comment,
            line.strip_suffix('\r').unwrap_or(line).len(),
            None,
        );
    }

    if first == '.' && rest[1..].starts_with(|c: char| c.is_ascii_digit()) {
        return number(rest);
    }

    let punctuation = match first {
        '\n' => Kind::Newline,
        '{' => Kind::LBrace,
        '}' => Kind::RBrace,
        '[' => Kind::LBracket,
        ']' => Kind::RBracket,
        '(' => Kind::LParen,
        ')' => Kind::RParen,
        ',' => Kind::Comma,
        ':' => Kind::Colon,
        '.' => Kind::Dot,
        '=' => Kind::Eq,
        '+' => Kind::Plus,
        '-' => Kind::Minus,
        '*' => Kind::Star,
        '/' => Kind::Slash,
        '"' => return string(rest),
        '#' => return color(rest),
        c if is_space(c) => return (Kind::Space, run(rest, is_space), None),
        c if c.is_ascii_digit() => return number(rest),
        c if c.is_alphabetic() || c == '_' => return (Kind::Ident, run(rest, is_word), None),
        c => {
            let message = format!("unexpected character `{}`", c.escape_debug());
            return (Kind::Invalid, c.len_utf8(), Some(message));
        }
    };
    (punctuation, 1, None)
}

/// Spacing within a line. A byte order mark counts, so that files which start
/// with one still load.
fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\u{feff}')
}

fn string(rest: &str) -> (Kind, usize, Option<String>) {
    let len = 1 + run(&rest[1..], |c| c != '"' && c != '\n');
    if rest[len..].starts_with('"') {
        (Kind::Str, len + 1, None)
    } else {
        (
            Kind::Invalid,
            len,
            Some("string is missing its closing `\"`".into()),
        )
    }
}

fn color(rest: &str) -> (Kind, usize, Option<String>) {
    let len = 1 + run(&rest[1..], is_word);
    let digits = &rest[1..len];
    if matches!(digits.len(), 3 | 6) && digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        (Kind::Color, len, None)
    } else {
        let message =
            "expected a color with six hex digits, such as `#C9B7A8`, or three, such as `#FFF`";
        (Kind::Invalid, len, Some(message.into()))
    }
}

/// Whether all of a text is one number, which can have a unit.
pub(crate) fn is_number(text: &str) -> bool {
    // One with a dot at the end could run into what is after it.
    text.starts_with(|c: char| c.is_ascii_digit())
        && !text.ends_with('.')
        && matches!(number(text), (Kind::Number, length, _) if length == text.len())
}

fn number(rest: &str) -> (Kind, usize, Option<String>) {
    let digits = |s: &str| run(s, |c| c.is_ascii_digit());
    let mut len = digits(rest);
    // In `0..1` the dots are a range, not a decimal point.
    if let Some(fraction) = rest[len..].strip_prefix('.')
        && !fraction.starts_with('.')
    {
        len += 1 + digits(fraction);
    }
    if let Some(exponent) = rest[len..].strip_prefix(['e', 'E']) {
        let sign = usize::from(exponent.starts_with(['+', '-']));
        match digits(&exponent[sign..]) {
            0 => {}
            n => len += 1 + sign + n,
        }
    }
    let value = &rest[..len];
    let unit = &rest[len..len + run(&rest[len..], is_word)];
    let total = len + unit.len();
    if !matches!(unit, "" | "deg") && Unit::from_name(unit).is_none() {
        let message = format!(
            "unknown unit `{unit}` on a number; there are `deg`, `mm`, `cm`, `m`, `in` and `ft`"
        );
        (Kind::Invalid, total, Some(message))
    } else if !value.parse::<f64>().is_ok_and(f64::is_finite) {
        (Kind::Invalid, total, Some("number is too large".into()))
    } else {
        (Kind::Number, total, None)
    }
}
