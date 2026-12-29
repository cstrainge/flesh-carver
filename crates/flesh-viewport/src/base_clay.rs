//! The color of clay that nobody has painted yet.
//!
//! It is what the artist likes to look at, so it is a preference and never part of a creature.
//! Colors are as on the screen here, and as in the file with the preferences: `#4A151B`.

use glam::Vec3;

/// Red, as it comes.
pub const STANDARD: [u8; 3] = [0x4A, 0x15, 0x1B];

/// Those to start from, each with what it is called.
pub const READY: [(&str, [u8; 3]); 4] = [
    ("Red", STANDARD),
    ("Gray", [0x7C, 0x7A, 0x77]),
    ("Green", [0x56, 0x6B, 0x4C]),
    ("Near black", [0x26, 0x24, 0x27]),
];

pub fn text(color: [u8; 3]) -> String {
    let [red, green, blue] = color;
    format!("#{red:02X}{green:02X}{blue:02X}")
}

/// The other way around. `None` if it is no such color.
pub fn parse(text: &str) -> Option<[u8; 3]> {
    let digits = text.trim().strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
        return None;
    }
    let all = u32::from_str_radix(digits, 16).ok()?;
    let [_, red, green, blue] = all.to_be_bytes();
    Some([red, green, blue])
}

/// What to call it: the name of a ready one, or its number.
pub fn name(color: [u8; 3]) -> String {
    let ready = READY.iter().find(|(_, ready)| *ready == color);
    ready.map_or_else(|| text(color), |(name, _)| (*name).to_owned())
}

/// The color as the creature keeps its colors, which light can be added to.
pub fn linear(color: [u8; 3]) -> Vec3 {
    let [red, green, blue] = color.map(|part| {
        let part = f32::from(part) / 255.0;
        if part <= 0.040_45 {
            part / 12.92
        } else {
            ((part + 0.055) / 1.055).powf(2.4)
        }
    });
    Vec3::new(red, green, blue)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_color_comes_back_from_its_text() {
        for (_, color) in READY {
            assert_eq!(parse(&text(color)), Some(color));
        }
        assert_eq!(text(STANDARD), "#4A151B");
        for no_color in ["", "red", "#4A15", "#4A151G", "#+A151B", "4A151B", "#ééé"] {
            assert_eq!(parse(no_color), None, "{no_color}");
        }
    }

    #[test]
    fn the_standard_is_the_red_that_was_always_there() {
        let off = linear(STANDARD) - Vec3::new(0.0685, 0.0075, 0.0110);
        assert!(off.abs().max_element() < 1e-3, "{off}");
    }
}
