//! How the window is shared out. Everything that is laid out asks here, so that nothing ends up
//! outside of it, whatever size it has.

/// What the artist has put away.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Folds {
    pub tools: bool,
    /// `None` until they say so: then it depends on the room there is.
    pub side: Option<bool>,
}

/// All in points of the window, from its top left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rooms {
    pub window: [f32; 2],
    pub top: f32,
    pub bottom: f32,
    pub tools: f32,
    /// How wide the tabs are, which are a part of the tools.
    pub tabs: f32,
    pub side: f32,
    /// Whether the right side lies over the creature, because there is no room beside it.
    pub is_drawer: bool,
    /// Whether the menus have their names along the top, or are all in one.
    pub has_all_menus: bool,
    /// Whether to save height.
    pub is_low: bool,
}

/// Less than this is not enough to work on a creature.
const VIEW: f32 = 300.0;

impl Rooms {
    pub fn new(window: [f32; 2], folds: Folds) -> Self {
        let [width, height] = window;
        let [tools, tabs] = if width < 800.0 {
            [168.0, 54.0]
        } else {
            [276.0, 64.0]
        };
        let tools = if folds.tools { 0.0 } else { tools };
        let side = 272.0;
        let is_drawer = width - tools - side < VIEW;
        let is_folded = folds.side.unwrap_or(is_drawer);
        Self {
            window,
            top: 44.0,
            bottom: 30.0,
            tools,
            tabs,
            side: if is_folded { 0.0 } else { side.min(width) },
            is_drawer,
            has_all_menus: width >= 900.0,
            is_low: height < 640.0,
        }
    }

    /// Where the creature is: its left, its top, its width and its height.
    pub fn view(&self) -> [f32; 4] {
        let [width, height] = self.window;
        let side = if self.is_drawer { 0.0 } else { self.side };
        [
            self.tools,
            self.top,
            (width - self.tools - side).max(1.0),
            (height - self.top - self.bottom).max(1.0),
        ]
    }

    /// Whether the creature can be reached here, and no panel is in the way.
    pub fn shows_creature_at(&self, [x, y]: [f32; 2]) -> bool {
        let [left, top, width, height] = self.view();
        let right = (left + width).min(self.window[0] - self.side);
        (left..right).contains(&x) && (top..top + height).contains(&y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_is_room_for_the_creature_in_any_window() {
        for width in (640..3000).step_by(20) {
            for height in [420.0, 700.0, 1400.0] {
                let rooms = Rooms::new([width as f32, height], Folds::default());
                let [left, top, wide, high] = rooms.view();
                assert!(wide >= VIEW && high >= 300.0, "{rooms:?}");
                assert!(left + wide + rooms.side <= width as f32, "{rooms:?}");
                assert!(top + high + rooms.bottom <= height, "{rooms:?}");
            }
        }
    }

    #[test]
    fn a_drawer_covers_the_creature_and_does_not_push_it_aside() {
        let open = Folds {
            side: Some(false),
            ..Default::default()
        };
        let small = [640.0, 420.0];
        let [rooms, shut] = [open, Folds::default()].map(|folds| Rooms::new(small, folds));
        assert_eq!(rooms.view(), shut.view());
        assert_eq!((rooms.side, shut.side), (272.0, 0.0));
        assert!(!rooms.shows_creature_at([600.0, 200.0]));
        assert!(shut.shows_creature_at([600.0, 200.0]));
        assert!(!shut.shows_creature_at([100.0, 200.0]));
    }
}
