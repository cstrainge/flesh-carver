//! The syntax tree. Nodes live in one arena and refer to each other by index,
//! so walking or dropping a very long expression cannot overflow the stack.

use crate::{error::LineCol, lexer::is_number};
use std::{ops::Range, sync::Arc};

/// What a token or node is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    // Trivia
    Space,
    Newline,
    Comment,

    // Tokens
    Ident,
    Number,
    Color,
    Str,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    LParen,
    RParen,
    Comma,
    Colon,
    Dot,
    DotDot,
    Eq,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    Plus,
    Minus,
    Star,
    Slash,
    /// Text the lexer rejected. An error is always reported with it.
    Invalid,
    /// End of the file. Never stored in a tree.
    Eof,

    // Structure
    File,
    Creature,
    Trait,
    Bases,
    ParamsSection,
    Param,
    Bounds,
    Rand,
    MaterialsSection,
    Material,
    AnatomySection,
    Primitive,
    ReactSection,
    SlidersSection,
    SizeSection,
    Slider,
    Assignment,
    Scatter,
    ScatterParams,
    Override,
    /// Text skipped while recovering from a syntax error.
    Error,

    // Expressions
    Literal,
    Name,
    Field,
    Index,
    Call,
    Args,
    NamedArg,
    Paren,
    Tuple,
    List,
    Unary,
    Binary,
}

impl Kind {
    /// Spacing, line breaks and comments.
    pub fn is_trivia(self) -> bool {
        matches!(self, Kind::Space | Kind::Newline | Kind::Comment)
    }

    pub fn is_expr(self) -> bool {
        use Kind::*;
        matches!(
            self,
            Literal | Name | Field | Index | Call | Paren | Tuple | List | Unary | Binary
        )
    }
}

#[derive(Debug, Clone)]
pub(crate) struct TokenData {
    pub kind: Kind,
    pub span: Range<usize>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Child {
    Node(usize),
    Token(usize),
}

#[derive(Debug, Clone)]
struct NodeData {
    kind: Kind,
    children: Vec<Child>,
}

/// A parsed file: its text, and the nodes and tokens that cover it.
#[derive(Debug, Clone)]
pub struct Tree {
    source: String,
    tokens: Vec<TokenData>,
    /// Shared with the files that differ from it only by numbers.
    nodes: Arc<Vec<NodeData>>,
    root: usize,
    /// Whether there was no error in it.
    is_sound: bool,
}

impl Tree {
    /// The same file with other numbers in place of some. They are given in order, by where the
    /// text is that they replace, which can have a minus in front. That takes no parsing.
    ///
    /// Returns `None` if anything else than numbers would change, so that it has to be parsed.
    pub(crate) fn with_numbers(&self, numbers: &[(Range<usize>, &str)]) -> Option<Tree> {
        if !self.is_sound {
            return None;
        }
        let mut changed = Vec::with_capacity(numbers.len());
        for (span, text) in numbers {
            let mut at = self
                .tokens
                .binary_search_by_key(&span.start, |token| token.span.start)
                .ok()?;
            let (mut start, mut text) = (span.start, *text);
            if self.tokens[at].kind == Kind::Minus {
                text = text.strip_prefix('-')?;
                start = self.tokens[at].span.end;
                at += 1;
            }
            let token = self.tokens.get(at)?;
            if token.kind != Kind::Number || token.span != (start..span.end) || !is_number(text) {
                return None;
            }
            changed.push((at, text));
        }

        let mut source = String::with_capacity(self.source.len() + 8 * numbers.len());
        let mut tokens = Vec::with_capacity(self.tokens.len());
        let mut changed = changed.into_iter().peekable();
        for (i, token) in self.tokens.iter().enumerate() {
            let start = source.len();
            source.push_str(match changed.next_if(|(at, _)| *at == i) {
                Some((_, text)) => text,
                None => &self.source[token.span.clone()],
            });
            tokens.push(TokenData {
                kind: token.kind,
                span: start..source.len(),
            });
        }
        Some(Tree {
            source,
            tokens,
            nodes: self.nodes.clone(),
            root: self.root,
            is_sound: true,
        })
    }

    pub fn root(&self) -> Node<'_> {
        Node {
            tree: self,
            id: self.root,
        }
    }

    pub(crate) fn source(&self) -> &str {
        &self.source
    }

    /// Writes the file back out.
    pub fn text(&self) -> String {
        self.root().text()
    }
}

/// A token in a [`Tree`].
#[derive(Debug, Clone, Copy)]
pub struct Token<'t> {
    tree: &'t Tree,
    id: usize,
}

impl<'t> Token<'t> {
    pub fn kind(self) -> Kind {
        self.tree.tokens[self.id].kind
    }

    /// Byte range in the source.
    pub fn span(self) -> Range<usize> {
        self.tree.tokens[self.id].span.clone()
    }

    pub fn text(self) -> &'t str {
        &self.tree.source[self.span()]
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Element<'t> {
    Node(Node<'t>),
    Token(Token<'t>),
}

/// A node in a [`Tree`].
#[derive(Clone, Copy)]
pub struct Node<'t> {
    tree: &'t Tree,
    id: usize,
}

/// Nodes are equal when they are the same node of the same tree.
impl PartialEq for Node<'_> {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.tree, other.tree) && self.id == other.id
    }
}

impl Eq for Node<'_> {}

impl std::fmt::Debug for Node<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}({:?})", self.kind(), self.text())
    }
}

impl<'t> Node<'t> {
    pub fn kind(self) -> Kind {
        self.tree.nodes[self.id].kind
    }

    /// Whether this is `outer` or a part of it.
    pub fn is_within(self, outer: Node<'_>) -> bool {
        let (own, span) = (self.span(), outer.span());
        std::ptr::eq(self.tree, outer.tree) && span.start <= own.start && own.end <= span.end
    }

    pub(crate) fn tree(self) -> &'t Tree {
        self.tree
    }

    /// The node this one sits in. Takes time in proportion to the file's size.
    pub fn parent(self) -> Option<Node<'t>> {
        // A node is stored after everything inside it.
        let holds = |id: &usize| {
            let children = &self.tree.nodes[*id].children;
            children
                .iter()
                .any(|c| matches!(c, Child::Node(child) if *child == self.id))
        };
        let id = (self.id + 1..self.tree.nodes.len()).find(holds)?;
        Some(Node {
            tree: self.tree,
            id,
        })
    }

    /// Everything directly inside this node, trivia included.
    pub fn elements(self) -> impl Iterator<Item = Element<'t>> {
        let tree = self.tree;
        tree.nodes[self.id]
            .children
            .iter()
            .map(move |child| match *child {
                Child::Node(id) => Element::Node(Node { tree, id }),
                Child::Token(id) => Element::Token(Token { tree, id }),
            })
    }

    pub fn children(self) -> impl Iterator<Item = Node<'t>> {
        self.elements().filter_map(|e| match e {
            Element::Node(n) => Some(n),
            Element::Token(_) => None,
        })
    }

    /// Tokens directly inside this node, trivia excluded.
    pub fn tokens(self) -> impl Iterator<Item = Token<'t>> {
        self.elements().filter_map(|e| match e {
            Element::Token(t) if !t.kind().is_trivia() => Some(t),
            _ => None,
        })
    }

    /// Every token under this node in source order, trivia included.
    pub fn all_tokens(self) -> impl Iterator<Item = Token<'t>> {
        let tree = self.tree;
        let mut stack = vec![Child::Node(self.id)];
        std::iter::from_fn(move || {
            loop {
                match stack.pop()? {
                    Child::Token(id) => return Some(Token { tree, id }),
                    Child::Node(id) => stack.extend(tree.nodes[id].children.iter().rev()),
                }
            }
        })
    }

    /// Byte range in the source.
    pub fn span(self) -> Range<usize> {
        let mut tokens = self.all_tokens();
        let Some(first) = tokens.next() else {
            return 0..0;
        };
        let end = tokens.last().unwrap_or(first).span().end;
        first.span().start..end
    }

    /// Line and column where this node starts.
    pub fn position(self) -> LineCol {
        LineCol::of(&self.tree.source, self.span().start)
    }

    pub fn text(self) -> String {
        self.all_tokens().map(Token::text).collect()
    }
}

/// Builds a tree from a stream of start, token and finish calls.
#[derive(Default)]
pub(crate) struct Builder {
    nodes: Vec<NodeData>,
    /// Kind and first child of each open node.
    open: Vec<(Kind, usize)>,
    /// Children not yet claimed by a finished node.
    pending: Vec<Child>,
}

/// A place where a node can later be started, wrapping what came after it.
#[derive(Clone, Copy)]
pub(crate) struct Checkpoint(usize);

impl Builder {
    pub fn token(&mut self, id: usize) {
        self.pending.push(Child::Token(id));
    }

    pub fn checkpoint(&self) -> Checkpoint {
        Checkpoint(self.pending.len())
    }

    pub fn start_at(&mut self, at: Checkpoint, kind: Kind) {
        self.open.push((kind, at.0));
    }

    pub fn finish(&mut self) {
        let (kind, first) = self.open.pop().expect("finish without start");
        let children = self.pending.split_off(first);
        self.nodes.push(NodeData { kind, children });
        self.pending.push(Child::Node(self.nodes.len() - 1));
    }

    pub fn open_nodes(&self) -> usize {
        self.open.len()
    }

    pub fn build(self, source: String, tokens: Vec<TokenData>, is_sound: bool) -> Tree {
        debug_assert!(self.open.is_empty() && self.pending.len() == 1);
        let root = self.nodes.len() - 1;
        Tree {
            source,
            tokens,
            nodes: Arc::new(self.nodes),
            root,
            is_sound,
        }
    }
}
