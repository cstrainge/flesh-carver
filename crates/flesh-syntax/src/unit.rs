//! Units of length.

/// What a length can be written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Unit {
    Millimeters,
    Centimeters,
    Meters,
    Inches,
    Feet,
}

impl Unit {
    pub const ALL: [Self; 5] = [
        Self::Millimeters,
        Self::Centimeters,
        Self::Meters,
        Self::Inches,
        Self::Feet,
    ];

    /// How it is written after a number.
    pub fn name(self) -> &'static str {
        match self {
            Self::Millimeters => "mm",
            Self::Centimeters => "cm",
            Self::Meters => "m",
            Self::Inches => "in",
            Self::Feet => "ft",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|unit| unit.name() == name)
    }

    /// How long one of it is.
    pub fn meters(self) -> f64 {
        match self {
            Self::Millimeters => 0.001,
            Self::Centimeters => 0.01,
            Self::Meters => 1.0,
            Self::Inches => 0.0254,
            Self::Feet => 0.3048,
        }
    }

    /// The one to show a length in if nobody picked another: millimeters, until those get out
    /// of hand.
    pub fn fitting(meters: f64) -> Self {
        match meters.abs() < 9.9995 {
            true => Self::Millimeters,
            false => Self::Meters,
        }
    }

    /// A length as a person would write it, such as `1.85 m`.
    pub fn show(self, meters: f64) -> String {
        let value = meters / self.meters();
        // Six digits that count, so that what somebody typed comes back as they typed it.
        let digits = 5 - value.abs().max(1e-9).log10().floor() as i32;
        let text = format!("{value:.*}", digits.clamp(0, 6) as usize);
        let text = match text.contains('.') {
            true => text.trim_end_matches('0').trim_end_matches('.'),
            false => &text,
        };
        format!("{text} {}", self.name())
    }

    /// Reads what somebody typed, such as `80m`, `1,85 m`, `6 ft 2 in` or `6'2"`, in meters. A
    /// number alone is in this unit. `None` if it is no length above 0.
    pub fn parse(self, text: &str) -> Option<f64> {
        let text = text.trim().to_lowercase().replace(',', ".");
        let mut rest = text.as_str();
        let mut sum = 0.0;
        while !rest.is_empty() {
            let is_number = |c: char| c.is_ascii_digit() || c == '.';
            let end = rest.find(|c| !is_number(c)).unwrap_or(rest.len());
            let value: f64 = rest[..end].parse().ok()?;
            rest = rest[end..].trim_start();
            let end = rest.find(is_number).unwrap_or(rest.len());
            let unit = match rest[..end].trim() {
                "" if sum == 0.0 && rest.is_empty() => self,
                "'" | "′" | "foot" | "feet" => Self::Feet,
                "\"" | "″" | "''" | "inch" | "inches" => Self::Inches,
                "meter" | "meters" | "metre" | "metres" => Self::Meters,
                name => Self::from_name(name)?,
            };
            sum += value * unit.meters();
            rest = &rest[end..];
        }
        (sum.is_finite() && sum > 0.0).then_some(sum)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_are_read_the_way_people_type_them() {
        for (text, meters) in [
            ("80 m", 80.0),
            ("12mm", 0.012),
            ("12", 0.012),
            ("1,85 m", 1.85),
            ("6 ft 2 in", 1.8796),
            ("6'2\"", 1.8796),
            (".5 inches", 0.0127),
        ] {
            let read = Unit::Millimeters.parse(text);
            assert!((read.unwrap() - meters).abs() < 1e-9, "{text}: {read:?}");
        }
        for text in ["", "tall", "0", "-3 m", "3 px", "3 4", "1.2.3 m"] {
            assert_eq!(Unit::Meters.parse(text), None, "{text}");
        }
    }

    #[test]
    fn lengths_are_shown_with_what_counts() {
        for (unit, meters, text) in [
            (Unit::Millimeters, 1.8, "1800 mm"),
            (Unit::Millimeters, 0.012345, "12.345 mm"),
            (Unit::Millimeters, 1.2345, "1234.5 mm"),
            (Unit::Meters, 120.0, "120 m"),
            (Unit::Feet, 1.8288, "6 ft"),
            (Unit::Millimeters, 0.0005, "0.5 mm"),
        ] {
            assert_eq!(unit.show(meters), text);
        }
        assert_eq!(Unit::fitting(1.8), Unit::Millimeters);
        assert_eq!(Unit::fitting(80.0), Unit::Meters);
    }
}
