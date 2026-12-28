//! What the hand does with the mouse and the keys, in words of our own.
//!
//! The app understands only these. Whatever opens the window translates into them, so that
//! another toolkit can take its place without the app noticing.

/// A place in the window, in its pixels, from the top left.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

/// The part of the window that the creature is drawn in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sheet {
    /// Width and height in pixels.
    pub size: [u32; 2],
    /// How many pixels a point has.
    pub scale: f64,
}

impl Default for Sheet {
    fn default() -> Self {
        Self {
            size: [1; 2],
            scale: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

/// A pen that touches the tablet or the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pen {
    /// How hard it presses, from 0 to 1. `None` if it cannot tell.
    pub pressure: Option<f32>,
    /// Whether that is its other end.
    pub is_eraser: bool,
}

/// The keys that are held down along with others.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    /// Cmd on a Mac, and the Windows key.
    pub logo: bool,
}

impl Modifiers {
    pub fn shift_key(self) -> bool {
        self.shift
    }

    pub fn control_key(self) -> bool {
        self.control
    }

    pub fn alt_key(self) -> bool {
        self.alt
    }

    pub fn super_key(self) -> bool {
        self.logo
    }
}

/// A key that means something to the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key<Text = String> {
    /// What it types, with Shift taken into account.
    Character(Text),
    Enter,
    Escape,
    Space,
    Delete,
    Backspace,
}

impl Key {
    pub fn as_ref(&self) -> Key<&str> {
        match self {
            Self::Character(text) => Key::Character(text),
            Self::Enter => Key::Enter,
            Self::Escape => Key::Escape,
            Self::Space => Key::Space,
            Self::Delete => Key::Delete,
            Self::Backspace => Key::Backspace,
        }
    }
}

/// The shape of the pointer, which says what a press would do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CursorIcon {
    #[default]
    Default,
    /// Something would be made here.
    Copy,
    /// Something would be tied to this.
    Alias,
    Crosshair,
    Grab,
    Grabbing,
    Move,
    NotAllowed,
    PointingHand,
    ResizeHorizontal,
    ResizeVertical,
    ResizeNwSe,
}
