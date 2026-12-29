//! How the color of a paint layer mixes with what is below it.
//!
//! The formulas are from TextureCraft, see `THIRD-PARTY.md`.

use glam::Vec3;

/// The way that a paint layer goes onto what is below it. Artists know these from elsewhere.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PaintBlend {
    #[default]
    Normal,
    Multiply,
    Burn,
    Darken,
    Screen,
    Dodge,
    Add,
    Lighten,
    Overlay,
    SoftLight,
    HardLight,
    Difference,
    Color,
    Saturation,
}

impl PaintBlend {
    /// Each with what it is called in files, what to call it, and what it does.
    pub const ALL: [(Self, &str, &str, &str); 14] = [
        (Self::Normal, "normal", "Normal", "Covers what is below"),
        (
            Self::Multiply,
            "multiply",
            "Multiply",
            "Darkens like a stain or a glaze",
        ),
        (Self::Burn, "burn", "Burn", "Darkens and makes richer"),
        (
            Self::Darken,
            "darken",
            "Darken",
            "Shows only where it is darker",
        ),
        (Self::Screen, "screen", "Screen", "Lightens like a haze"),
        (Self::Dodge, "dodge", "Dodge", "Lightens and makes richer"),
        (Self::Add, "add", "Add", "Lightens the most, like a glow"),
        (
            Self::Lighten,
            "lighten",
            "Lighten",
            "Shows only where it is lighter",
        ),
        (
            Self::Overlay,
            "overlay",
            "Overlay",
            "Tints, and brings out light and dark below",
        ),
        (
            Self::SoftLight,
            "softlight",
            "Soft light",
            "A gentle tint, darker or lighter",
        ),
        (
            Self::HardLight,
            "hardlight",
            "Hard light",
            "A strong tint, darker or lighter",
        ),
        (
            Self::Difference,
            "difference",
            "Difference",
            "How far the two are apart",
        ),
        (
            Self::Color,
            "color",
            "Color",
            "Changes the color, not how light it is",
        ),
        (
            Self::Saturation,
            "saturation",
            "Saturation",
            "Takes over only how colorful it is",
        ),
    ];

    /// What it is called in files.
    pub fn word(self) -> &'static str {
        let own = Self::ALL.iter().find(|(blend, ..)| *blend == self);
        own.map_or("normal", |(_, word, ..)| word)
    }

    pub fn from_word(word: &str) -> Option<Self> {
        let own = Self::ALL.iter().find(|(_, own, ..)| *own == word);
        own.map(|(blend, ..)| *blend)
    }

    /// What `over` makes of the color `below`. Both are light, not numbers on a screen.
    pub fn mix(self, below: Vec3, over: Vec3) -> Vec3 {
        if self == Self::Normal {
            return over;
        }
        // These are made for colors as painting programs have them, where the middle is in the
        // middle.
        let [a, b] = [below, over].map(|light| light.clamp(Vec3::ZERO, Vec3::ONE).map(f32::sqrt));
        let each =
            |mix: fn(f32, f32) -> f32| Vec3::from_array(std::array::from_fn(|i| mix(a[i], b[i])));
        let mixed = match self {
            Self::Normal => b,
            Self::Multiply => a * b,
            Self::Burn => each(burn),
            Self::Darken => a.min(b),
            Self::Screen => a + b - a * b,
            Self::Dodge => each(dodge),
            Self::Add => a + b,
            Self::Lighten => a.max(b),
            Self::Overlay => each(overlay),
            Self::SoftLight => each(soft_light),
            Self::HardLight => each(|a, b| overlay(b, a)),
            Self::Difference => (a - b).abs(),
            Self::Color => as_light_as(a, b),
            Self::Saturation => as_light_as(a, as_colorful_as(b, a)),
        };
        let mixed = mixed.clamp(Vec3::ZERO, Vec3::ONE);
        mixed * mixed
    }
}

fn burn(a: f32, b: f32) -> f32 {
    if a >= 1.0 {
        1.0
    } else if b <= 0.0 {
        0.0
    } else {
        1.0 - ((1.0 - a) / b).min(1.0)
    }
}

fn dodge(a: f32, b: f32) -> f32 {
    if a <= 0.0 {
        0.0
    } else if b >= 1.0 {
        1.0
    } else {
        (a / (1.0 - b)).min(1.0)
    }
}

fn overlay(a: f32, b: f32) -> f32 {
    if a < 0.5 {
        2.0 * a * b
    } else {
        1.0 - 2.0 * (1.0 - a) * (1.0 - b)
    }
}

fn soft_light(a: f32, b: f32) -> f32 {
    if b <= 0.5 {
        return a - (1.0 - 2.0 * b) * a * (1.0 - a);
    }
    let far = if a <= 0.25 {
        ((16.0 * a - 12.0) * a + 4.0) * a
    } else {
        a.sqrt()
    };
    a + (2.0 * b - 1.0) * (far - a)
}

fn lightness(color: Vec3) -> f32 {
    color.dot(Vec3::new(0.3, 0.59, 0.11))
}

/// `color`, but as light as `other`.
fn as_light_as(other: Vec3, color: Vec3) -> Vec3 {
    let light = lightness(other);
    let color = color + (light - lightness(color));
    // What does not fit goes toward gray, so that it stays as light.
    let (low, high) = (color.min_element(), color.max_element());
    let mut fit: f32 = 1.0;
    if low < 0.0 {
        fit = fit.min(light / (light - low).max(1e-6));
    }
    if high > 1.0 {
        fit = fit.min((1.0 - light) / (high - light).max(1e-6));
    }
    Vec3::splat(light).lerp(color, fit)
}

/// `color`, but as far from gray as `other`.
fn as_colorful_as(other: Vec3, color: Vec3) -> Vec3 {
    let spread = |color: Vec3| color.max_element() - color.min_element();
    if spread(color) <= 1e-6 {
        return Vec3::ZERO;
    }
    (color - color.min_element()) * (spread(other) / spread(color))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SKIN: Vec3 = Vec3::new(0.0685, 0.0075, 0.0110);

    #[test]
    fn all_make_sense_of_any_two_colors() {
        let some = [0.0, 0.01, 0.2, 0.7, 1.0];
        for (blend, word, ..) in PaintBlend::ALL {
            assert_eq!(PaintBlend::from_word(word), Some(blend));
            assert_eq!(blend.word(), word);
            for (a, b) in some.iter().flat_map(|a| some.map(|b| (*a, b))) {
                let mixed = blend.mix(Vec3::new(a, b, 0.3), Vec3::new(b, 0.5, a));
                let fits = |v: f32| (0.0..=1.0).contains(&v);
                assert!(mixed.to_array().into_iter().all(fits), "{word}: {mixed}");
            }
        }
    }

    #[test]
    fn each_goes_the_way_that_it_says() {
        let gray = Vec3::splat(0.25);
        let sum = |blend: PaintBlend| blend.mix(SKIN, gray).element_sum();
        for blend in [PaintBlend::Multiply, PaintBlend::Burn, PaintBlend::Darken] {
            assert!(sum(blend) <= SKIN.element_sum() + 1e-6, "{blend:?}");
        }
        for blend in [
            PaintBlend::Screen,
            PaintBlend::Dodge,
            PaintBlend::Add,
            PaintBlend::Lighten,
        ] {
            assert!(sum(blend) >= SKIN.element_sum() - 1e-6, "{blend:?}");
        }
        // White does nothing to a glaze, black nothing to a glow, and gray no tint.
        assert!(PaintBlend::Multiply.mix(SKIN, Vec3::ONE).distance(SKIN) < 1e-6);
        assert!(PaintBlend::Screen.mix(SKIN, Vec3::ZERO).distance(SKIN) < 1e-6);
        for blend in [
            PaintBlend::Overlay,
            PaintBlend::SoftLight,
            PaintBlend::HardLight,
        ] {
            let mixed = blend.mix(SKIN, gray);
            assert!(mixed.distance(SKIN) < 1e-6, "{blend:?}: {mixed}");
        }
        let green = PaintBlend::Color.mix(SKIN, Vec3::new(0.0, 0.5, 0.0));
        assert!(green.y > green.x);
        let light = |color: Vec3| lightness(color.map(f32::sqrt));
        assert!((light(green) - light(SKIN)).abs() < 1e-4);
        let pale = PaintBlend::Saturation.mix(SKIN, gray);
        assert!(pale.max_element() - pale.min_element() < 1e-5);
    }
}
