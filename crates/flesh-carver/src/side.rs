//! The right side: everything there is to set about the tool in hand, about what is selected
//! and about the whole creature, each in a tab. It draws the app's own [`settings`], so a new
//! one needs nothing here.

use std::{cell::Cell, collections::HashSet, rc::Rc};

use flesh_viewport::{
    Deed, Tool,
    colors::{BONE, DIM, EDGE, OXBLOOD, PANEL},
    desk::{Action, Desk},
    plain,
    settings::{About, Group, Own, Press, Setting, Slide},
};
use gpui::{
    AnyElement, App, Bounds, Context, Div, Entity, Focusable, FontWeight, MouseButton,
    MouseDownEvent, Pixels, Point, ScrollHandle, SharedString, Subscription, Window, canvas, div,
    prelude::*, px,
};

use gpui_component::input::{Escape, Input, InputEvent, InputState};

use crate::{
    colors::Picker,
    forms::Form,
    look::{DEEP, button, dead_button, with_tip},
    paint::color as tint,
    rooms::Rooms,
    window::Shell,
};

const TABS: [(About, &str); 3] = [
    (About::Tool, "Tool"),
    (About::Selected, "Selected"),
    (About::Creature, "Creature"),
];

/// What the right side remembers.
pub struct Side {
    tab: About,
    /// The groups that were folded, by their titles.
    folded: HashSet<String>,
    /// What the hand is on.
    pull: Option<Pull>,
    had_selection: bool,
    /// Whether a slider or an expression was being made.
    was_shaping: bool,
    /// The tool that the settings were shown for last.
    tool: Option<flesh_viewport::Tool>,
    fields: Vec<Field>,
    /// The field that is to be typed in once it is there.
    asks_for: Option<&'static str>,
    pub form: Option<Form>,
    /// The edit layer that shows what else can be done with it, and where it was clicked.
    pub open_layer: Option<(String, gpui::Point<Pixels>)>,
    /// Whether the list of new expressions is open.
    pub picks_expression: bool,
    /// The color that is open to be changed.
    pub picker: Option<Picker>,
    /// The setting that was looked for, by its title and its name.
    lit: Option<String>,
    list: ScrollHandle,
}

/// A setting that is typed in.
struct Field {
    /// Of its group and of its own.
    names: [String; 2],
    input: Entity<InputState>,
    _heard: Subscription,
}

/// A slider in hand.
struct Pull {
    group: String,
    label: String,
    track: Bounds<Pixels>,
}

impl Default for Side {
    fn default() -> Self {
        Self {
            tab: About::Tool,
            folded: HashSet::new(),
            pull: None,
            had_selection: false,
            was_shaping: false,
            tool: None,
            fields: Vec::new(),
            asks_for: None,
            form: None,
            open_layer: None,
            picks_expression: false,
            picker: None,
            lit: None,
            list: ScrollHandle::new(),
        }
    }
}

impl Side {
    /// Folds the groups with these titles, and no others.
    pub fn fold(&mut self, titles: Vec<String>) {
        self.folded = titles.into_iter().collect();
    }

    /// The titles of the groups that are folded.
    pub fn folded(&self) -> Vec<String> {
        let mut titles: Vec<_> = self.folded.iter().cloned().collect();
        titles.sort();
        titles
    }

    pub fn is_folded(&self, title: &str) -> bool {
        self.folded.contains(title)
    }

    pub fn turn_fold(&mut self, title: &str) {
        if !self.folded.remove(title) {
            self.folded.insert(title.to_owned());
        }
    }

    /// Whether somebody looked for something in the group with this title.
    pub fn is_lit(&self, title: &str) -> bool {
        self.lit.as_ref().is_some_and(|lit| lit.starts_with(title))
    }

    /// Opens the tab that the artist most likely wants when something else is in hand.
    fn follow(&mut self, desk: &Desk<'_>, groups: &[Group]) {
        let has = |tab| groups.iter().any(|group| group.about == tab);
        let has_selection = has(About::Selected);
        let has_other_tool = self.tool.replace(desk.tool) != Some(desk.tool);
        let has_turned = has_selection != self.had_selection;
        self.had_selection = has_selection;
        // What finishes a slider or an expression stays in sight while tools change.
        let is_shaping = desk.shaping.is_some() || desk.shaped.is_some();
        let starts = is_shaping && !self.was_shaping;
        self.was_shaping = is_shaping;
        if starts {
            self.tab = About::Creature;
        } else if !is_shaping && (has_turned || has_other_tool) {
            self.tab = if has_turned && has_selection {
                About::Selected
            } else {
                About::Tool
            };
        }
        // Other settings are read from their beginning.
        if has_other_tool {
            self.list.set_offset(Point::default());
        }
        // Nothing is ever hidden behind an empty tab.
        if !has(self.tab)
            && let Some((tab, _)) = TABS.iter().find(|(tab, _)| has(*tab))
        {
            self.tab = *tab;
        }
    }

    pub fn is_pulling(&self) -> bool {
        self.pull.is_some() || self.picker.as_ref().is_some_and(Picker::is_held)
    }

    /// Whether the hand is on the slider with this name in this group.
    pub fn is_pulled(&self, group: &str, label: &str) -> bool {
        let pull = self.pull.as_ref();
        pull.is_some_and(|pull| pull.group == group && pull.label == label)
    }

    #[cfg(test)]
    pub fn tab(&self) -> About {
        self.tab
    }

    #[cfg(test)]
    pub fn open(&mut self, tab: About) {
        self.tab = tab;
    }

    #[cfg(test)]
    pub fn scrolled(&self) -> Pixels {
        self.list.offset().y
    }

    #[cfg(test)]
    pub fn scroll_to(&self, y: Pixels) {
        self.list.set_offset(Point {
            y,
            ..Point::default()
        });
    }

    /// The field that has the keyboard.
    fn typed_in(&self, window: &Window, cx: &App) -> Option<&Field> {
        let has_keys = |field: &&Field| field.input.focus_handle(cx).is_focused(window);
        self.fields.iter().find(has_keys)
    }

    pub fn is_typing(&self, window: &Window, cx: &App) -> bool {
        let forms = self.form.iter().flat_map(|form| &form.inputs);
        self.typed_in(window, cx).is_some()
            || forms
                .into_iter()
                .any(|input| input.focus_handle(cx).is_focused(window))
    }
}

/// Where a value lies between the ends of its slider, from 0 to 1.
fn share(slide: &Slide) -> f32 {
    let [low, high] = slide.range;
    let share = if slide.is_logarithmic {
        (slide.value / low).ln() / (high / low).ln()
    } else {
        (slide.value - low) / (high - low)
    };
    if share.is_finite() {
        share.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// The value there.
fn value(slide: &Slide, share: f32) -> f32 {
    let [low, high] = slide.range;
    let share = share.clamp(0.0, 1.0);
    let value = if slide.is_logarithmic {
        low * (high / low).powf(share)
    } else {
        low + (high - low) * share
    };
    if slide.counts { value.round() } else { value }
}

/// What stands beside the name of a slider.
fn reading(slide: &Slide) -> String {
    match slide.ends {
        Some([low, high]) => format!("{low} to {high}"),
        None if let Some(says) = &slide.says => says.clone(),
        None if let Some(decimals) = slide.millimeters => {
            format!("{:.decimals$} mm", slide.value)
        }
        None if slide.is_angle => format!("{:.0}°", slide.value),
        None if slide.counts => format!("{:.0}", slide.value),
        None if slide.range[0] < 0.0 => {
            let [low, high] = slide.range;
            format!("{:+.0}%", 100.0 * slide.value / high.max(-low))
        }
        None => format!("{:.0}%", 100.0 * share(slide)),
    }
}

impl Shell {
    pub fn side(
        &mut self,
        rooms: &Rooms,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let groups = plain::groups(&self.app.desk());
        self.fill_form(&groups, window, cx);
        self.fill_fields(&groups, window, cx);
        let desk = self.app.desk();
        self.side.follow(&desk, &groups);
        let tabs = TABS.map(|(tab, label)| {
            let is_open = tab == self.side.tab;
            let has_any = groups.iter().any(|group| group.about == tab);
            div()
                .id(label)
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tint(match (is_open, has_any) {
                    (true, _) => BONE,
                    (_, true) => DIM,
                    _ => DIM.faded(0.45),
                }))
                .when(is_open, |tab| tab.bg(tint(PANEL)))
                .when(has_any, |button| {
                    button
                        .cursor_pointer()
                        .hover(|style| style.text_color(tint(BONE)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.side.tab = tab;
                            cx.notify();
                        }))
                })
                .child(label)
        });
        let shown = groups.iter().filter(|group| group.about == self.side.tab);
        let shown: Vec<_> = shown.map(|group| self.group(group, &desk, cx)).collect();
        let layers = self.layers(rooms, &desk, cx);
        div()
            .absolute()
            .right_0()
            .top(px(rooms.top))
            .bottom(px(rooms.bottom))
            .w(px(rooms.side))
            .occlude()
            .flex()
            .flex_col()
            .bg(tint(PANEL))
            .when(rooms.is_drawer, |side| {
                side.border_l_1().border_color(tint(EDGE)).shadow_lg()
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .h(px(36.0))
                    .bg(tint(DEEP))
                    .children(tabs),
            )
            .child(
                div()
                    .id(SharedString::from(format!("settings {:?}", self.side.tab)))
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .p_3()
                    .gap_3()
                    .overflow_y_scroll()
                    .track_scroll(&self.side.list)
                    .children(shown),
            )
            .children(layers)
    }

    /// Has a field for each setting that is typed in, which shows its value unless someone is
    /// typing another.
    fn fill_fields(&mut self, groups: &[Group], window: &mut Window, cx: &mut Context<Self>) {
        let mut old = std::mem::take(&mut self.side.fields);
        for group in groups {
            for setting in &group.settings {
                let Setting::Text { label, value, .. } = setting else {
                    continue;
                };
                let names = [group.title.clone(), (*label).to_owned()];
                let field = match old.iter().position(|field| field.names == names) {
                    Some(at) => old.swap_remove(at),
                    None => {
                        let input = cx.new(|cx| InputState::new(window, cx));
                        let heard = cx.subscribe_in(&input, window, Self::hear_field);
                        Field {
                            names,
                            input,
                            _heard: heard,
                        }
                    }
                };
                let is_typing = field.input.focus_handle(cx).is_focused(window);
                if !is_typing && field.input.read(cx).value() != value.as_str() {
                    let value = value.clone();
                    field
                        .input
                        .update(cx, |input, cx| input.set_value(value, window, cx));
                }
                if self.side.asks_for == Some(*label) {
                    self.side.asks_for = None;
                    self.side.tab = group.about;
                    field.input.update(cx, |input, cx| input.focus(window, cx));
                }
                self.side.fields.push(field);
            }
        }
    }

    fn hear_field(
        &mut self,
        input: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Focus => self.app.set_panels(true, true),
            InputEvent::PressEnter { .. } => self.leave_field(window, cx),
            InputEvent::Blur => {
                self.app.set_panels(false, false);
                self.take_typed(input, window, cx);
            }
            InputEvent::Change => {}
        }
        cx.notify();
    }

    /// Takes over what was typed, if it is something else than before.
    fn take_typed(
        &mut self,
        input: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.side.fields.iter().find(|field| field.input == *input) else {
            return;
        };
        let [title, name] = &field.names;
        let text = input.read(cx).value();
        let groups = plain::groups(&self.app.desk());
        let mut settings = groups
            .iter()
            .filter(|group| group.title == *title)
            .flat_map(|group| &group.settings);
        let action = settings.find_map(|setting| match setting {
            Setting::Text {
                label, value, act, ..
            } if label == name && text != value.as_str() => Some(act(text.to_string())),
            _ => None,
        });
        if let Some(action) = action {
            self.app.answer(vec![action], None, false);
            self.follow(window, cx);
        }
        cx.notify();
    }

    /// Puts the keyboard into the field with this name.
    #[cfg(test)]
    pub fn type_in(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.side.fields.iter().find(|field| field.names[1] == name);
        let input = field.expect("there is such a field").input.clone();
        input.update(cx, |input, cx| input.focus(window, cx));
    }

    /// Ends the typing in the panel and leaves everything as it was.
    fn forget_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.side.is_typing(window, cx) {
            // They are made anew with what is set, and nobody hears the old ones.
            self.side.fields.clear();
            window.focus(&self.focus, cx);
            self.app.set_panels(false, false);
            cx.notify();
        }
    }

    /// Ends the typing in the panel, if there is any, and takes over what was typed.
    pub fn leave_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_typing(true, window, cx);
        let typed_in = self.side.typed_in(window, cx);
        let input = typed_in.map(|field| field.input.clone());
        if self.side.is_typing(window, cx) {
            window.focus(&self.focus, cx);
            self.app.set_panels(false, false);
        }
        if let Some(input) = input {
            self.take_typed(&input, window, cx);
        }
    }

    /// Shows a setting that somebody looks for.
    pub fn point_at(&mut self, name: &str) {
        let groups = plain::groups(&self.app.desk());
        let is_in = |group: &&Group| {
            let rest = name.strip_prefix(group.title.as_str());
            rest.is_some_and(|rest| rest.starts_with(": "))
        };
        let Some(group) = groups.iter().find(is_in) else {
            return;
        };
        // The edit layers are in sight in every tab.
        if group.about != About::Layers {
            self.side.tab = group.about;
        }
        self.side.folded.remove(&group.title);
        let mut shown = groups.iter().filter(|other| other.about == group.about);
        if group.about != About::Layers
            && let Some(at) = shown.position(|other| other.title == group.title)
        {
            self.side.list.scroll_to_item(at);
        }
        self.side.lit = Some(name.to_owned());
    }

    /// Does what has to be done in the panel when that happens.
    pub fn expect(&mut self, actions: &[Action]) {
        self.side.lit = None;
        if actions.contains(&Action::AddMask) {
            self.side.asks_for = Some("Name");
        }
    }

    fn group(&self, group: &Group, desk: &Desk<'_>, cx: &mut Context<Self>) -> Div {
        let title = group.title.clone();
        let is_brush = group.about == About::Tool && desk.tool == Tool::Sculpt;
        let shown = match is_brush && !desk.picks_strokes && title == Tool::Sculpt.card().label {
            true => format!("{title}: {}", Deed::in_hand(desk.brushes).look().label),
            false => title.clone(),
        };
        let is_folded = self.side.folded.contains(&title);
        // The brushes are in the tool bar.
        let is_in_bar = |setting: &Setting| {
            // One for a stroke that is in hand changes that.
            group.about == About::Tool
                && !desk.has_stroke
                && matches!(setting, Setting::Pairs { .. })
        };
        let settings = group.settings.iter().enumerate();
        let settings = settings.filter(|(_, setting)| !is_in_bar(setting));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap_3()
            .child(
                div()
                    .id(SharedString::from(format!("group {title}")))
                    .flex()
                    .items_center()
                    .justify_between()
                    .cursor_pointer()
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(16.0))
                    .child(div().min_w_0().truncate().child(shown))
                    .child(div().text_color(tint(DIM)).child(if is_folded {
                        "+"
                    } else {
                        "\u{2013}"
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.side.turn_fold(&title);
                        cx.notify();
                    })),
            )
            .when(!is_folded, |rows| {
                rows.children(settings.map(|(i, setting)| {
                    let shown =
                        self.setting(&format!("{} {i}", group.title), group, setting, desk, cx);
                    let name = match setting {
                        Setting::Slide(slide) => slide.label.as_str(),
                        Setting::Text { label, .. } => label,
                        Setting::Colors { colors, .. } => {
                            colors.first().map_or("", |(label, _)| label)
                        }
                        _ => "",
                    };
                    let lit = self.side.lit.as_deref();
                    let is_lit = lit.is_some_and(|lit| lit == format!("{}: {name}", group.title));
                    div().child(shown).when(is_lit, |all| {
                        all.m(px(-6.0))
                            .p(px(6.0))
                            .rounded(px(7.0))
                            .bg(tint(OXBLOOD.faded(0.45)))
                    })
                }))
            })
    }

    pub fn setting(
        &self,
        id: &str,
        group: &Group,
        setting: &Setting,
        desk: &Desk<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = |text: &str| div().text_color(tint(DIM)).child(text.to_owned());
        match setting {
            Setting::Hint(text) => name(text).into_any_element(),
            Setting::Heading(label, color) => div()
                .flex()
                .items_center()
                .gap_2()
                .font_weight(FontWeight::SEMIBOLD)
                .child(div().size(px(10.0)).rounded_full().bg(tint(*color)))
                .child(*label)
                .into_any_element(),
            Setting::Slide(slide) => self.slide(id, group, slide, cx).into_any_element(),
            Setting::Choice { label, options } => div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(name(label))
                .child(self.presses(id, options, cx))
                .into_any_element(),
            Setting::Text { label, more, .. } => {
                let is_it = |field: &&Field| field.names == [group.title.as_str(), *label];
                let input = self.side.fields.iter().find(is_it).map(|field| {
                    div()
                        .flex_1()
                        .min_w_0()
                        .rounded(px(7.0))
                        .bg(tint(DEEP))
                        .child(Input::new(&field.input).appearance(false))
                });
                let row = div()
                    .id(SharedString::from(id.to_owned()))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(*label)
                    .children(input)
                    // Before the field takes it for itself.
                    .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                        cx.stop_propagation();
                        this.forget_typed(window, cx);
                    }));
                with_tip(row, more.clone()).into_any_element()
            }
            Setting::Pairs { label, rows } => {
                let rows = rows.iter().enumerate();
                let rows = rows.map(|(i, row)| self.presses(&format!("{id} {i}"), row, cx));
                let rows: Vec<_> = rows.collect();
                div()
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .child(name(label))
                    .children(rows)
                    .into_any_element()
            }
            Setting::Buttons(presses) => self.presses(id, presses, cx).into_any_element(),
            Setting::Switch {
                label,
                more,
                is_on,
                act,
            } => {
                let action = act(!is_on);
                self.switch(id, label, more, *is_on, action, cx)
            }
            Setting::Colors { colors, .. } => self.colors(id, group, colors, cx),
            Setting::Own(Own::NewExpression) => self.expression_form(desk, cx),
            // The others are plain settings by now.
            Setting::Own(_) => self.slider_form(desk, cx),
        }
    }

    pub fn presses(&self, id: &str, presses: &[Press], cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_wrap()
            .gap(px(5.0))
            .children(presses.iter().enumerate().map(|(i, press)| {
                let id = SharedString::from(format!("{id} {i}"));
                if let Some(why) = press.why_not {
                    return dead_button(id, why).child(press.label.clone());
                }
                let action = press.act.clone();
                let dot = press.color.map(|color| {
                    div()
                        .flex_none()
                        .size(px(10.0))
                        .rounded_full()
                        .bg(tint(color))
                });
                with_tip(button(id, press.is_on), press.more.clone())
                    .children(dot)
                    .child(press.label.clone())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.act(action.clone(), window, cx);
                    }))
            }))
    }

    fn switch(
        &self,
        id: &str,
        label: &str,
        more: &str,
        is_on: bool,
        action: Action,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let knob = div().size(px(14.0)).rounded_full().bg(tint(BONE));
        let track = div()
            .flex()
            .flex_none()
            .items_center()
            .w(px(34.0))
            .h(px(20.0))
            .p(px(3.0))
            .rounded_full()
            .bg(tint(if is_on { OXBLOOD } else { EDGE }))
            .when(is_on, |track| track.justify_end())
            .child(knob);
        let row = div()
            .id(SharedString::from(id.to_owned()))
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .cursor_pointer()
            .child(label.to_owned())
            .child(track)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.act(action.clone(), window, cx);
            }));
        with_tip(row, more.to_owned()).into_any_element()
    }

    pub fn slide(
        &self,
        id: &str,
        group: &Group,
        slide: &Slide,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let track = self.track(id, group, slide, cx);
        let menu =
            (!slide.menu.is_empty()).then(|| self.presses(&format!("{id} menu"), &slide.menu, cx));
        let name = div()
            .flex()
            .justify_between()
            .gap_2()
            .child(div().min_w_0().truncate().child(slide.label.clone()))
            .child(
                div()
                    .flex_none()
                    .text_color(tint(DIM))
                    .child(reading(slide)),
            );
        let all = div()
            .id(SharedString::from(id.to_owned()))
            .flex()
            .flex_col()
            .gap(px(3.0))
            .child(name)
            .child(track)
            .children(menu);
        with_tip(all, slide.more.clone()).into_any_element()
    }

    /// What of a slider moves, without its name.
    pub fn track(
        &self,
        id: &str,
        group: &Group,
        slide: &Slide,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        const KNOB: f32 = 14.0;
        let share = share(slide);
        // What has a middle does not fill up from one end.
        let from = match slide.range {
            [low, high] if low < 0.0 => (-low / (high - low)).clamp(0.0, 1.0),
            _ => 0.0,
        };
        let [start, end] = [from.min(share), from.max(share)];
        // Where the track is, known once it is laid out.
        let place: Rc<Cell<Bounds<Pixels>>> = Rc::default();
        let placed = place.clone();
        let names = [group.title.clone(), slide.label.clone()];
        let bar = |color| {
            div()
                .absolute()
                .top(px(7.0))
                .h(px(6.0))
                .rounded_full()
                .bg(tint(color))
        };
        div()
            .id(SharedString::from(format!("{id} track")))
            .relative()
            .h(px(20.0))
            .cursor_pointer()
            .child(
                canvas(move |bounds, _, _| placed.set(bounds), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(bar(EDGE).left_0().right_0())
            .child(
                bar(OXBLOOD)
                    .left(gpui::relative(start))
                    .w(gpui::relative(end - start)),
            )
            .child(
                // Half a knob off at each end, so that it never leaves the track.
                div()
                    .absolute()
                    .left_0()
                    .right(px(KNOB))
                    .top(px(3.0))
                    .h(px(KNOB))
                    .child(
                        div()
                            .absolute()
                            .left(gpui::relative(share))
                            .size(px(KNOB))
                            .rounded_full()
                            .bg(tint(BONE)),
                    ),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    let [group, label] = names.clone();
                    this.side.pull = Some(Pull {
                        group,
                        label,
                        track: place.get(),
                    });
                    this.pull_slider(event.position, window, cx);
                }),
            )
    }

    /// Sets the slider in hand to where the pointer is. Returns whether there is one.
    pub fn pull_slider(
        &mut self,
        to: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        const HALF_KNOB: f32 = 7.0;
        let Some(pull) = &self.side.pull else {
            return false;
        };
        let start = f32::from(pull.track.left()) + HALF_KNOB;
        let length = (f32::from(pull.track.size.width) - 2.0 * HALF_KNOB).max(1.0);
        let share = (f32::from(to.x) - start) / length;
        // The settings are made anew each time, so it is looked up by its name.
        let desk = self.app.desk();
        let mut groups = plain::groups(&desk);
        groups.extend(plain::printing(&desk));
        groups.push(plain::layer_strengths(&desk));
        let group = groups.iter().find(|group| group.title == pull.group);
        let slide = group.and_then(|group| {
            group.settings.iter().find_map(|setting| match setting {
                Setting::Slide(slide) if slide.label == pull.label => Some(slide),
                _ => None,
            })
        });
        if let Some(slide) = slide {
            let value = value(slide, share);
            if value != slide.value {
                let action = (slide.act)(value);
                self.app.answer(vec![action], None, true);
                self.follow(window, cx);
                cx.notify();
            }
        }
        true
    }

    /// The hand lets go of the slider, and all it did is one step to undo.
    pub fn drop_slider(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.side.pull.take().is_none() {
            return false;
        }
        self.app.answer(Vec::new(), None, false);
        self.follow(window, cx);
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slide(value: f32, range: [f32; 2]) -> Slide {
        Slide::new("Size", value, range, Action::Brush)
    }

    #[test]
    fn a_value_comes_back_from_where_it_is_shown() {
        for is_logarithmic in [false, true] {
            for at in [0.002, 0.01, 0.2] {
                let slide = Slide {
                    is_logarithmic,
                    ..slide(at, [0.0015, 0.2])
                };
                assert!((value(&slide, share(&slide)) - at).abs() < 1e-5);
            }
        }
        let steps = Slide {
            counts: true,
            ..slide(3.0, [1.0, 5.0])
        };
        assert_eq!(value(&steps, 0.6), 3.0);
        assert_eq!(value(&steps, 7.0), 5.0);
    }

    #[test]
    fn a_slider_with_one_place_to_be_stays_there() {
        assert_eq!(share(&slide(1.0, [1.0, 1.0])), 0.0);
    }

    #[test]
    fn a_middle_reads_as_nothing() {
        assert_eq!(reading(&slide(0.0, [-1.0, 1.0])), "+0%");
        assert_eq!(reading(&slide(-0.5, [-1.0, 1.0])), "-50%");
        assert_eq!(reading(&slide(0.25, [0.0, 0.5])), "50%");
    }
}
