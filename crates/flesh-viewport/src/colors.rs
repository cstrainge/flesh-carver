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
