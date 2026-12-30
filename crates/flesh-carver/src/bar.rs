//! The tool bar on the left: a tab for each kind of tool, and a strip that stays in every tab.
//!
//! A tab gives back the tool that was last taken from it, so what it says is what the hand does.
//! What is selected stays selected.
//! Tools and brushes come from the app's own lists, so a new one needs nothing here.

use std::{collections::HashMap, sync::Arc};

use flesh_viewport::{
    Anatomy, Tab, Tool,
    colors::{BONE, Color, DIM, OXBLOOD, PANEL, RAISED},
    commands,
    desk::{Action, Desk},
    settings::{self, Setting},
};
use gpui::{AnyElement, Context, FontWeight, RenderImage, SharedString, div, img, prelude::*, px};

use crate::{
    look::{self, DEEP, with_tip},
    paint::color as tint,
    rooms::Rooms,
    window::Shell,
};

/// A tool, or a brush, which the artist takes for a tool of its own.
pub struct Entry {
    pub name: String,
    pub hint: String,
    pub key: Option<String>,
    pub tab: Tab,
    /// The tool that has it.
    tool: Tool,
    pub is_on: bool,
    /// Where the work goes when it is taken, if it does nothing where the work is now.
    goes_to: Option<Anatomy>,
    pub actions: Vec<Action>,
    /// The color that it has on the creature, if it has one.
    color: Option<Color>,
    /// Those with the same number belong together, such as a brush and its opposite.
    pub pair: Option<usize>,
}

/// All of them, tab by tab.
pub fn entries(desk: &Desk<'_>) -> Vec<Entry> {
    let tools = Tab::ALL.into_iter();
    let tools = tools.flat_map(|tab| desk.tools().filter(move |tool| tool.tab() == tab));
    tools
        .flat_map(|tool| match tool {
            Tool::Sculpt => brushes(desk),
            _ => vec![plain(tool, desk)],
        })
        .collect()
}

fn goes_to(tool: Tool, desk: &Desk<'_>) -> Option<Anatomy> {
    (!tool.works_at(desk.depth)).then(|| tool.nearest(desk.depth))
}

fn plain(tool: Tool, desk: &Desk<'_>) -> Entry {
    let card = tool.card();
    Entry {
        name: card.label.to_owned(),
        hint: desk.keymap.tell(card.hint),
        key: commands::tool_key(desk.keymap, tool),
        tab: tool.tab(),
        tool,
        is_on: desk.tool == tool,
        goes_to: goes_to(tool, desk),
        actions: vec![Action::Pick(tool)],
        color: None,
        pair: None,
    }
}

fn brushes(desk: &Desk<'_>) -> Vec<Entry> {
    let is_sculpting = desk.tool == Tool::Sculpt;
    let choices = settings::brushes(desk).into_iter();
    let brushes = choices.filter_map(|setting| match setting {
        Setting::Pairs { rows, .. } => Some(rows),
        _ => None,
    });
    let rows = brushes.flatten().enumerate();
    let brushes = rows.flat_map(|(at, row)| row.into_iter().map(move |brush| (at, brush)));
    let entries = brushes.map(|(at, brush)| Entry {
        name: brush.label,
        hint: brush.more,
        // The key takes the brush that was in hand last.
        key: brush
            .is_on
            .then(|| commands::tool_key(desk.keymap, Tool::Sculpt))
            .flatten(),
        tab: Tool::Sculpt.tab(),
        tool: Tool::Sculpt,
        is_on: is_sculpting && brush.is_on,
        goes_to: goes_to(Tool::Sculpt, desk),
        actions: vec![Action::Pick(Tool::Sculpt), brush.act],
        color: brush.color,
        pair: Some(at),
    });
    entries.collect()
}

/// What the bar remembers.
pub struct Bar {
    tab: Tab,
    in_hand: String,
    /// The tool that was taken last in each tab.
    last: HashMap<&'static str, String>,
    pins: Vec<String>,
    recent: Vec<String>,
    /// Whether the next tool comes from the strip, which leaves the tab as it is.
    is_from_strip: bool,
    balls: HashMap<String, Option<Arc<RenderImage>>>,
}

/// How many fit in the strip.
const STRIP: usize = 6;

/// What is always at hand until the artist changes it.
const PINS: [&str; 5] = ["Select", "Grow", "Clay", "Smooth", "Pose"];

impl Default for Bar {
    fn default() -> Self {
        Self {
            tab: Tab::Select,
            in_hand: String::new(),
            last: HashMap::new(),
            pins: PINS.map(str::to_owned).into(),
            recent: Vec::new(),
            is_from_strip: false,
            balls: HashMap::new(),
        }
    }
}

impl Bar {
    /// Pins these, or what it comes with.
    pub fn pin_all(&mut self, pins: Option<Vec<String>>) {
        self.pins = pins.unwrap_or(PINS.map(str::to_owned).into());
        self.pins.truncate(STRIP - 1);
    }

    /// The pins, if they are not what it comes with.
    pub fn own_pins(&self) -> Option<Vec<String>> {
        (self.pins != PINS).then(|| self.pins.clone())
    }

    /// Notices which tool is in hand, however it got there: by a click, a key or the search.
    pub fn follow(&mut self, entries: &[Entry]) {
        let is_from_strip = std::mem::take(&mut self.is_from_strip);
        let Some(entry) = entries.iter().find(|entry| entry.is_on) else {
            return;
        };
        if entry.name == self.in_hand {
            return;
        }
        self.in_hand.clone_from(&entry.name);
        self.last.insert(entry.tab.label(), entry.name.clone());
        if !self.pins.contains(&entry.name) {
            self.recent.retain(|name| *name != entry.name);
            self.recent.insert(0, entry.name.clone());
            self.recent.truncate(STRIP);
        }
        if !is_from_strip {
            self.tab = entry.tab;
        }
    }

    /// Lists the tools of a tab, and says what takes the one that belongs in the hand now.
    fn open(&mut self, tab: Tab, entries: &[Entry]) -> Vec<Action> {
        self.tab = tab;
        // Whoever clicks Select wants to select, and not to go on cutting things off.
        let last = self.last.get(tab.label()).filter(|_| tab != Tab::Select);
        let mut listed = entries.iter().filter(|entry| entry.tab == tab);
        let entry = match last {
            Some(last) => listed.find(|entry| entry.name == *last),
            // Of the brushes, the one with the key.
            None => listed.find(|entry| entry.tool == sign(tab) && entry.key.is_some()),
        };
        match entry {
            // Looking through the tabs does not take the flesh off, or put it back on.
            Some(entry) if !entry.is_on && entry.goes_to.is_none() => entry.actions.clone(),
            _ => Vec::new(),
        }
    }

    /// Keeps a tool in the strip, or lets it go. The strip always has a place left for what was
    /// used last.
    fn pin(&mut self, name: &str) {
        if self.pins.iter().any(|pin| pin == name) {
            self.pins.retain(|pin| pin != name);
        } else {
            self.recent.retain(|recent| recent != name);
            self.pins.push(name.to_owned());
            if self.pins.len() >= STRIP {
                self.pins.remove(0);
            }
        }
    }

    fn strip(&self) -> impl Iterator<Item = &String> {
        self.pins.iter().chain(&self.recent).take(STRIP)
    }

    fn picture(&mut self, entry: &Entry, side: f32, is_on: bool) -> AnyElement {
        let ball = self.balls.entry(entry.name.clone());
        match ball.or_insert_with(|| look::clay_ball(&entry.name, entry.color)) {
            Some(ball) => img(ball.clone())
                .flex_none()
                .size(px(side))
                .into_any_element(),
            None => {
                let color = if is_on { BONE } else { DIM };
                look::icon(entry.tool.card().icon, side, color).into_any_element()
            }
        }
    }
}

/// Stands for all of its tools.
fn sign(tab: Tab) -> Tool {
    match tab {
        Tab::Select => Tool::Select,
        Tab::Grow => Tool::Grow,
        Tab::Shape => Tool::Shape,
        Tab::Sculpt => Tool::Sculpt,
        Tab::Move => Tool::Pose,
    }
}

impl Shell {
    pub fn tool_bar(&mut self, rooms: &Rooms, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let entries = entries(&self.app.desk());
        self.bar.follow(&entries);
        div()
            .absolute()
            .left_0()
            .top(px(rooms.top))
            .bottom(px(rooms.bottom))
            .w(px(rooms.tools))
            .occlude()
            .flex()
            .bg(tint(PANEL))
            .child(self.tabs(&entries, rooms, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(self.shelf(&entries, rooms, cx))
                    .child(self.strip(&entries, rooms, cx)),
            )
    }

    fn tabs(
        &self,
        entries: &[Entry],
        rooms: &Rooms,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let holds = entries.iter().find(|entry| entry.is_on).map(|it| it.tab);
        let high = if rooms.is_low { 46.0 } else { 58.0 };
        div()
            .id("tabs")
            .flex()
            .flex_col()
            .flex_none()
            .w(px(rooms.tabs))
            .h_full()
            .pt_1()
            .overflow_y_scroll()
            .bg(tint(DEEP))
            .children(Tab::ALL.map(|tab| {
                let is_open = tab == self.bar.tab;
                let color = if is_open { BONE } else { DIM };
                div()
                    .id(tab.label())
                    .relative()
                    .flex()
                    .flex_none()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(3.0))
                    .h(px(high))
                    .cursor_pointer()
                    .text_size(px(13.0))
                    .line_height(px(15.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tint(color))
                    .when(is_open, |tab| tab.bg(tint(PANEL)))
                    .hover(|style| style.text_color(tint(BONE)))
                    // Where the tool in hand is, also while another tab is open.
                    .when(holds == Some(tab), |tab| {
                        tab.child(
                            div()
                                .absolute()
                                .left_0()
                                .top(px(8.0))
                                .bottom(px(8.0))
                                .w(px(4.0))
                                .rounded_r(px(3.0))
                                .bg(tint(BONE)),
                        )
                    })
                    .child(look::icon(sign(tab).card().icon, 22.0, color))
                    .child(tab.label())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let actions = this.bar.open(tab, &self::entries(&this.app.desk()));
                        if actions.is_empty() {
                            cx.notify();
                        } else {
                            this.act_all(actions, window, cx);
                        }
                    }))
            }))
    }

    fn shelf(
        &mut self,
        entries: &[Entry],
        rooms: &Rooms,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let tab = self.bar.tab;
        let high = if rooms.is_low { 34.0 } else { 40.0 };
        let listed = entries.iter().filter(|entry| entry.tab == tab);
        let has_room = rooms.tools > 200.0;
        let mut lines: Vec<(Option<usize>, Vec<AnyElement>)> = Vec::new();
        for entry in listed {
            // Two abreast have less room each.
            let is_half = has_room && entry.pair.is_some();
            let cell = {
                let is_pinned = self.bar.pins.contains(&entry.name);
                let is_last = self.bar.last.get(tab.label()) == Some(&entry.name);
                let picture =
                    self.bar
                        .picture(entry, if is_half { 22.0 } else { high - 12.0 }, entry.is_on);
                let name = SharedString::from(entry.name.clone());
                let pinned = entry.name.clone();
                let actions = entry.actions.clone();
                let pin = div()
                    .id("pin")
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(24.0))
                    .rounded(px(5.0))
                    .when(is_half, |pin| {
                        pin.absolute().right(px(3.0)).bg(tint(RAISED))
                    })
                    .invisible()
                    .group_hover(name.clone(), |style| style.visible())
                    .hover(|style| style.bg(tint(DEEP)))
                    .child(look::icon(PIN, 16.0, if is_pinned { BONE } else { DIM }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.bar.pin(&pinned);
                        cx.notify();
                    }));
                let pin = with_tip(
                    pin,
                    if is_pinned {
                        "Take it off the strip below"
                    } else {
                        "Keep it in every tab, on the strip below"
                    },
                );
                let row = div()
                    .id(name.clone())
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .group(name.clone())
                    .flex()
                    .items_center()
                    .gap(px(if is_half { 6.0 } else { 8.0 }))
                    .h(px(high))
                    .pl(px(if is_half { 5.0 } else { 6.0 }))
                    .pr(px(if is_half { 3.0 } else { 8.0 }))
                    .rounded(px(7.0))
                    .cursor_pointer()
                    .when(entry.goes_to.is_some(), |row| row.opacity(0.5))
                    .when(entry.is_on, |row| {
                        row.bg(tint(OXBLOOD)).font_weight(FontWeight::BOLD)
                    })
                    .when(!entry.is_on, |row| {
                        row.hover(|style| style.bg(tint(RAISED)))
                    })
                    // The one that the tab had in hand last.
                    .when(is_last && !entry.is_on, |row| {
                        row.border_1().border_color(tint(RAISED))
                    })
                    .child(picture)
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .when(has_room, |row| row.child(pin))
                    .children(entry.key.clone().filter(|_| !is_half).map(|key| {
                        div()
                            .flex_none()
                            .text_size(px(13.0))
                            .text_color(tint(if entry.is_on { BONE } else { DIM }))
                            .child(key)
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.act_all(actions.clone(), window, cx);
                    }));
                let hint = match &entry.key {
                    Some(key) if is_half => format!("{}. {} ({key})", entry.name, entry.hint),
                    _ if is_half => format!("{}. {}", entry.name, entry.hint),
                    _ => entry.hint.clone(),
                };
                let hint = match entry.goes_to {
                    Some(to) => format!("{hint} Takes you to: {}.", to.label()),
                    None => hint,
                };
                with_tip(row, hint).into_any_element()
            };
            match lines.last_mut() {
                Some((pair, cells)) if is_half && *pair == entry.pair => cells.push(cell),
                _ => lines.push((entry.pair, vec![cell])),
            }
        }
        let lines = lines.into_iter().map(|(_, cells)| {
            div()
                .w_full()
                .flex()
                .flex_none()
                .gap(px(2.0))
                .children(cells)
        });
        div()
            // So that each tab scrolls by itself.
            .id(SharedString::from(format!("shelf {}", tab.label())))
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(1.0))
            .p(px(6.0))
            .overflow_y_scroll()
            .children(lines)
    }

    fn strip(
        &mut self,
        entries: &[Entry],
        rooms: &Rooms,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let names: Vec<String> = self.bar.strip().cloned().collect();
        let kept = names
            .iter()
            .filter_map(|name| entries.iter().find(|entry| entry.name == *name));
        let is_low = rooms.is_low;
        let buttons: Vec<_> = kept
            .map(|entry| {
                let picture = self.bar.picture(entry, 24.0, entry.is_on);
                let actions = entry.actions.clone();
                let button = div()
                    .id(SharedString::from(format!("strip {}", entry.name)))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(1.0))
                    .h(px(if is_low { 32.0 } else { 48.0 }))
                    .min_w_0()
                    .rounded(px(7.0))
                    .cursor_pointer()
                    .text_size(px(13.0))
                    .line_height(px(15.0))
                    .when(entry.is_on, |button| button.bg(tint(OXBLOOD)))
                    .when(!entry.is_on, |button| {
                        button.hover(|style| style.bg(tint(RAISED)))
                    })
                    .child(picture)
                    .when(!is_low, |button| {
                        button.child(div().max_w_full().truncate().child(entry.name.clone()))
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.bar.is_from_strip = true;
                        this.act_all(actions.clone(), window, cx);
                    }));
                with_tip(button, format!("{}: {}", entry.name, entry.hint))
            })
            .collect();
        let title = look::title("Always at hand").id("strip title").px(px(4.0));
        let title = with_tip(
            title,
            "These stay here in every tab. The pin next to a tool in the list above puts it here, \
             and the free place shows what you used last.",
        );
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .p(px(6.0))
            .border_t_1()
            .border_color(tint(RAISED))
            .child(title)
            .child(div().grid().grid_cols(3).gap(px(2.0)).children(buttons))
    }
}

const PIN: flesh_viewport::Icon = flesh_viewport::Icon {
    lines: &[
        &[
            [8.0, 3.0],
            [16.0, 3.0],
            [15.0, 10.0],
            [18.0, 14.0],
            [6.0, 14.0],
            [9.0, 10.0],
            [8.0, 3.0],
        ],
        &[[12.0, 14.0], [12.0, 21.0]],
    ],
    dots: &[],
};

#[cfg(test)]
mod tests {
    use flesh_viewport::{
        app::{self, App},
        hand::Key,
        shelf::Creature,
    };

    use super::*;

    fn table() -> App {
        let creature = Creature::demo();
        let camera = app::first_view(&creature.studio, false);
        let mut app = app::start_in(None, creature, camera, true);
        app.act(Action::GoBack);
        app
    }

    fn take(app: &mut App, bar: &mut Bar, name: &str) {
        let entries = entries(&app.desk());
        let entry = entries.into_iter().find(|entry| entry.name == name);
        for action in entry.expect(name).actions {
            app.act(action);
        }
        bar.follow(&super::entries(&app.desk()));
    }

    /// Without its line in `look::relief` a brush falls back to the icon that Sculpt has.
    #[test]
    fn every_brush_has_a_ball_of_its_own() {
        let bare: Vec<_> = brushes(&table().desk())
            .into_iter()
            .filter(|brush| look::clay_ball(&brush.name, brush.color).is_none())
            .map(|brush| brush.name)
            .collect();
        assert!(bare.is_empty(), "draw these in look::relief: {bare:?}");
    }

    #[test]
    fn every_tool_is_listed_once_and_can_be_taken() {
        let (mut app, mut bar) = (table(), Bar::default());
        let names: Vec<_> = entries(&app.desk()).into_iter().map(|it| it.name).collect();
        for (i, name) in names.iter().enumerate() {
            assert!(!names[..i].contains(name), "{name} is there twice");
            take(&mut app, &mut bar, name);
            assert_eq!(bar.in_hand, *name);
        }
        for tool in Tool::ALL {
            let is_listed = entries(&app.desk()).iter().any(|entry| entry.tool == tool);
            assert!(is_listed, "{tool:?}");
        }
    }

    #[test]
    fn a_key_opens_the_tab_but_the_strip_does_not() {
        let (mut app, mut bar) = (table(), Bar::default());
        app.key(Key::Character("s".into()));
        bar.follow(&entries(&app.desk()));
        assert_eq!(bar.tab, Tab::Sculpt);
        bar.is_from_strip = true;
        take(&mut app, &mut bar, "Pose");
        assert_eq!((bar.tab, &*bar.in_hand), (Tab::Sculpt, "Pose"));
    }

    fn open(app: &mut App, bar: &mut Bar, tab: Tab) {
        for action in bar.open(tab, &entries(&app.desk())) {
            app.act(action);
        }
        bar.follow(&entries(&app.desk()));
        assert_eq!(bar.tab, tab);
    }

    #[test]
    fn a_tab_gives_back_its_last_tool() {
        let (mut app, mut bar) = (table(), Bar::default());
        app.act(Action::Pick(Tool::Pose));
        bar.follow(&entries(&app.desk()));
        for (tab, tool) in [
            (Tab::Select, "Select"),
            (Tab::Grow, "Grow"),
            (Tab::Shape, "Shape"),
            (Tab::Sculpt, "Clay"),
            (Tab::Move, "Pose"),
        ] {
            open(&mut app, &mut bar, tab);
            assert_eq!(bar.in_hand, tool);
        }
        take(&mut app, &mut bar, "Crease");
        take(&mut app, &mut bar, "Plate");
        open(&mut app, &mut bar, Tab::Sculpt);
        assert_eq!(bar.in_hand, "Crease");
        open(&mut app, &mut bar, Tab::Grow);
        assert_eq!(bar.in_hand, "Plate");
    }

    #[test]
    fn the_select_tab_never_goes_on_cutting() {
        let (mut app, mut bar) = (table(), Bar::default());
        take(&mut app, &mut bar, "Cut");
        open(&mut app, &mut bar, Tab::Select);
        assert_eq!(app.desk().tool, Tool::Select);
    }

    #[test]
    fn a_tab_leaves_the_anatomy_as_it_is() {
        let (mut app, mut bar) = (table(), Bar::default());
        for depth in Anatomy::ALL {
            app.act(Action::Depth(depth));
            bar.follow(&entries(&app.desk()));
            for tab in Tab::ALL {
                open(&mut app, &mut bar, tab);
                assert_eq!(app.desk().depth, depth, "{tab:?}");
            }
        }
    }

    #[test]
    fn the_strip_always_has_what_was_used_last() {
        let (mut app, mut bar) = (table(), Bar::default());
        for name in ["Fat", "Muscle", "Edge", "Cut"] {
            bar.pin(name);
        }
        take(&mut app, &mut bar, "Scar");
        assert!(bar.strip().any(|name| name == "Scar"));
        assert!(bar.strip().any(|name| name == "Cut"));
        assert!(bar.strip().count() <= STRIP);
        bar.pin("Cut");
        assert!(!bar.pins.contains(&"Cut".to_owned()));
    }
}
