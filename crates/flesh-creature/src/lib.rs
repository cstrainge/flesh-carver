//! Turns `.flesh` files into armatures the kernel can flesh out.
//!
//! 1. A [`Library`] holds parsed files and finds the bases they name.
//! 2. [`Library::creature`] layers a creature over its bases and traits.
//! 3. [`Creature::build`] works out every slider and formula, applies the
//!    `react` section, and grows the result into an armature.
//!
//! A [`Document`] is a creature that is open for editing. It turns a dragged
//! joint into an edit to the file, with undo. Its [`Carving`], the scars and the
//! pose, goes in a block of its own at the end of the same file.
//!
//! Loading is forgiving. Anything that makes no sense, or that FleshCarver
//! cannot draw yet, is left out and explained in a [`Notice`], and the rest of
//! the creature still appears. Only limbs, `spline`s and `bone`s, are drawn so far.
//!
//! ```
//! use flesh_creature::Library;
//!
//! let mut library = Library::default();
//! library.add("imp.flesh", "
//!     creature imp : trait_skinny {
//!         params { size = 1 [0.5 .. 2] }
//!         anatomy { spline spine {
//!             points = [(0, 0, 0), (0, size, 0)]
//!             radius = 0.2
//!         } }
//!     }
//!     trait trait_skinny { anatomy { spline spine { radius *= 0.5 } } }
//! ").unwrap();
//!
//! let mut imp = library.creature("imp").unwrap();
//! imp.set_slider("size", 2.0);
//! let body = imp.build();
//! assert!(body.notices.is_empty());
//! let field = body.armature.unwrap().compile().unwrap();
//! ```

mod body;
mod carving;
mod document;
mod graft;
mod layers;
mod library;
pub mod pieces;
mod reshape;
mod value;

pub use body::{BULGE_AT, Body, Handle};
pub use carving::{Carving, MaskLabel};
pub use document::{
    COPIED, Called, Clay, Cleave, Cleft, Copied, Document, Draft, Fan, FanNames, FanSide, FanSkin,
    Given, Graft, Grafted, LimbCopy, New, NewPart, Ray, Refill, Renumbered, SaveError, Shape,
    Shaped, Shoot, Slide, TOUCHES, Twin, Work, alike, alike_with, lone,
};
pub use flesh_syntax::Unit;
pub use graft::{Fit, Piece, arc};
pub use layers::{Creature, EditLayer, Slider, SliderSetting};
pub use library::{Library, LoadError};
pub use reshape::Mismatch;

use flesh_syntax::{LineCol, Node};
use std::fmt;

/// Something in a file that was left out of the creature, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub file: String,
    pub position: LineCol,
    pub message: String,
}

/// Formats as `file:line:column: message`.
impl fmt::Display for Notice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: {}", self.file, self.position, self.message)
    }
}

/// A piece of syntax and the file it came from.
#[derive(Debug, Clone, Copy)]
struct Source<'a> {
    file: &'a str,
    node: Node<'a>,
}

impl<'a> Source<'a> {
    fn with(self, node: Node<'a>) -> Self {
        Source { node, ..self }
    }

    fn notice(self, message: impl Into<String>) -> Notice {
        Notice {
            file: self.file.to_owned(),
            position: self.node.position(),
            message: message.into(),
        }
    }
}
