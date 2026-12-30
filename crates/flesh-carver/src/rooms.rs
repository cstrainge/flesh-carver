//! How the window is shared out. Everything that is laid out asks here, so that nothing ends up
//! outside of it, whatever size it has.

use flesh_viewport::ball;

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
    /// How wide what belongs to the brush is, over the creature. Whoever lays out the window
    /// says so.
    pub brush: f32,
    /// How wide the sign is that says which edit layer everything goes on, if there is one.
    pub sign: f32,
    /// How high the timeline under the creature is. Whoever lays out the window says so.
    pub time: f32,
    /// Whether the stack shows its names although there is only room for its colors.
    pub opens_stack: bool,
    /// Whether to save height.
    pub is_low: bool,
    /// How wide the help card is, if it is open.
    pub help: f32,
    /// Whether it lies over the creature, because there is no room beside it.
    pub is_help_over: bool,
}

/// The ball with its buttons.
const BALL: [f32; 2] = [ball::ROOM[0], ball::ROOM[1] + 60.0];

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
            bottom: 0.0,
            tools,
            tabs,
            side: if is_folded { 0.0 } else { side.min(width) },
            is_drawer,
            has_all_menus: width >= 900.0,
            brush: 0.0,
            sign: 0.0,
            time: 0.0,
            opens_stack: false,
            is_low: height < 640.0,
            help: 0.0,
            is_help_over: false,
        }
    }

    /// Makes room for what the tool does and what each key does with it, or for neither.
    pub fn lay_hints(&mut self, shows: bool) {
        self.bottom = match (shows, self.is_low) {
            (false, _) => 0.0,
            (true, true) => 30.0,
            (true, false) => 58.0,
        };
    }

    /// Whether the keys have a row of their own.
    pub fn has_hint_rows(&self) -> bool {
        !self.is_low
    }

    /// Makes room for the help card.
    pub fn lay_help(&mut self, is_open: bool) {
        let [_, _, width, _] = self.view();
        let help = if is_open { 320.0 } else { 0.0 };
        self.is_help_over = width - help < VIEW;
        self.help = f32::min(help, self.window[0]);
    }

    pub fn help(&self) -> Option<[f32; 4]> {
        let left = self.tools.min(self.window[0] - self.help);
        let height = (self.window[1] - self.top - self.bottom).max(1.0);
        (self.help > 0.0).then_some([left, self.top, self.help, height])
    }

    /// Where the creature is: its left, its top, its width and its height.
    pub fn view(&self) -> [f32; 4] {
        let [width, height] = self.window;
        let side = if self.is_drawer { 0.0 } else { self.side };
        let help = if self.is_help_over { 0.0 } else { self.help };
        let left = self.tools + help;
        [
            left,
            self.top,
            (width - left - side).max(1.0),
            (height - self.top - self.bottom - self.time).max(1.0),
        ]
    }

    /// How high the timeline wants to be: its buttons take two rows where one is too short.
    pub fn timeline(&self) -> f32 {
        if self.has_long_timeline() {
            90.0
        } else {
            126.0
        }
    }

    /// Whether all buttons of the timeline fit next to each other.
    pub fn has_long_timeline(&self) -> bool {
        self.view()[2] >= 640.0
    }

    pub fn time(&self) -> Option<[f32; 4]> {
        let [left, top, width, height] = self.view();
        (self.time > 0.0).then_some([left, top + height, width, self.time])
    }

    /// What of that no panel covers.
    fn free(&self) -> [f32; 4] {
        let [left, top, width, height] = self.view();
        let right = (left + width).min(self.window[0] - self.side);
        [left, top, right - left, height]
    }

    /// How wide the small outline is.
    pub const OUTLINE: f32 = 132.0;
    const GAP: f32 = 10.0;

    /// The size and strength of the brush, over the creature, if there is room for them.
    pub fn brush(&self) -> Option<[f32; 4]> {
        let [left, top, width, _] = self.free();
        let wide = self.brush;
        (wide > 0.0 && width >= wide + BALL[0] + 3.0 * Self::GAP).then_some([
            left + Self::GAP,
            top + Self::GAP,
            wide,
            44.0,
        ])
    }

    /// The sign for the edit layer in hand, under the brush, or under the ball where that
    /// leaves too little next to it. It always has room.
    pub fn sign(&self) -> Option<[f32; 4]> {
        let [left, top, width, height] = self.free();
        let under = self.brush().map_or(0.0, |[.., high]| high + 6.0);
        let beside = self.ball().map_or(0.0, |[.., wide, _]| wide + Self::GAP);
        let room = (width - beside - 2.0 * Self::GAP).max(80.0);
        if let Some([_, ball, _, high]) = self.ball().filter(|_| room < self.sign) {
            let [stack, _, wide, _] = self.stack();
            let at = [stack + wide + Self::GAP, ball + high + 6.0];
            let more = left + width - Self::GAP - at[0];
            let floor = self.outline().map_or(top + height, |[_, top, ..]| top);
            if more > room && at[1] + 30.0 + Self::GAP <= floor {
                return Some([at[0], at[1], more.min(self.sign), 30.0]);
            }
        }
        (self.sign > 0.0).then_some([
            left + Self::GAP,
            top + Self::GAP + under,
            room.min(self.sign),
            30.0,
        ])
    }

    /// The ball that turns the view.
    pub fn ball(&self) -> Option<[f32; 4]> {
        let [left, top, width, _] = self.free();
        let [wide, high] = BALL;
        (width >= wide + 2.0 * Self::GAP).then_some([
            left + width - wide - Self::GAP,
            top + Self::GAP,
            wide,
            high,
        ])
    }

    /// The outline of the whole creature.
    pub fn outline(&self) -> Option<[f32; 4]> {
        let [left, top, width, height] = self.free();
        let (wide, high) = (Self::OUTLINE, Self::OUTLINE + 24.0);
        let has_room = height >= BALL[1] + high + 3.0 * Self::GAP;
        (has_room && width >= wide + 2.0 * Self::GAP).then_some([
            left + width - wide - Self::GAP,
            top + height - high - Self::GAP,
            wide,
            high,
        ])
    }

    /// How wide the stack of what the creature is made of is, without and with names.
    pub const STACK: [f32; 2] = [26.0, 108.0];
    const TITLE: f32 = 22.0;

    /// It hangs on the bottom, so that it stays where it is whatever comes and goes above it.
    pub fn stack(&self) -> [f32; 4] {
        let [left, top, width, height] = self.free();
        // What the brush and the sign may take, whether they are there or not.
        let above = 44.0 + 6.0 + 30.0 + 6.0 + Self::GAP + Self::TITLE;
        let rows = flesh_viewport::Anatomy::ALL.len() as f32;
        let row = ((height - above - Self::GAP) / rows).clamp(10.0, 26.0);
        let has_names = self.opens_stack || width >= 560.0;
        [
            left + Self::GAP,
            top + height - Self::GAP - rows * row,
            Self::STACK[usize::from(has_names)],
            rows * row,
        ]
    }

    /// The title of the stack, right above it. The colors alone are too narrow for one.
    pub fn stack_title(&self) -> Option<[f32; 4]> {
        let [left, top, width, _] = self.stack();
        (width > Self::STACK[0]).then_some([left, top - Self::TITLE, width, Self::TITLE])
    }

    /// Whether the creature can be reached here, and no panel is in the way.
    pub fn shows_creature_at(&self, [x, y]: [f32; 2]) -> bool {
        let is_in = |[left, top, width, height]: [f32; 4]| {
            (left..left + width).contains(&x) && (top..top + height).contains(&y)
        };
        let over = [
            self.brush(),
            self.sign(),
            self.ball(),
            self.outline(),
            Some(self.stack()),
            self.stack_title(),
            self.help(),
        ];
        is_in(self.free()) && !over.into_iter().flatten().any(is_in)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_is_room_for_the_creature_in_any_window() {
        for width in (640..3000).step_by(20) {
            for height in [420.0, 700.0, 1400.0] {
                let mut rooms = Rooms::new([width as f32, height], Folds::default());
                rooms.brush = 356.0;
                rooms.sign = 260.0;
                rooms.opens_stack = true;
                let [left, top, wide, high] = rooms.view();
                assert!(wide >= VIEW && high >= 300.0, "{rooms:?}");
                assert!(left + wide + rooms.side <= width as f32, "{rooms:?}");
                assert!(top + high + rooms.bottom <= height, "{rooms:?}");
                let over = [
                    rooms.brush(),
                    rooms.sign(),
                    rooms.ball(),
                    rooms.outline(),
                    Some(rooms.stack()),
                ];
                let over: Vec<_> = over.into_iter().flatten().collect();
                for (i, [x, y, w, h]) in over.iter().enumerate() {
                    assert!(*x >= left && x + w <= left + wide, "{rooms:?}");
                    assert!(*y >= top && y + h <= top + high, "{rooms:?}");
                    for [x2, y2, w2, h2] in &over[..i] {
                        let is_beside = x + w <= *x2 || x2 + w2 <= *x;
                        assert!(is_beside || y + h <= *y2 || y2 + h2 <= *y, "{rooms:?}");
                    }
                }
                assert!(rooms.ball().is_some(), "{rooms:?}");
                assert_eq!(rooms.time(), None);
                rooms.time = rooms.timeline();
                let [x, y, w, h] = rooms.time().unwrap();
                assert_eq!([x, w], [left, wide]);
                assert_eq!(y + h + rooms.bottom, height);
                let [.., creature] = rooms.view();
                assert!(rooms.stack()[3] >= 9.0 * 12.0, "{rooms:?}");
                assert!(creature >= 220.0 && y >= top + creature, "{rooms:?}");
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
        assert!(!rooms.shows_creature_at([400.0, 300.0]));
        assert!(shut.shows_creature_at([400.0, 300.0]));
        assert!(!shut.shows_creature_at([100.0, 200.0]));
    }
}
