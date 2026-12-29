//! FleshCarver's own colors.

/// One that lets some of what is behind it through, unless `strength` is 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub rgb: [u8; 3],
    pub strength: f32,
}

impl Color {
    const fn new(r: u8, g: u8, b: u8) -> Self {
        Self {
            rgb: [r, g, b],
            strength: 1.0,
        }
    }

    pub const fn faded(self, strength: f32) -> Self {
        Self { strength, ..self }
    }
}

impl crate::Anatomy {
    /// Stands for it where there is no room for its name.
    pub const fn color(self) -> Color {
        match self {
            Self::Rig => Color::new(0x6F, 0xB7, 0xE8),
            Self::Bones => Color::new(0xE6, 0xDC, 0xBC),
            Self::Guts => Color::new(0xA8, 0x6A, 0x86),
            Self::Muscles => Color::new(0xB3, 0x20, 0x2F),
            Self::Cartilage => Color::new(0x9F, 0xC3, 0xCC),
            Self::Fat => Color::new(0xE0, 0xB0, 0x4A),
            Self::Skin => Color::new(0xDC, 0x8D, 0x7C),
            Self::Hair => Color::new(0x8B, 0x64, 0x40),
            Self::Clothes => Color::new(0x7C, 0x86, 0xA0),
        }
    }
}

pub const PANEL: Color = Color::new(0x16, 0x19, 0x1F);
pub const RAISED: Color = Color::new(0x2A, 0x2F, 0x39);
pub const EDGE: Color = Color::new(0x3A, 0x40, 0x4C);
pub const OXBLOOD: Color = Color::new(0x7A, 0x23, 0x2D);
pub const BONE: Color = Color::new(0xF7, 0xF5, 0xF0);
pub const DIM: Color = Color::new(0xA9, 0xAD, 0xB6);
pub const ALARM: Color = Color::new(0xFF, 0x8A, 0x7A);
pub const WHITE: Color = Color::new(0xFF, 0xFF, 0xFF);

/// The directions of the gizmo: along the limb, around it, and out of it.
pub const ALONG: Color = Color::new(0x8F, 0xD1, 0x5A);
pub const AROUND: Color = Color::new(0x5A, 0xB4, 0xF0);
pub const OUT: Color = Color::new(0xF2, 0xC1, 0x4E);

/// The ring that turns a limb about itself.
pub const TWIST: Color = Color::new(0xD9, 0x8C, 0xE8);
/// The handles that bend it forward and back, and to the side.
pub const NOD: Color = Color::new(0xF0, 0x95, 0x5A);
pub const SWAY: Color = Color::new(0x5A, 0xD1, 0xC4);
/// Ways that it cannot go.
pub const STUCK: Color = Color::new(0x7C, 0x82, 0x8E);

/// What the brushes do, each next to its opposite, which is darker.
pub const SMOOTH: Color = Color::new(0x6B, 0xF2, 0xC4);
pub const MOVE: Color = Color::new(0xC9, 0xB8, 0xFF);
pub const TUG: Color = Color::new(0xB0, 0x98, 0xFF);
pub const WRING: Color = Color::new(0x5F, 0xE0, 0xE8);
pub const SWELL: Color = Color::new(0xEE, 0xC4, 0xFF);
pub const SHRINK: Color = Color::new(0xC8, 0x88, 0xEE);
pub const CLAY: Color = Color::new(0xFF, 0xE0, 0x7A);
pub const DIG: Color = Color::new(0xE0, 0xA0, 0x1E);
pub const INFLATE: Color = Color::new(0xFF, 0xBE, 0xE6);
pub const DEFLATE: Color = Color::new(0xF0, 0x72, 0xC0);
pub const CREASE: Color = Color::new(0xA6, 0xE9, 0xFF);
pub const RIDGE: Color = Color::new(0x3D, 0xB2, 0xE8);
pub const BONY: Color = Color::new(0xFF, 0xF8, 0xE4);
pub const BURY: Color = Color::new(0xC2, 0xB0, 0x90);
pub const KEEN: Color = Color::new(0xD8, 0xFF, 0x8C);
pub const BLUNT: Color = Color::new(0x93, 0xC8, 0x35);
pub const FLAT: Color = Color::new(0xE6, 0xE2, 0xFF);
pub const FILL: Color = Color::new(0xA0, 0x98, 0xD8);
pub const PINCH: Color = Color::new(0xFF, 0xC9, 0xB8);
pub const SPREAD: Color = Color::new(0xF0, 0x84, 0x64);
pub const FOLDS: Color = Color::new(0xFF, 0xB0, 0x6E);
pub const VEIN: Color = Color::new(0x9A, 0x9D, 0xFF);
pub const TRIM: Color = Color::new(0xFF, 0x9A, 0x9A);
pub const PAINT: Color = Color::new(0xB4, 0xCB, 0xFF);
pub const WIPE: Color = Color::new(0x7F, 0xA0, 0xFA);
