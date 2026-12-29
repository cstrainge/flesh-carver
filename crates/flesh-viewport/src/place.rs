//! Where the window was and what was open in it, to have it back the same way.

use toml::{Table, Value};

/// All of it is in points, and relative to the top left of its screen. So it stays true if
/// the screens are put in another order or get another scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub at: [f32; 2],
    pub size: [f32; 2],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shape {
    #[default]
    Normal,
    Maximized,
    Full,
}

impl Shape {
    const ALL: [(Self, &'static str); 3] = [
        (Self::Normal, "normal"),
        (Self::Maximized, "maximized"),
        (Self::Full, "full screen"),
    ];
}

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub shape: Shape,
    /// The window while it is neither maximized nor full screen, whatever it is now.
    pub normal: Rect,
    /// What the system calls the screen.
    pub screen: Option<String>,
}

/// A screen that is there now, and the part of it that no bar or dock covers.
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub name: Option<String>,
    pub free: Rect,
}

/// The smallest that everything in the window can be reached in.
pub const LEAST: [f32; 2] = [640.0, 420.0];
/// What the title bar needs.
const TITLE: f32 = 30.0;
/// On Windows a window's place is that of what is in it, and its title bar is above that.
const ABOVE: f32 = if cfg!(windows) { 24.0 } else { 0.0 };

impl Place {
    /// On which of the screens it goes, and where on that. All of it can be reached there.
    /// The first screen stands in for one that is gone.
    pub fn fit(&self, screens: &[Screen]) -> Option<(usize, Rect)> {
        let same = |screen: &Screen| self.screen.is_some() && screen.name == self.screen;
        let index = screens.iter().position(same).unwrap_or(0);
        let free = screens.get(index)?.free;
        let most = [free.size[0], free.size[1] - TITLE];
        let size = [0, 1].map(|i| self.normal.size[i].min(most[i]).max(LEAST[i]));
        let above = [0.0, ABOVE];
        let at = [0, 1].map(|i| {
            let first = free.at[i] + above[i];
            let below = if i == 1 { TITLE - ABOVE } else { 0.0 };
            let last = free.at[i] + free.size[i] - size[i] - below;
            self.normal.at[i].min(last).max(first)
        });
        Some((index, Rect { at, size }))
    }

    pub(crate) fn read(table: &Table) -> Option<Self> {
        let window = table.get("window")?.as_table()?;
        let pair = |name: &str| {
            let numbers = window.get(name)?.as_array()?;
            let number = |i: usize| {
                let value = numbers.get(i)?;
                let number = value.as_float().or(value.as_integer().map(|n| n as f64))?;
                (number.abs() < 1e5).then_some(number as f32)
            };
            Some([number(0)?, number(1)?])
        };
        let shape = window.get("shape").and_then(Value::as_str);
        let shape = Shape::ALL.iter().find(|(_, name)| Some(*name) == shape);
        Some(Self {
            shape: shape.map_or(Shape::Normal, |(shape, _)| *shape),
            normal: Rect {
                at: pair("at")?,
                size: pair("size")?,
            },
            screen: window.get("screen").and_then(Value::as_str).map(Into::into),
        })
    }

    pub(crate) fn put(&self, table: &mut Table) {
        let pair = |pair: [f32; 2]| Value::Array(pair.map(|n| f64::from(n.round()).into()).into());
        let mut window = Table::new();
        let shape = Shape::ALL.iter().find(|(shape, _)| *shape == self.shape);
        window.insert("shape".into(), shape.map_or("normal", |one| one.1).into());
        window.insert("at".into(), pair(self.normal.at));
        window.insert("size".into(), pair(self.normal.size));
        if let Some(screen) = &self.screen {
            window.insert("screen".into(), screen.clone().into());
        }
        table.insert("window".into(), window.into());
    }
}

/// What is open and what is folded in the window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Panels {
    /// Whether the settings are put away. `None` as long as it depends on the room there is.
    pub hides_settings: Option<bool>,
    /// Whether the help card is open.
    pub help: bool,
    /// The groups of settings that are folded, by their titles.
    pub folded: Vec<String>,
    /// The tools that are always at hand, unless they are the ones it comes with.
    pub pins: Option<Vec<String>>,
}

impl Panels {
    pub(crate) fn read(table: &Table) -> Self {
        let Some(panels) = table.get("panels").and_then(Value::as_table) else {
            return Self::default();
        };
        let is_on = |name: &str| panels.get(name).and_then(Value::as_bool);
        let texts = |name: &str| {
            let texts = panels.get(name)?.as_array()?.iter();
            Some(texts.filter_map(|text| Some(text.as_str()?.to_owned())))
        };
        Self {
            hides_settings: is_on("hides_settings"),
            help: is_on("help").unwrap_or(false),
            folded: texts("folded").map_or(Vec::new(), Iterator::collect),
            pins: texts("pins").map(Iterator::collect),
        }
    }

    pub(crate) fn put(&self, table: &mut Table) {
        let texts =
            |texts: &[String]| Value::Array(texts.iter().cloned().map(Into::into).collect());
        let mut panels = Table::new();
        if let Some(hides) = self.hides_settings {
            panels.insert("hides_settings".into(), hides.into());
        }
        panels.insert("help".into(), self.help.into());
        panels.insert("folded".into(), texts(&self.folded));
        if let Some(pins) = &self.pins {
            panels.insert("pins".into(), texts(pins));
        }
        table.insert("panels".into(), panels.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(name: &str, at: [f32; 2], size: [f32; 2]) -> Screen {
        Screen {
            name: Some(name.to_owned()),
            free: Rect { at, size },
        }
    }

    fn place(at: [f32; 2], size: [f32; 2]) -> Place {
        Place {
            shape: Shape::Maximized,
            normal: Rect { at, size },
            screen: Some("right".to_owned()),
        }
    }

    #[test]
    fn it_comes_back_where_it_was_or_where_it_can_be_reached() {
        let left = screen("left", [0.0, 25.0], [1440.0, 850.0]);
        let right = screen("right", [0.0, 0.0], [2560.0, 1400.0]);
        let was = place([900.0, 300.0], [1500.0, 1000.0]);
        let both = [left.clone(), right.clone()];
        assert_eq!(was.fit(&both), Some((1, was.normal)));
        assert_eq!(was.fit(&[]), None);

        // The screen is gone, got a larger scale, or the window was half outside.
        let small = screen("right", [0.0, 0.0], [1280.0, 700.0]);
        let outside = place([-700.0, 1390.0], [1000.0, 700.0]);
        let far = place([9000.0, -9000.0], [9000.0, 9000.0]);
        for (was, screens) in [
            (&was, vec![left.clone()]),
            (&was, vec![left.clone(), small]),
            (&outside, both.to_vec()),
            (&far, both.to_vec()),
        ] {
            let (index, now) = was.fit(&screens).unwrap();
            let free = screens[index].free;
            for i in 0..2 {
                assert!(now.at[i] >= free.at[i], "{now:?} in {free:?}");
                assert!(now.at[i] + now.size[i] <= free.at[i] + free.size[i]);
                assert!(now.size[i] >= LEAST[i]);
            }
            // The next start does not move it again.
            let normal = now;
            let again = Place {
                normal,
                ..was.clone()
            };
            assert_eq!(again.fit(&screens), Some((index, now)));
        }
    }

    #[test]
    fn nonsense_in_the_file_is_no_place() {
        for text in [
            "",
            "window = 3",
            "[window]\nat = [1, 2]",
            "[window]\nat = [nan, 2]\nsize = [900, 700]",
            "[window]\nat = [1, 2]\nsize = [1e30, 700]",
        ] {
            assert_eq!(Place::read(&text.parse().unwrap()), None, "{text}");
        }
        let text = "[window]\nat = [1, 2]\nsize = [900, 700]\nshape = \"round\"";
        let place = Place::read(&text.parse().unwrap()).unwrap();
        assert_eq!(place.shape, Shape::Normal);
        assert_eq!(place.normal.size, [900.0, 700.0]);
    }

    #[test]
    fn all_of_it_comes_back_from_the_file() {
        let place = place([3.0, -40.0], [900.0, 700.0]);
        let panels = Panels {
            hides_settings: Some(true),
            help: true,
            folded: vec!["Light".into()],
            pins: Some(vec!["Cut".into()]),
        };
        let mut table = Table::new();
        place.put(&mut table);
        panels.put(&mut table);
        let table: Table = table.to_string().parse().unwrap();
        assert_eq!(Place::read(&table), Some(place));
        assert_eq!(Panels::read(&table), panels);
        assert_eq!(Panels::read(&Table::new()), Panels::default());
    }
}
