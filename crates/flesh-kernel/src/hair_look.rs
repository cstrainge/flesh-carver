use glam::Vec3;

use crate::{Shades, Stuff};

/// How the hairs in a [lock](crate::Scar::lock) lie, and their colors. All numbers go from 0
/// to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HairLook {
    /// How far waves lead to the side. The strongest ones turn like a corkscrew.
    pub wave: f32,
    /// How many of them there are.
    pub tight: f32,
    /// How much the hairs gather in points.
    pub clump: f32,
    /// How crooked each hair is on its own.
    pub frizz: f32,
    /// How many hairs stand out from the rest.
    pub stray: f32,
    /// How much it is fur: thin dull hairs side by side, which don't meet at the tip.
    pub fur: f32,
    /// Linear colors at the skin and at the tips.
    pub root: Vec3,
    pub tip: Vec3,
}

impl Default for HairLook {
    fn default() -> Self {
        Self {
            wave: 0.0,
            tight: 0.4,
            clump: 0.0,
            frizz: 0.0,
            stray: 0.0,
            fur: 0.0,
            root: Stuff::HairRoot.standard(),
            tip: Stuff::HairTip.standard(),
        }
    }
}

impl HairLook {
    /// The same in some clay, where nobody colored it.
    pub fn in_clay(self, clay: &Shades) -> Self {
        Self {
            root: clay.worn(Stuff::HairRoot, self.root),
            tip: clay.worn(Stuff::HairTip, self.tip),
            ..self
        }
    }

    /// The same with numbers that make sense.
    pub fn tamed(self) -> Self {
        let part = |x: f32| {
            if x.is_finite() {
                x.clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        let color = |c: Vec3| Vec3::from(c.to_array().map(part));
        Self {
            wave: part(self.wave),
            tight: part(self.tight),
            clump: part(self.clump),
            frizz: part(self.frizz),
            stray: part(self.stray),
            fur: part(self.fur),
            root: color(self.root),
            tip: color(self.tip),
        }
    }
}
