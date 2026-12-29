//! Recursive descent for blocks and statements, Pratt parsing for expressions.
//!
//! A statement ends at a line break, except inside `(...)` and `[...]` or
//! straight after a binary operator. After a syntax error the parser skips to
//! the end of the statement or block and carries on, so one mistake does not
//! hide the next.

use crate::Parse;
use crate::error::{LineCol, ParseError};
use crate::lexer;
use crate::tree::{Builder, Checkpoint, Kind, TokenData};
use std::ops::Range;

/// How deeply expressions may nest before the parser gives up on them, to
/// protect the stack from hostile or broken input.
const MAX_DEPTH: usize = 128;

/// Signals that an error has been reported and the current statement is lost.
struct Abort;
type Result<T = ()> = std::result::Result<T, Abort>;

struct Parser<'s> {
    source: &'s str,
    tokens: Vec<TokenData>,
    /// Next token to add to the tree, trivia included.
    pos: usize,
    /// Next token that is not trivia. `tokens.len()` at the end of the file.
    next: usize,
    /// Whether a line break sits between the previous token and `next`.
    after_newline: bool,
    /// Whether a line break ends the current expression.
    line_bound: bool,
    depth: usize,
    builder: Builder,
    errors: Vec<ParseError>,
}

pub(crate) fn parse(source: &str) -> Parse {
    let (tokens, lex_errors) = lexer::lex(source);
    let mut parser = Parser {
        source,
        tokens,
        pos: 0,
        next: 0,
        after_newline: false,
        line_bound: false,
        depth: 0,
        builder: Builder::default(),
        errors: Vec::new(),
    };
    for error in lex_errors {
        parser.push_error(error.message, error.span);
    }
    parser.find_next();
    parser.file();

    let Parser {
        tokens,
        builder,
        mut errors,
        ..
    } = parser;
    errors.sort_by_key(|e| e.span.start);
    Parse {
        tree: builder.build(source.to_owned(), tokens, errors.is_empty()),
        errors,
    }
}

/// Tokens.
impl Parser<'_> {
    fn find_next(&mut self) {
        self.next = self.pos;
        self.after_newline = false;
        while let Some(token) = self.tokens.get(self.next).filter(|t| t.kind.is_trivia()) {
            self.after_newline |= token.kind == Kind::Newline;
            self.next += 1;
        }
    }

    /// The next token's kind, wherever it is.
    fn peek(&self) -> Kind {
        self.tokens.get(self.next).map_or(Kind::Eof, |t| t.kind)
    }

    /// The next token's kind, unless a line break has ended the expression.
    fn peek_in_expr(&self) -> Kind {
        if self.line_bound && self.after_newline {
            Kind::Newline
        } else {
            self.peek()
        }
    }

    fn next_span(&self) -> Range<usize> {
        let end = self.source.len();
        self.tokens
            .get(self.next)
            .map_or(end..end, |t| t.span.clone())
    }

    fn next_text(&self) -> &str {
        &self.source[self.next_span()]
    }

    fn at_word(&self, word: &str) -> bool {
        self.peek() == Kind::Ident && self.next_text() == word
    }

    /// Adds spacing and comments before the next token to the innermost node.
    fn flush_trivia(&mut self) {
        for id in self.pos..self.next {
            self.builder.token(id);
        }
        self.pos = self.next;
    }

    fn bump(&mut self) {
        self.flush_trivia();
        if self.next < self.tokens.len() {
            self.builder.token(self.next);
            self.pos = self.next + 1;
            self.find_next();
        }
    }

    fn eat(&mut self, kind: Kind) -> bool {
        let found = self.peek() == kind;
        if found {
            self.bump();
        }
        found
    }

    fn expect(&mut self, kind: Kind, wanted: &str) -> Result {
        if self.eat(kind) {
            Ok(())
        } else {
            self.fail(&format!("expected {wanted}"))
        }
    }

    fn expect_word(&mut self, word: &str) -> Result {
        if self.at_word(word) {
            self.bump();
            Ok(())
        } else {
            self.fail(&format!("expected `{word}`"))
        }
    }
}

/// Nodes and errors.
impl Parser<'_> {
    /// Marks the start of the next token. Trivia before it stays outside.
    fn checkpoint(&mut self) -> Checkpoint {
        self.flush_trivia();
        self.builder.checkpoint()
    }

    fn start(&mut self, kind: Kind) {
        let here = self.checkpoint();
        self.builder.start_at(here, kind);
    }

    fn finish(&mut self) {
        self.builder.finish();
    }

    fn push_error(&mut self, message: String, span: Range<usize>) {
        let position = LineCol::of(self.source, span.start);
        self.errors.push(ParseError {
            message,
            position,
            span,
        });
    }

    /// Reports `wanted` against the next token and abandons the statement.
    fn fail<T>(&mut self, wanted: &str) -> Result<T> {
        // The lexer has already explained what is wrong with an invalid token,
        // and one error is enough when the file stops short.
        let end = self.source.len();
        let ended =
            self.peek() == Kind::Eof && self.errors.last().is_some_and(|e| e.span.start == end);
        if self.peek() != Kind::Invalid && !ended {
            let found = match self.peek() {
                Kind::Eof => "the end of the file".to_owned(),
                _ => format!("`{}`", self.next_text()),
            };
            self.push_error(format!("{wanted}, found {found}"), self.next_span());
        }
        Err(Abort)
    }

    /// Runs `rule` inside a node of `kind`. If the rule aborts, closes what it
    /// left open and skips to where the next statement can start.
    fn statement(&mut self, kind: Kind, rule: impl FnOnce(&mut Self) -> Result) {
        self.start(kind);
        let open = self.builder.open_nodes();
        let (line_bound, depth, start) = (self.line_bound, self.depth, self.next);
        let result = rule(self);
        (self.line_bound, self.depth) = (line_bound, depth);
        while self.builder.open_nodes() > open {
            self.finish();
        }
        if result.is_err() {
            self.recover(start);
        }
        self.finish();
    }

    /// Skips the rest of the line, or a whole block if one opens on it. Stops
    /// before a `}` that closes an enclosing block. `start` is where the
    /// failed statement began, and at least that token is consumed.
    fn recover(&mut self, start: usize) {
        self.start(Kind::Error);
        let mut braces = 0usize;
        loop {
            let progressed = self.next > start;
            match self.peek() {
                Kind::Eof => break,
                Kind::RBrace if braces == 0 => break,
                _ if progressed && braces == 0 && self.after_newline => break,
                Kind::LBrace => braces += 1,
                Kind::RBrace => braces -= 1,
                _ => {}
            }
            let closed_block = self.peek() == Kind::RBrace && braces == 0;
            self.bump();
            if closed_block {
                break;
            }
        }
        self.finish();
    }

    /// Parses `{ ... }`, calling `item` until the closing brace. Each call must
    /// consume a token, which [`Parser::statement`] guarantees.
    fn block(&mut self, mut item: impl FnMut(&mut Self)) -> Result {
        let open = self.next_span().start;
        self.expect(Kind::LBrace, "`{`")?;
        loop {
            match self.peek() {
                Kind::RBrace => {
                    self.bump();
                    return Ok(());
                }
                Kind::Eof => {
                    let open = LineCol::of(self.source, open);
                    return self.fail(&format!(
                        "expected `}}` to close the block opened at {open}"
                    ));
                }
                _ => item(self),
            }
        }
    }

    /// Checks that nothing else follows a statement on its line.
    fn end_of_line(&mut self) -> Result {
        if self.after_newline || matches!(self.peek(), Kind::RBrace | Kind::Eof) {
            Ok(())
        } else {
            self.fail("expected the end of the line")
        }
    }
}

fn is_assign_op(kind: Kind) -> bool {
    use Kind::*;
    matches!(kind, Eq | PlusEq | MinusEq | StarEq | SlashEq)
}

/// Files, sections and statements.
impl Parser<'_> {
    fn file(&mut self) {
        // The root takes leading trivia too, so it cannot use `start`.
        let beginning = self.builder.checkpoint();
        self.builder.start_at(beginning, Kind::File);
        while self.peek() != Kind::Eof {
            if self.at_word("creature") {
                self.statement(Kind::Creature, Self::creature);
            } else if self.at_word("trait") {
                self.statement(Kind::Trait, Self::trait_);
            } else if self.at_word("scatter") {
                self.statement(Kind::Scatter, Self::scatter);
            } else if self.peek() == Kind::RBrace {
                // Recovery never crosses a `}`, so a stray one is eaten here.
                let _ = self.fail::<()>("expected `creature`, `trait` or `scatter`");
                self.start(Kind::Error);
                self.bump();
                self.finish();
            } else {
                self.statement(Kind::Error, |p| {
                    p.fail("expected `creature`, `trait` or `scatter`")
                });
            }
        }
        self.flush_trivia();
        self.finish();
    }

    fn creature(&mut self) -> Result {
        self.bump();
        self.expect(Kind::Ident, "a creature name")?;
        if self.eat(Kind::Colon) {
            self.start(Kind::Bases);
            self.expect(Kind::Ident, "a creature or trait name")?;
            while self.eat(Kind::Plus) {
                self.expect(Kind::Ident, "a creature or trait name")?;
            }
            self.finish();
        }
        self.sections()
    }

    /// A trait has a creature's body but cannot inherit.
    fn trait_(&mut self) -> Result {
        self.bump();
        self.expect(Kind::Ident, "a trait name")?;
        if self.peek() == Kind::Colon {
            return self.fail("expected `{`, because a trait cannot inherit");
        }
        self.sections()
    }

    fn sections(&mut self) -> Result {
        self.block(|p| {
            let section = if p.peek() == Kind::Ident {
                p.next_text()
            } else {
                ""
            };
            match section {
                "params" => p.section(Kind::ParamsSection, |p| {
                    p.statement(Kind::Param, Self::param)
                }),
                "materials" => p.section(Kind::MaterialsSection, |p| {
                    p.statement(Kind::Material, |p| {
                        p.expect(Kind::Ident, "a material name")?;
                        p.block(Self::property)
                    })
                }),
                "anatomy" => p.section(Kind::AnatomySection, |p| {
                    if p.at_word("scatter") {
                        p.statement(Kind::Scatter, Self::scatter)
                    } else {
                        p.statement(Kind::Primitive, Self::primitive)
                    }
                }),
                "react" => p.section(Kind::ReactSection, |p| {
                    p.statement(Kind::Assignment, Self::reaction)
                }),
                "sliders" => p.section(Kind::SlidersSection, |p| {
                    p.statement(Kind::Slider, |p| {
                        p.expect(Kind::Ident, "a name for the slider")?;
                        p.block(|p| p.statement(Kind::Assignment, Self::reaction))
                    })
                }),
                "size" => p.section(Kind::SizeSection, Self::property),
                _ => p.statement(Kind::Error, |p| {
                    p.fail(
                        "expected `params`, `materials`, `anatomy`, `sliders`, `size` or `react`",
                    )
                }),
            }
        })
    }

    fn section(&mut self, kind: Kind, item: impl FnMut(&mut Self)) {
        self.statement(kind, |p| {
            p.bump();
            p.block(item)
        });
    }

    /// `name = default [low .. high] rand(low .. high)`
    fn param(&mut self) -> Result {
        self.expect(Kind::Ident, "a parameter name")?;
        self.expect(Kind::Eq, "`=`")?;
        self.line_bound = true;
        // A `[` here opens the bounds, not an index into the default.
        self.expr(Postfix::NoIndex)?;
        // The bounds and `rand` may come in either order, once each.
        let (mut bounds, mut rand) = (false, false);
        loop {
            if !bounds && self.peek_in_expr() == Kind::LBracket {
                bounds = true;
                self.start(Kind::Bounds);
                self.range(Kind::RBracket, "`]`")?;
            } else if !rand && !self.after_newline && self.at_word("rand") {
                rand = true;
                self.start(Kind::Rand);
                self.bump();
                if self.peek_in_expr() != Kind::LParen {
                    return self.fail("expected `(` after `rand`");
                }
                self.range(Kind::RParen, "`)`")?;
            } else {
                return self.end_of_line();
            }
            self.finish();
        }
    }

    /// The opening bracket, `low .. high`, and the closing bracket.
    fn range(&mut self, close: Kind, close_text: &str) -> Result {
        self.bump();
        self.free_lines(|p| {
            p.expr(Postfix::All)?;
            p.expect(Kind::DotDot, "`..`")?;
            p.expr(Postfix::All)?;
            p.expect(close, close_text)
        })
    }

    /// `kind name { ... }`
    fn primitive(&mut self) -> Result {
        self.expect(Kind::Ident, "a primitive such as `spline` or `plate`")?;
        self.expect(Kind::Ident, "a name for the primitive")?;
        self.block(Self::property)
    }

    /// `name = value`, `name *= value` and so on.
    fn property(&mut self) {
        self.statement(Kind::Assignment, |p| {
            p.property_name()?;
            p.assign_op()?;
            p.value()
        });
    }

    fn property_name(&mut self) -> Result {
        self.start(Kind::Name);
        self.expect(Kind::Ident, "a property name")?;
        self.finish();
        Ok(())
    }

    /// `path = value`, where the path may index and call.
    fn reaction(&mut self) -> Result {
        if self.peek() != Kind::Ident {
            return self.fail("expected a property path or `layer(...)`");
        }
        self.line_bound = true;
        // The line break before the path does not end it.
        self.after_newline = false;
        self.postfix(Postfix::All)?;
        self.assign_op()?;
        self.value()
    }

    fn assign_op(&mut self) -> Result {
        if is_assign_op(self.peek()) {
            self.bump();
            Ok(())
        } else {
            self.fail("expected `=`, `+=`, `-=`, `*=` or `/=`")
        }
    }

    fn value(&mut self) -> Result {
        self.line_bound = true;
        self.expr(Postfix::All)?;
        self.end_of_line()
    }

    /// `scatter name on host { ... }`
    fn scatter(&mut self) -> Result {
        self.bump();
        self.expect(Kind::Ident, "a name for the scatter")?;
        self.expect_word("on")?;
        if self.peek() != Kind::Ident {
            return self.fail("expected the curve to scatter on");
        }
        self.postfix(Postfix::All)?;
        self.block(|p| {
            // `params` and `override` can still be property names.
            let after = p.kind_after_next();
            if p.at_word("params") && !is_assign_op(after) {
                p.statement(Kind::ScatterParams, Self::scatter_params);
            } else if p.at_word("override") && !is_assign_op(after) {
                p.statement(Kind::Override, Self::scatter_override);
            } else {
                p.property();
            }
        })
    }

    fn kind_after_next(&self) -> Kind {
        let rest = self.tokens.get(self.next + 1..).unwrap_or_default();
        rest.iter()
            .find(|t| !t.kind.is_trivia())
            .map_or(Kind::Eof, |t| t.kind)
    }

    /// `params(t) { ... }`
    fn scatter_params(&mut self) -> Result {
        self.bump();
        self.expect(Kind::LParen, "`(`")?;
        self.expect_word("t")?;
        self.expect(Kind::RParen, "`)`")?;
        self.block(Self::property)
    }

    /// `override at t = position (options) { ... }`
    fn scatter_override(&mut self) -> Result {
        self.bump();
        self.expect_word("at")?;
        self.expect_word("t")?;
        self.expect(Kind::Eq, "`=`")?;
        // A `(` here opens the options, not a call on the position.
        self.expr(Postfix::NoCall)?;
        if self.peek() == Kind::LParen {
            self.args()?;
        }
        self.block(Self::property)
    }
}

/// Which brackets may follow an operand outside parentheses.
#[derive(Clone, Copy, PartialEq)]
enum Postfix {
    All,
    NoIndex,
    NoCall,
}

/// Binding power of a leading `-`: tighter than `*`, looser than `.`.
const UNARY_POWER: u8 = 3;

fn binary_power(op: Kind) -> Option<u8> {
    match op {
        Kind::Plus | Kind::Minus => Some(1),
        Kind::Star | Kind::Slash => Some(2),
        _ => None,
    }
}

/// Expressions.
impl Parser<'_> {
    fn expr(&mut self, postfix: Postfix) -> Result {
        self.expr_above(0, postfix)
    }

    /// Parses operators that bind tighter than `floor`.
    fn expr_above(&mut self, floor: u8, postfix: Postfix) -> Result {
        if self.depth == MAX_DEPTH {
            return self.fail("expression is nested too deeply");
        }
        self.depth += 1;
        let start = self.checkpoint();
        if self.peek_in_expr() == Kind::Minus {
            self.start(Kind::Unary);
            self.bump();
            self.expr_above(UNARY_POWER, postfix)?;
            self.finish();
        } else {
            self.postfix(postfix)?;
        }
        // Requiring more than `floor` makes equal operators group to the left.
        while let Some(power) = binary_power(self.peek_in_expr()).filter(|p| *p > floor) {
            self.builder.start_at(start, Kind::Binary);
            self.bump();
            // The right side may start on the next line.
            self.after_newline = false;
            self.expr_above(power, postfix)?;
            self.finish();
        }
        self.depth -= 1;
        Ok(())
    }

    /// An operand and any `.field`, `[index]` or `(args)` after it.
    fn postfix(&mut self, allowed: Postfix) -> Result {
        let start = self.checkpoint();
        // Only names can be indexed, called or have fields.
        let is_path = self.peek_in_expr() == Kind::Ident;
        self.primary()?;
        if !is_path {
            return Ok(());
        }
        loop {
            match self.peek_in_expr() {
                Kind::Dot => {
                    self.builder.start_at(start, Kind::Field);
                    self.bump();
                    if self.peek_in_expr() == Kind::Newline {
                        return self.fail("expected a name after `.`");
                    }
                    self.expect(Kind::Ident, "a name after `.`")?;
                }
                Kind::LBracket if allowed != Postfix::NoIndex => {
                    self.builder.start_at(start, Kind::Index);
                    self.bump();
                    self.free_lines(|p| {
                        p.expr(Postfix::All)?;
                        p.expect(Kind::RBracket, "`]`")
                    })?;
                }
                Kind::LParen if allowed != Postfix::NoCall => {
                    self.builder.start_at(start, Kind::Call);
                    self.args()?;
                }
                _ => return Ok(()),
            }
            self.finish();
        }
    }

    fn primary(&mut self) -> Result {
        match self.peek_in_expr() {
            Kind::Number | Kind::Color | Kind::Str => self.leaf(Kind::Literal),
            Kind::Ident if matches!(self.next_text(), "true" | "false") => self.leaf(Kind::Literal),
            Kind::Ident => self.leaf(Kind::Name),
            Kind::LParen => return self.paren_or_tuple(),
            Kind::LBracket => {
                self.start(Kind::List);
                self.bump();
                self.comma_separated(Kind::RBracket, "`,` or `]`", |p| p.expr(Postfix::All))?;
                self.finish();
            }
            Kind::Newline => return self.fail("expected a value before the end of the line"),
            _ => return self.fail("expected a value"),
        }
        Ok(())
    }

    fn leaf(&mut self, kind: Kind) {
        self.start(kind);
        self.bump();
        self.finish();
    }

    /// `(a)` groups. A comma makes it a tuple.
    fn paren_or_tuple(&mut self) -> Result {
        let start = self.checkpoint();
        self.bump();
        let mut kind = Kind::Paren;
        self.free_lines(|p| {
            p.expr(Postfix::All)?;
            if p.eat(Kind::Comma) {
                kind = Kind::Tuple;
                p.comma_separated(Kind::RParen, "`,` or `)`", |p| p.expr(Postfix::All))
            } else {
                p.expect(Kind::RParen, "`,` or `)`")
            }
        })?;
        self.builder.start_at(start, kind);
        self.finish();
        Ok(())
    }

    /// `(value, name: value)`
    fn args(&mut self) -> Result {
        self.start(Kind::Args);
        self.bump();
        self.comma_separated(Kind::RParen, "`,` or `)`", |p| {
            if p.peek() == Kind::Ident && p.kind_after_next() == Kind::Colon {
                p.start(Kind::NamedArg);
                p.bump();
                p.bump();
                p.expr(Postfix::All)?;
                p.finish();
                Ok(())
            } else {
                p.expr(Postfix::All)
            }
        })?;
        self.finish();
        Ok(())
    }

    /// Items up to and including `close`. A trailing comma is allowed.
    fn comma_separated(
        &mut self,
        close: Kind,
        wanted: &str,
        mut item: impl FnMut(&mut Self) -> Result,
    ) -> Result {
        self.free_lines(|p| {
            while !p.eat(close) {
                item(p)?;
                if !p.eat(Kind::Comma) {
                    return p.expect(close, wanted);
                }
            }
            Ok(())
        })
    }

    /// Runs `rule` with line breaks treated as plain spacing.
    fn free_lines(&mut self, rule: impl FnOnce(&mut Self) -> Result) -> Result {
        let outer = std::mem::replace(&mut self.line_bound, false);
        let result = rule(self);
        self.line_bound = outer;
        result
    }
}
