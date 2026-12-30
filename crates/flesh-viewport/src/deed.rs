//! What a brush does, its opposite, and what both are called and look like.

use flesh_kernel::Brush;

use crate::{
    Brushes,
    colors::{self, Color},
};

/// What a brush is about to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Deed {
    pub brush: Brush,
    /// Whether it does the opposite: digs instead of adding.
    pub is_other: bool,
}

/// How it is offered.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub label: &'static str,
    pub more: &'static str,
    pub color: Color,
}

impl Deed {
    /// All that there are for sculpting, each next to its opposite. Smooth comes first,
    /// because it is needed after every other.
    pub const ROWS: [[Self; 2]; 10] = [
        [Self::plain(Brush::Smooth), Self::plain(Brush::Move)],
        [Self::plain(Brush::Tug), Self::plain(Brush::Twist)],
        Self::pair(Brush::Swell),
        Self::pair(Brush::Clay),
        Self::pair(Brush::Inflate),
        Self::pair(Brush::Flat),
        Self::pair(Brush::Crease),
        Self::pair(Brush::Pinch),
        Self::pair(Brush::Bone),
        Self::pair(Brush::Edge),
    ];
    pub const LAST: [Self; 2] = [Self::plain(Brush::Folds), Self::plain(Brush::Trim)];

    /// `digs` counts only for a brush that has an opposite.
    pub fn new(brush: Brush, digs: bool) -> Self {
        let has_other = !matches!(
            brush,
            Brush::Smooth | Brush::Move | Brush::Tug | Brush::Twist | Brush::Folds | Brush::Trim
        );
        Self {
            brush,
            is_other: digs && has_other,
        }
    }

    pub fn in_hand(brushes: Brushes) -> Self {
        Self::new(brushes.picked, brushes.strength() < 0.0)
    }

    /// What Alt makes of it, if it has an opposite.
    pub fn other(self) -> Option<Self> {
        let other = Self::new(self.brush, !self.is_other);
        (other != self).then_some(other)
    }

    /// Strokes of one brush can be done with another if this is the same for both.
    pub fn kind(brush: Brush) -> u8 {
        match brush {
            Brush::Move | Brush::Tug => 1,
            Brush::Trim => 2,
            Brush::Twist => 3,
            Brush::Swell => 4,
            Brush::Own => 5,
            _ => 0,
        }
    }

    const fn plain(brush: Brush) -> Self {
        Self {
            brush,
            is_other: false,
        }
    }

    const fn pair(brush: Brush) -> [Self; 2] {
        let other = Self {
            brush,
            is_other: true,
        };
        [Self::plain(brush), other]
    }

    /// The strength for the brush, which is below zero for the opposite.
    pub fn signed(self, strength: f32) -> f32 {
        if self.is_other {
            // At nothing it would forget which way it goes.
            -strength.abs().max(0.01)
        } else {
            strength.abs()
        }
    }

    pub fn look(self) -> Look {
        let [plain, other] = match self.brush {
            Brush::Clay => [
                ("Clay", "Builds up in flat strips", colors::CLAY),
                ("Dig", "Takes clay away in flat strips", colors::DIG),
            ],
            Brush::Inflate => [
                ("Inflate", "Swells the flesh straight out", colors::INFLATE),
                ("Deflate", "Sinks the flesh straight in", colors::DEFLATE),
            ],
            Brush::Flat => [
                ("Flatten", "Planes off what stands out", colors::FLAT),
                (
                    "Fill",
                    "Fills up hollows until they are level",
                    colors::FILL,
                ),
            ],
            Brush::Pinch => [
                (
                    "Pinch",
                    "Draws skin together, so folds and rims get sharper",
                    colors::PINCH,
                ),
                (
                    "Spread",
                    "Pushes skin apart, so folds and rims get wider",
                    colors::SPREAD,
                ),
            ],
            Brush::Crease => [
                ("Crease", "Cuts a sharp line", colors::CREASE),
                ("Ridge", "Raises a sharp line", colors::RIDGE),
            ],
            Brush::Bone => {
                let more = "Brings out the bones: elbows, knuckles, a spine";
                [
                    ("Bone", more, colors::BONY),
                    ("Bury", "Hides the bones in flesh", colors::BURY),
                ]
            }
            Brush::Edge => [
                ("Edge", "Sharpens a rim into a blade", colors::KEEN),
                ("Blunt", "Cuts a rim flat", colors::BLUNT),
            ],
            Brush::Vein => [
                ("Vein", "Raises a cord under the skin", colors::VEIN),
                ("Crack", "Sinks a groove in the skin", colors::DIG),
            ],
            Brush::Paint => [
                ("Paint", "Paints the mask", colors::PAINT),
                ("Wipe", "Wipes the mask off", colors::WIPE),
            ],
            Brush::Scar => [
                ("Scar", "Heals into a scar", colors::BONE),
                ("Gash", "Leaves a fresh wound", colors::ALARM),
            ],
            Brush::Own => [("Brush", "Does what its plugin says", colors::CLAY); 2],
            Brush::Hair => [("Hair", "Pulls hair out of the skin", colors::BONE); 2],
            Brush::Feathers => {
                [(
                    "Feathers",
                    "Pulls a row of feathers out of a limb",
                    colors::BONE,
                ); 2]
            }
            Brush::Smooth => {
                let more = "Irons out lumps and creases, in the body too";
                [("Smooth", more, colors::SMOOTH); 2]
            }
            Brush::Move => [("Move", "Grabs a lump and pulls it along", colors::MOVE); 2],
            Brush::Tug => {
                let more = "Pulls flesh along: it gets thin or bulges, and slides over bone";
                [("Tug", more, colors::TUG); 2]
            }
            Brush::Twist => {
                let more = "Turns flesh like a knob: drag right or left";
                [("Twist", more, colors::WRING); 2]
            }
            Brush::Swell => [
                ("Swell", "Drag to swell a whole lump", colors::SWELL),
                ("Shrink", "Drag to shrink a whole lump", colors::SHRINK),
            ],
            Brush::Trim => {
                let more = "Slices off what is past a line you draw";
                [("Trim", more, colors::TRIM); 2]
            }
            Brush::Folds => {
                let more = "Wrinkles the skin, most of all at the joints";
                [("Folds", more, colors::FOLDS); 2]
            }
        };
        let (label, more, color) = if self.is_other { other } else { plain };
        Look { label, more, color }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn light(color: [u8; 3]) -> f32 {
        let [r, g, b] = color.map(|c| {
            let c = f32::from(c) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    #[test]
    fn every_brush_has_a_color_that_shows() {
        let mut looks: Vec<_> = Deed::ROWS.into_iter().flatten().map(Deed::look).collect();
        looks.extend(Deed::LAST.map(Deed::look));
        looks.extend([false, true].map(|digs| Deed::new(Brush::Paint, digs).look()));
        // Flesh in the light of the scene and in its shade, and the dark around it.
        let behind = [[0x8A, 0x30, 0x3A], [0x3A, 0x12, 0x18], [0x20, 0x25, 0x2C]];
        for (i, look) in looks.iter().enumerate() {
            for color in behind {
                let [a, b] = [light(look.color.rgb), light(color)];
                let contrast = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                assert!(contrast > 3.0, "{}: {contrast}", look.label);
            }
            for other in &looks[..i] {
                assert_ne!(look.color, other.color, "{} {}", look.label, other.label);
                assert_ne!(look.label, other.label);
            }
        }
        // Those who see no hue can still tell a brush from its opposite.
        for [plain, other] in Deed::ROWS {
            if plain.brush == other.brush {
                let [a, b] = [plain, other].map(|deed| light(deed.look().color.rgb));
                assert!((a + 0.05) / (b + 0.05) > 1.4, "{:?}", plain.brush);
            }
        }
    }
}
