//! What nobody has painted is clay. There is one base color, and every kind of thing has a shade
//! of its own of it, so that they can be told apart by how light they are.

use glam::{Vec2, Vec3, Vec3Swizzles};

/// The kinds of things that have a shade of the clay of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stuff {
    /// Bare skin and flesh. The base itself.
    Flesh,
    /// Claws, nails, horns and whatever else is solid.
    Claw,
    /// Where that runs into another color toward its tip.
    ClawTip,
    /// Plates that lie in the skin.
    Plate,
    /// Scales and the like, and the marks on them.
    Scale,
    Mark,
    Tooth,
    /// Gums, tongues and throats, and empty eye sockets.
    Mouth,
    /// Hair and feathers at the skin and at their tips.
    HairRoot,
    HairTip,
    /// An eyeball, and the part of it that is cut around the pupil.
    Eye,
    Iris,
    /// The raw rim around what breaks through the skin, and what it leaves on plates.
    Raw,
    Stain,
}

/// The shades of a clay, as light.
///
/// A part that nobody painted has the standard shade of its kind as its color, and
/// [`worn`](Self::worn) turns that into the shade of the clay that the artist works with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shades {
    all: [Vec3; Stuff::ALL.len()],
}

impl Stuff {
    pub const ALL: [Self; 14] = [
        Self::Flesh,
        Self::Claw,
        Self::ClawTip,
        Self::Plate,
        Self::Scale,
        Self::Mark,
        Self::Tooth,
        Self::Mouth,
        Self::HairRoot,
        Self::HairTip,
        Self::Eye,
        Self::Iris,
        Self::Raw,
        Self::Stain,
    ];

    /// What it looks like in the standard clay, as light.
    pub const fn standard(self) -> Vec3 {
        Shades::STANDARD.all[self as usize]
    }

    /// The same as a screen shows it.
    pub const fn shown(self) -> Vec3 {
        SHOWN[self as usize]
    }

    /// Whether a color is the one that nobody picked, give or take what writing it to a file
    /// does to it.
    pub fn is_unpainted(self, color: Vec3) -> bool {
        (shown(color) - self.shown()).abs().max_element() < 0.6 / 255.0
    }
}

/// The standard shades as a screen shows them.
const SHOWN: [Vec3; Stuff::ALL.len()] = [
    hex(0x4a151b),
    hex(0x280b0f),
    hex(0x5a2a2c),
    hex(0x6a403d),
    hex(0x5c322f),
    hex(0x2b1311),
    hex(0xa6706a),
    hex(0x5f1923),
    hex(0x1c0908),
    hex(0x66302a),
    hex(0x88534e),
    hex(0x75423e),
    hex(0x8e1d1d),
    hex(0x55241d),
];

/// A color as in a file, from 0 to 1 each.
const fn hex(color: u32) -> Vec3 {
    Vec3::new(
        (color >> 16 & 0xff) as f32 / 255.0,
        (color >> 8 & 0xff) as f32 / 255.0,
        (color & 0xff) as f32 / 255.0,
    )
}

impl Default for Shades {
    fn default() -> Self {
        Self::STANDARD
    }
}

impl Shades {
    /// Red clay.
    pub const STANDARD: Self = Self {
        // `SHOWN` as light. A test holds them together, because `powf` cannot be used here.
        all: [
            Vec3::new(0.0684782, 0.0074990, 0.0109601),
            Vec3::new(0.0212190, 0.0033465, 0.0047770),
            Vec3::new(0.1022417, 0.0231534, 0.0251869),
            Vec3::new(0.1441285, 0.0512695, 0.0466651),
            Vec3::new(0.1070231, 0.0318960, 0.0284260),
            Vec3::new(0.0241576, 0.0065121, 0.0056054),
            Vec3::new(0.3813260, 0.1620294, 0.1441285),
            Vec3::new(0.1144354, 0.0097212, 0.0168074),
            Vec3::new(0.0116122, 0.0027317, 0.0024282),
            Vec3::new(0.1328683, 0.0295568, 0.0231534),
            Vec3::new(0.2462013, 0.0865005, 0.0761854),
            Vec3::new(0.1778884, 0.0544803, 0.0481718),
            Vec3::new(0.2704978, 0.0122865, 0.0122865),
            Vec3::new(0.0908417, 0.0176420, 0.0122865),
        ],
    };

    /// Those of a clay of any color, given as light.
    ///
    /// Each differs from the base in lightness and hue as it does in red clay. There is little
    /// room above a light clay and below a dark one, so the steps are smaller there and larger on
    /// the other side.
    pub fn of(base: Vec3) -> Self {
        let base = base.clamp(Vec3::ZERO, Vec3::ONE);
        let red = Self::STANDARD.all[0];
        if Stuff::Flesh.is_unpainted(base) {
            return Self::STANDARD;
        }
        let (from, to) = (lab(red), lab(base));
        let strength = to.yz().length() / from.yz().length();
        let turn = to.yz().normalize_or(Vec2::X);
        let back = from.yz().normalize() * Vec2::new(1.0, -1.0);
        let turn = back.rotate(turn);
        let up = ((1.0 - to.x) / (1.0 - from.x)).max(0.35);
        let down = (to.x / from.x).min(2.0);
        let all = Self::STANDARD.all.map(|shade| {
            let shade = lab(shade);
            let step = shade.x - from.x;
            let lightness = to.x + step * if step > 0.0 { up } else { down };
            let hue = turn.rotate(shade.yz()) * strength;
            unlab(Vec3::new(lightness, hue.x, hue.y)).clamp(Vec3::ZERO, Vec3::ONE)
        });
        let mut shades = Self { all };
        shades.all[0] = base;
        shades
    }

    /// The color that all others go by.
    pub fn base(&self) -> &Vec3 {
        &self.all[0]
    }

    pub fn of_kind(&self, stuff: Stuff) -> Vec3 {
        self.all[stuff as usize]
    }

    /// What a part of some kind looks like that has this color, both as light.
    pub fn worn(&self, stuff: Stuff, color: Vec3) -> Vec3 {
        if self.all == Self::STANDARD.all || !stuff.is_unpainted(color) {
            return color;
        }
        self.of_kind(stuff)
    }

    /// The other way around: a color that is the shade of some kind stands for no paint.
    pub fn bare(&self, stuff: Stuff, color: Vec3) -> Vec3 {
        let is_own = (shown(color) - shown(self.of_kind(stuff)))
            .abs()
            .max_element()
            < 0.6 / 255.0;
        if is_own { stuff.standard() } else { color }
    }
}

/// The light that a color on a screen stands for.
pub fn light(shown: Vec3) -> Vec3 {
    shown.map(|shown| match shown {
        dark if dark <= 0.04045 => dark / 12.92,
        light => ((light + 0.055) / 1.055).powf(2.4),
    })
}

/// The other way around.
pub fn shown(light: Vec3) -> Vec3 {
    light.map(|light| match light {
        dark if dark <= 0.003_130_8 => dark.max(0.0) * 12.92,
        light => 1.055 * light.powf(1.0 / 2.4) - 0.055,
    })
}

/// OKLab: how light a color looks, and then its hue and how strong that is.
fn lab(light: Vec3) -> Vec3 {
    let cones = Vec3::new(
        light.dot(Vec3::new(0.412_221_46, 0.536_332_55, 0.051_445_995)),
        light.dot(Vec3::new(0.211_903_5, 0.680_699_5, 0.107_396_96)),
        light.dot(Vec3::new(0.088_302_46, 0.281_718_85, 0.629_978_7)),
    );
    let cones = cones.map(f32::cbrt);
    Vec3::new(
        cones.dot(Vec3::new(0.210_454_26, 0.793_617_8, -0.004_072_047)),
        cones.dot(Vec3::new(1.977_998_5, -2.428_592_2, 0.450_593_7)),
        cones.dot(Vec3::new(0.025_904_037, 0.782_771_77, -0.808_675_77)),
    )
}

fn unlab(lab: Vec3) -> Vec3 {
    let cones = Vec3::new(
        lab.dot(Vec3::new(1.0, 0.396_337_78, 0.215_803_76)),
        lab.dot(Vec3::new(1.0, -0.105_561_346, -0.063_854_17)),
        lab.dot(Vec3::new(1.0, -0.089_484_18, -1.291_485_5)),
    );
    let cones = cones * cones * cones;
    Vec3::new(
        cones.dot(Vec3::new(4.076_741_7, -3.307_711_6, 0.230_969_94)),
        cones.dot(Vec3::new(-1.268_438, 2.609_757_4, -0.341_319_4)),
        cones.dot(Vec3::new(-0.004_196_086_3, -0.703_418_6, 1.707_614_7)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_standard_shades_are_what_a_screen_shows() {
        for stuff in Stuff::ALL {
            let off = light(stuff.shown()).distance(stuff.standard());
            assert!(off < 1e-5, "{stuff:?} is off by {off}");
            assert!(stuff.is_unpainted(stuff.standard()));
        }
    }

    #[test]
    fn a_part_wears_the_clay_until_it_is_painted() {
        let gray = Shades::of(Vec3::splat(0.2));
        let paint = Vec3::new(0.1, 0.5, 0.2);
        for stuff in Stuff::ALL {
            assert_eq!(gray.worn(stuff, paint), paint);
            assert_eq!(gray.bare(stuff, paint), paint);
            let clay = gray.worn(stuff, stuff.standard());
            assert_eq!(clay, gray.of_kind(stuff));
            assert_eq!(gray.bare(stuff, clay), stuff.standard());
            // Gray stays gray.
            assert!(
                clay.max_element() - clay.min_element() < 0.01,
                "{stuff:?}: {clay}"
            );
        }
        let red = Shades::of(Stuff::Flesh.standard());
        assert_eq!(red, Shades::STANDARD);
    }

    #[test]
    fn shades_can_be_told_apart_on_any_clay() {
        use Stuff::*;
        let grays = [0.004, 0.03, 0.1, 0.2, 0.4, 0.6].map(Vec3::splat);
        let others = [[0.02, 0.1, 0.03], [0.05, 0.08, 0.3], [0.5, 0.3, 0.12]].map(Vec3::from);
        for base in grays.into_iter().chain(others) {
            let shades = Shades::of(base);
            let order = [Claw, Flesh, Scale, Eye, Tooth];
            let lightness = order.map(|stuff| lab(shades.of_kind(stuff)).x);
            for (i, pair) in lightness.windows(2).enumerate() {
                let step = pair[1] - pair[0];
                assert!(step > 0.025, "{:?} on {base} is {step}", order[i + 1]);
            }
        }
    }
}
