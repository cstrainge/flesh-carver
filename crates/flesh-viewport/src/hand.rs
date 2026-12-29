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

/// The way from one place of the pointer to the next, as a hand would draw it: it sets off
/// the way it was going before, so that a fast stroke has no corners.
#[derive(Clone, Copy, Debug)]
pub struct Bend {
    from: Point,
    way: [f64; 2],
    /// How fast it sets off.
    start: [f64; 2],
}

impl Bend {
    /// `heading` is the way that it was going, which is that of the last bend at its end.
    pub fn new(heading: Option<[f64; 2]>, from: Point, to: Point) -> Self {
        let way = [to.x - from.x, to.y - from.y];
        let long = way[0].hypot(way[1]);
        let start = heading.map_or(way, |[x, y]| {
            let turned = (x * way[0] + y * way[1]) / (x.hypot(y) * long).max(1e-9);
            // Going back is meant to be a corner, so the sharper it turns the less it swings.
            let swing = (0.5 + 0.5 * turned).clamp(0.0, 1.0);
            let scale = swing * long / x.hypot(y).max(1e-9);
            let rest = 1.0 - swing;
            [x * scale + way[0] * rest, y * scale + way[1] * rest]
        });
        Self { from, way, start }
    }

    /// A part of the way along.
    pub fn at(&self, t: f64) -> Point {
        // Hermite's curve, which arrives straight from where it came.
        let whole = t * t * (3.0 - 2.0 * t);
        let set_off = t * (1.0 - t) * (1.0 - t);
        let arrive = t * t * (t - 1.0);
        let on = |i: usize| (whole + arrive) * self.way[i] + set_off * self.start[i];
        Point::new(self.from.x + on(0), self.from.y + on(1))
    }

    /// Where it is going at its end.
    pub fn heading(&self) -> [f64; 2] {
        self.way
    }
}

/// The part of the window that the creature is drawn in.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

/// A pen that touches the tablet or the screen.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Pen {
    /// How hard it presses, from 0 to 1. `None` if it cannot tell.
    pub pressure: Option<f32>,
    /// Whether that is its other end.
    pub is_eraser: bool,
}

/// The keys that are held down along with others.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Modifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    /// Cmd on a Mac, and the Windows key.
    pub logo: bool,
}

impl Modifiers {
    /// These and the others.
    #[must_use]
    pub fn with(self, other: Self) -> Self {
        Self {
            shift: self.shift || other.shift,
            control: self.control || other.control,
            alt: self.alt || other.alt,
            logo: self.logo || other.logo,
        }
    }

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
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Key<Text = String> {
    /// What it types, with Shift taken into account.
    Character(Text),
    Enter,
    Escape,
    Space,
    Delete,
    Backspace,
    PageUp,
    PageDown,
    F1,
    /// Any other that types nothing, in small letters, such as "f5" or "home".
    Other(Text),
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
            Self::PageUp => Key::PageUp,
            Self::PageDown => Key::PageDown,
            Self::F1 => Key::F1,
            Self::Other(name) => Key::Other(name),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fast_circle_has_no_corners() {
        // Few places on a circle, as from a fast hand, and the path through them.
        let place = |i: usize| {
            let (sin, cos) = (i as f64 / 12.0 * std::f64::consts::TAU).sin_cos();
            Point::new(100.0 * cos, 100.0 * sin)
        };
        let mut heading = None;
        let mut path = Vec::new();
        for i in 0..12 {
            let bend = Bend::new(heading, place(i), place(i + 1));
            path.extend((1..=20).map(|k| bend.at(f64::from(k) / 20.0)));
            heading = Some(bend.heading());
        }
        let ways = path
            .windows(2)
            .map(|p| (p[1].y - p[0].y).atan2(p[1].x - p[0].x));
        let ways: Vec<f64> = ways.collect();
        let turns = ways.windows(2).map(|way| {
            let turn = (way[1] - way[0]).abs();
            turn.min(std::f64::consts::TAU - turn)
        });
        // Straight lines would turn by 0.52 all at once.
        let sharpest = turns.fold(0.0, f64::max);
        assert!(sharpest < 0.2, "{sharpest}");
        // And it goes no farther out than a hand would.
        let far = path.iter().map(|p| p.x.hypot(p.y)).fold(0.0, f64::max);
        assert!(far < 110.0, "{far}");
    }

    #[test]
    fn it_gets_to_every_place_and_goes_straight_back() {
        let [a, b] = [Point::new(3.0, 4.0), Point::new(13.0, 4.0)];
        let there = Bend::new(None, a, b);
        assert_eq!([there.at(0.0), there.at(1.0)], [a, b]);
        assert_eq!(there.at(0.5), Point::new(8.0, 4.0));
        let back = Bend::new(Some(there.heading()), b, a);
        assert!((0..=10).all(|i| back.at(f64::from(i) / 10.0).x <= 13.0));
    }
}
