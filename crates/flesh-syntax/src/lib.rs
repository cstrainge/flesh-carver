//! Lossless parser for `.flesh` creature files.
//!
//! [`parse`] always returns a [`Tree`] that holds every byte of the input,
//! comments and spacing included, so [`Tree::text`] writes an unedited file
//! back exactly. Syntax errors are collected alongside it with a line and
//! column each. [`ast`] offers typed views over the tree, and [`edit`] changes a
//! file without disturbing the rest of it.
//!
//! This crate checks syntax only. It does not resolve names, evaluate
//! expressions or know which properties a primitive accepts. `GRAMMAR.md`
//! holds the grammar and the choices made where the specification is unclear.
//!
//! ```
//! use flesh_syntax::ast::{Expr, File, Item};
//!
//! let src = "creature imp {\n  params {\n    hunch = 0.6 [0 .. 1] // slouchy\n  }\n}\n";
//! let parsed = flesh_syntax::parse(src);
//! assert!(parsed.errors.is_empty());
//! assert_eq!(parsed.tree.text(), src);
//!
//! let Some(Item::Creature(imp)) = File::new(&parsed.tree).items().next() else { panic!() };
//! let hunch = imp.params().next().unwrap();
//! assert_eq!(hunch.name(), Some("hunch"));
//! assert!(matches!(hunch.default().unwrap().expr(), Some(Expr::Number { value: 0.6, .. })));
//! ```

pub mod ast;
pub mod edit;
mod error;
mod lexer;
mod parser;
mod tree;
mod unit;

pub use edit::{Edit, EditError, Num};
pub use error::{LineCol, ParseError};
pub use tree::{Element, Kind, Node, Token, Tree};
pub use unit::Unit;

/// The result of [`parse`]: a tree, and the errors found while building it.
#[derive(Debug)]
pub struct Parse {
    pub tree: Tree,
    /// Errors in source order. The file is valid when this is empty.
    pub errors: Vec<ParseError>,
}

/// Parses the text of a `.flesh` file.
pub fn parse(source: &str) -> Parse {
    parser::parse(source)
}
