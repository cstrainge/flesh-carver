//! Typed views over the syntax tree.
//!
//! Views borrow the tree and cost nothing to copy. Accessors return `None`
//! where a syntax error left a hole; in a file that parsed without errors,
//! `None` means that an optional part is absent.

use crate::Unit;
use crate::tree::{Kind, Node, Token, Tree};

macro_rules! views {
    ($($(#[$doc:meta])* $name:ident)*) => {$(
        $(#[$doc])*
        #[derive(Debug, Clone, Copy)]
        pub struct $name<'t>(Node<'t>);

        impl<'t> $name<'t> {
            /// The syntax node behind this view, for its span, text and comments.
            pub fn node(self) -> Node<'t> {
                self.0
            }

            #[allow(dead_code)]
            pub(crate) fn cast(node: Node<'t>) -> Option<Self> {
                (node.kind() == Kind::$name).then_some(Self(node))
            }
        }
    )*};
}

views! {
    /// A whole `.flesh` file.
    File
    /// `creature name : base + trait { ... }`, or `trait name { ... }`
    Creature
    /// `name = default [low .. high] rand(low .. high)`
    Param
    /// `name { ... }` in `materials`.
    Material
    /// `name { ... }` in `sliders`.
    Slider
    /// `kind name { ... }` in `anatomy`.
    Primitive
    /// `target = value`, or with a compound operator.
    Assignment
    /// `scatter name on host { ... }`
    Scatter
    /// `override at t = position (options) { ... }`
    Override
}

#[derive(Debug, Clone, Copy)]
pub enum Item<'t> {
    Creature(Creature<'t>),
    /// A trait has a creature's sections and never any bases.
    Trait(Creature<'t>),
    Scatter(Scatter<'t>),
}

/// The `n`th identifier directly inside `node`, keywords included.
fn ident<'t>(node: Node<'t>, n: usize) -> Option<&'t str> {
    node.tokens()
        .filter(|t| t.kind() == Kind::Ident)
        .nth(n)
        .map(Token::text)
}

fn exprs<'t>(node: Node<'t>) -> impl Iterator<Item = Node<'t>> {
    node.children().filter(|n| n.kind().is_expr())
}

fn child<'t>(node: Node<'t>, kind: Kind) -> Option<Node<'t>> {
    node.children().find(|n| n.kind() == kind)
}

/// The two ends of the `low .. high` range in a child of `node`.
fn range<'t>(node: Node<'t>, kind: Kind) -> Option<(Node<'t>, Node<'t>)> {
    let mut ends = exprs(child(node, kind)?);
    Some((ends.next()?, ends.next()?))
}

impl<'t> File<'t> {
    pub fn new(tree: &'t Tree) -> Self {
        File(tree.root())
    }

    pub fn items(self) -> impl Iterator<Item = Item<'t>> {
        self.0.children().filter_map(|n| match n.kind() {
            Kind::Creature => Some(Item::Creature(Creature(n))),
            Kind::Trait => Some(Item::Trait(Creature(n))),
            Kind::Scatter => Some(Item::Scatter(Scatter(n))),
            _ => None,
        })
    }
}

impl<'t> Creature<'t> {
    pub fn name(self) -> Option<&'t str> {
        ident(self.0, 1)
    }

    /// The creature and traits after `:`, in source order.
    pub fn bases(self) -> impl Iterator<Item = &'t str> {
        let tokens = child(self.0, Kind::Bases)
            .into_iter()
            .flat_map(Node::tokens);
        tokens.filter(|t| t.kind() == Kind::Ident).map(Token::text)
    }

    fn section(self, kind: Kind) -> impl Iterator<Item = Node<'t>> {
        self.0
            .children()
            .filter(move |n| n.kind() == kind)
            .flat_map(Node::children)
    }

    pub fn params(self) -> impl Iterator<Item = Param<'t>> {
        self.section(Kind::ParamsSection).filter_map(Param::cast)
    }

    pub fn materials(self) -> impl Iterator<Item = Material<'t>> {
        self.section(Kind::MaterialsSection)
            .filter_map(Material::cast)
    }

    /// The primitives in `anatomy`, without its scatters.
    pub fn primitives(self) -> impl Iterator<Item = Primitive<'t>> {
        self.section(Kind::AnatomySection)
            .filter_map(Primitive::cast)
    }

    /// The scatters in `anatomy`.
    pub fn scatters(self) -> impl Iterator<Item = Scatter<'t>> {
        self.section(Kind::AnatomySection).filter_map(Scatter::cast)
    }

    pub fn reactions(self) -> impl Iterator<Item = Assignment<'t>> {
        self.section(Kind::ReactSection)
            .filter_map(Assignment::cast)
    }

    /// How large the real creature is, in `size`.
    pub fn size(self) -> impl Iterator<Item = Assignment<'t>> {
        self.section(Kind::SizeSection).filter_map(Assignment::cast)
    }

    /// The blocks in `sliders`.
    pub fn sliders(self) -> impl Iterator<Item = Slider<'t>> {
        self.section(Kind::SlidersSection).filter_map(Slider::cast)
    }
}

impl<'t> Slider<'t> {
    pub fn name(self) -> Option<&'t str> {
        ident(self.0, 0)
    }

    /// What it says about itself, such as its `value`, and what it does, such as
    /// `arm.radius *= 1.2`.
    pub fn lines(self) -> impl Iterator<Item = Assignment<'t>> {
        self.0.children().filter_map(Assignment::cast)
    }
}

impl<'t> Param<'t> {
    pub fn name(self) -> Option<&'t str> {
        ident(self.0, 0)
    }

    pub fn default(self) -> Option<Node<'t>> {
        exprs(self.0).next()
    }

    /// The slider limits in `[low .. high]`.
    pub fn bounds(self) -> Option<(Node<'t>, Node<'t>)> {
        range(self.0, Kind::Bounds)
    }

    /// The mutation range in `rand(low .. high)`.
    pub fn rand(self) -> Option<(Node<'t>, Node<'t>)> {
        range(self.0, Kind::Rand)
    }
}

impl<'t> Material<'t> {
    pub fn name(self) -> Option<&'t str> {
        ident(self.0, 0)
    }

    pub fn properties(self) -> impl Iterator<Item = Assignment<'t>> {
        self.0.children().filter_map(Assignment::cast)
    }
}

impl<'t> Primitive<'t> {
    /// The primitive's type, such as `spline`. Not checked against a list.
    pub fn kind(self) -> Option<&'t str> {
        ident(self.0, 0)
    }

    pub fn name(self) -> Option<&'t str> {
        ident(self.0, 1)
    }

    pub fn properties(self) -> impl Iterator<Item = Assignment<'t>> {
        self.0.children().filter_map(Assignment::cast)
    }
}

impl<'t> Scatter<'t> {
    pub fn name(self) -> Option<&'t str> {
        ident(self.0, 1)
    }

    /// The curve after `on`.
    pub fn host(self) -> Option<Node<'t>> {
        exprs(self.0).next()
    }

    pub fn properties(self) -> impl Iterator<Item = Assignment<'t>> {
        self.0.children().filter_map(Assignment::cast)
    }

    /// The entries of `params(t)`.
    pub fn params(self) -> impl Iterator<Item = Assignment<'t>> {
        let blocks = self
            .0
            .children()
            .filter(|n| n.kind() == Kind::ScatterParams);
        blocks.flat_map(Node::children).filter_map(Assignment::cast)
    }

    pub fn overrides(self) -> impl Iterator<Item = Override<'t>> {
        self.0.children().filter_map(Override::cast)
    }
}

impl<'t> Override<'t> {
    /// The position on the curve, after `t =`.
    pub fn position(self) -> Option<Node<'t>> {
        exprs(self.0).next()
    }

    /// The options in parentheses, such as `side: left`.
    pub fn options(self) -> Vec<Arg<'t>> {
        args(self.0)
    }

    pub fn adjustments(self) -> impl Iterator<Item = Assignment<'t>> {
        self.0.children().filter_map(Assignment::cast)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssignOp {
    Set,
    Add,
    Sub,
    Mul,
    Div,
}

fn assign_op(kind: Kind) -> Option<AssignOp> {
    match kind {
        Kind::Eq => Some(AssignOp::Set),
        Kind::PlusEq => Some(AssignOp::Add),
        Kind::MinusEq => Some(AssignOp::Sub),
        Kind::StarEq => Some(AssignOp::Mul),
        Kind::SlashEq => Some(AssignOp::Div),
        _ => None,
    }
}

impl<'t> Assignment<'t> {
    /// A plain name, or in `react` a path or call such as `layer("scar")`.
    pub fn target(self) -> Option<Node<'t>> {
        exprs(self.0).next()
    }

    pub(crate) fn op_token(self) -> Option<Token<'t>> {
        self.0.tokens().find(|t| assign_op(t.kind()).is_some())
    }

    pub fn op(self) -> Option<AssignOp> {
        assign_op(self.op_token()?.kind())
    }

    pub fn value(self) -> Option<Node<'t>> {
        exprs(self.0).nth(1)
    }
}

/// An argument to a call, or an option on an override.
#[derive(Debug, Clone, Copy)]
pub struct Arg<'t> {
    pub name: Option<&'t str>,
    pub value: Node<'t>,
}

fn args<'t>(node: Node<'t>) -> Vec<Arg<'t>> {
    let list = child(node, Kind::Args).into_iter().flat_map(Node::children);
    list.filter_map(|n| match n.kind() {
        Kind::NamedArg => Some(Arg {
            name: ident(n, 0),
            value: exprs(n).next()?,
        }),
        kind => kind.is_expr().then_some(Arg {
            name: None,
            value: n,
        }),
    })
    .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
}

/// One level of an expression. Call [`Node::expr`] on the parts to go deeper.
#[derive(Debug, Clone)]
pub enum Expr<'t> {
    /// A number as written, not converted: `42deg` is 42 with `degrees` set.
    Number {
        value: f64,
        degrees: bool,
    },
    /// `0xRRGGBB`
    Color(u32),
    Str(&'t str),
    Bool(bool),
    Name(&'t str),
    Field {
        base: Node<'t>,
        name: &'t str,
    },
    Index {
        base: Node<'t>,
        index: Node<'t>,
    },
    Call {
        callee: Node<'t>,
        args: Vec<Arg<'t>>,
    },
    Paren(Node<'t>),
    Tuple(Vec<Node<'t>>),
    List(Vec<Node<'t>>),
    Neg(Node<'t>),
    Binary {
        op: BinaryOp,
        lhs: Node<'t>,
        rhs: Node<'t>,
    },
}

impl<'t> Node<'t> {
    /// Reads this node as an expression. `None` if it is not one, or if a
    /// syntax error left it incomplete.
    pub fn expr(self) -> Option<Expr<'t>> {
        let mut parts = exprs(self);
        Some(match self.kind() {
            Kind::Literal => literal(self.tokens().next()?)?,
            Kind::Name => Expr::Name(ident(self, 0)?),
            Kind::Field => Expr::Field {
                base: parts.next()?,
                name: ident(self, 0)?,
            },
            Kind::Index => Expr::Index {
                base: parts.next()?,
                index: parts.next()?,
            },
            Kind::Call => Expr::Call {
                callee: parts.next()?,
                args: args(self),
            },
            Kind::Paren => Expr::Paren(parts.next()?),
            Kind::Tuple => Expr::Tuple(parts.collect()),
            Kind::List => Expr::List(parts.collect()),
            Kind::Unary => Expr::Neg(parts.next()?),
            Kind::Binary => {
                let op = self.tokens().find_map(|t| match t.kind() {
                    Kind::Plus => Some(BinaryOp::Add),
                    Kind::Minus => Some(BinaryOp::Sub),
                    Kind::Star => Some(BinaryOp::Mul),
                    Kind::Slash => Some(BinaryOp::Div),
                    _ => None,
                })?;
                Expr::Binary {
                    op,
                    lhs: parts.next()?,
                    rhs: parts.next()?,
                }
            }
            _ => return None,
        })
    }
}

fn literal(token: Token<'_>) -> Option<Expr<'_>> {
    let text = token.text();
    match token.kind() {
        Kind::Number => {
            let end = text
                .trim_end_matches(|c: char| c.is_ascii_alphabetic())
                .len();
            let (digits, unit) = text.split_at(end);
            let value: f64 = digits.parse().ok()?;
            // Lengths are in meters.
            let long = Unit::from_name(unit).map_or(1.0, Unit::meters);
            Some(Expr::Number {
                value: value * long,
                degrees: unit == "deg",
            })
        }
        Kind::Color => {
            let digits = &text[1..];
            let value = u32::from_str_radix(digits, 16).ok()?;
            // `#ABC` is short for `#AABBCC`.
            let spread = |v: u32| ((v & 0xF00) << 8 | (v & 0xF0) << 4 | v & 0xF) * 0x11;
            Some(Expr::Color(if digits.len() == 3 {
                spread(value)
            } else {
                value
            }))
        }
        Kind::Str => Some(Expr::Str(&text[1..text.len() - 1])),
        Kind::Ident => Some(Expr::Bool(text == "true")),
        _ => None,
    }
}
