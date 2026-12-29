//! What the tool in hand does: the text at the bottom, which is always there, and the whole
//! card with steps and tricks.

use std::ops::Range;

use flesh_viewport::{
    colors::{ALARM, BONE, DIM, EDGE, OXBLOOD, PANEL, RAISED},
    commands,
    desk::Action,
    hand::Modifiers,
    help::{self, Help, Style, Way, With, spans},
    page::{self, Block},
    plain,
};
use gpui::{
    Context, FontWeight, HighlightStyle, IntoElement, ScrollHandle, StyledText, Window, div,
    prelude::*, px,
};

use crate::{
    look::{self, DEEP, FONT},
    paint::color as tint,
    rooms::Rooms,
    window::Shell,
};

/// The size of the letters at the bottom.
const TEXT: f32 = 13.0;
/// What a key has around its name, and what is between two things.
const CAP: f32 = 14.0;
const GAP: f32 = 6.0;

/// The card with everything about the tool.
#[derive(Default)]
pub struct Card {
    list: ScrollHandle,
    shown: Option<page::Topic>,
}

/// A text with its strong words and its keys.
pub fn rich(text: &str) -> StyledText {
    let mut whole = String::new();
    let mut looks: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    for (style, part) in spans(text) {
        let start = whole.len();
        match style {
            // The narrow spaces keep the name off the rim of its key.
            Style::Key => whole.push_str(&format!("\u{2009}\u{a0}{part}\u{a0}\u{2009}")),
            Style::Plain | Style::Strong => whole.push_str(part),
        }
        let look = match style {
            Style::Plain => continue,
            Style::Strong => HighlightStyle {
                font_weight: Some(FontWeight::BOLD),
                ..HighlightStyle::default()
            },
            Style::Key => HighlightStyle {
                font_weight: Some(FontWeight::SEMIBOLD),
                background_color: Some(tint(EDGE).into()),
                ..HighlightStyle::default()
            },
        };
        looks.push((start..whole.len(), look));
    }
    StyledText::new(whole).with_highlights(looks)
}

/// How wide a text is on one line, at the size of the letters at the bottom.
fn width(text: &str, weight: FontWeight, window: &Window) -> f32 {
    let plain: String = spans(text).into_iter().map(|(_, part)| part).collect();
    let run = gpui::TextRun {
        len: plain.len(),
        font: gpui::Font {
            weight,
            ..gpui::font(FONT)
        },
        color: tint(BONE).into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let keys = text.matches('`').count() / 2;
    let line = window
        .text_system()
        .shape_line(plain.into(), px(TEXT), &[run], None);
    f32::from(line.width) + keys as f32 * CAP
}

/// As many whole sentences from the start as fit, but at least one.
fn sentences(text: &str, fits: impl Fn(&str) -> bool) -> &str {
    let ends = text.match_indices(". ").map(|(at, _)| &text[..=at]);
    let mut ends = ends.collect::<Vec<_>>().into_iter();
    let first = ends.next().unwrap_or(text);
    ends.take_while(|text| fits(text)).last().unwrap_or(first)
}

fn with(way: &Way) -> &'static str {
    match way.with {
        With::Drag => "drag:",
        With::Click => "click:",
        With::Scroll => "scroll:",
    }
}

fn chip_width(way: &Way, window: &Window) -> f32 {
    let caps = way.caps.clone();
    let names = caps.iter().map(|cap| {
        // The rim and the space inside of it.
        width(cap, FontWeight::BOLD, window) + 14.0 + GAP
    });
    let says = format!("{} {}", with(way), way.short);
    names.sum::<f32>() + width(&says, FontWeight::NORMAL, window) + 20.0
}

/// A key as it looks on the keyboard.
fn cap(name: &str, is_lit: bool) -> impl IntoElement + use<> {
    div()
        .flex_none()
        .px(px(6.0))
        .rounded(px(4.0))
        .border_1()
        .border_b_2()
        .border_color(tint(if is_lit { BONE } else { EDGE }))
        .bg(tint(if is_lit { OXBLOOD } else { RAISED }))
        .text_size(px(12.0))
        .line_height(px(16.0))
        .font_weight(FontWeight::BOLD)
        .child(name.to_owned())
}

/// One key and what it does.
fn chip(way: &Way, held: Modifiers, latched: Modifiers) -> gpui::Stateful<gpui::Div> {
    let is_lit = way.held == held;
    let caps = way.caps.clone();
    let keys = caps.join(" ");
    let chip = div()
        .id(gpui::SharedString::from(format!(
            "way {keys} {}",
            with(way)
        )))
        .flex()
        .items_center()
        .gap(px(GAP))
        .px(px(6.0))
        .py(px(1.0))
        .rounded(px(6.0))
        .text_color(tint(if is_lit { BONE } else { DIM }))
        .when(is_lit, |chip| chip.bg(tint(RAISED)))
        .children(caps.into_iter().map(|name| cap(name, is_lit)))
        .child(
            div()
                .min_w_0()
                .child(format!("{} {}", with(way), way.short)),
        );
    if !way.can_stay() {
        return chip;
    }
    let tip = if way.held == latched {
        format!("Let go of {keys}")
    } else {
        format!("Click to hold {keys} without a finger on it")
    };
    look::with_tip(
        chip.cursor_pointer().hover(|style| style.bg(tint(RAISED))),
        tip,
    )
}

impl Shell {
    fn chip(&self, way: &Way, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let desk = self.app.desk();
        let chip = chip(way, help::plain(desk.held), desk.latched);
        let (held, can_stay) = (way.held, way.can_stay());
        chip.when(can_stay, |chip| {
            chip.on_click(cx.listener(move |this, _, window, cx| {
                this.act(Action::Latch(held), window, cx);
            }))
        })
    }

    /// What the tool in hand does, and what each key does with it.
    pub(crate) fn status(
        &self,
        rooms: &Rooms,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let desk = self.app.desk();
        let told = desk
            .message
            .filter(|_| desk.choices.is_some())
            .map(str::to_owned);
        let has_told = told.is_some();
        let Help {
            name,
            now,
            is_held,
            more,
            ways,
        } = help::help(&desk);
        let layer = self.stack.hot.map(|what| what.hint());
        // The keys have nothing to do with the layers.
        let is_held = is_held && layer.is_none();
        let (name, says) = match (told, layer) {
            (Some(told), _) => (None, told),
            (_, Some(layer)) => (None, layer.to_owned()),
            _ if more.is_empty() => (Some(name), now),
            _ => (Some(name), format!("{now} {more}")),
        };
        let has_rows = rooms.has_hint_rows();
        let normal = |text: &str| width(text, FontWeight::NORMAL, window);
        let name_width = name
            .as_ref()
            .map_or(0.0, |name| width(name, FontWeight::BOLD, window) + 10.0);
        // The padding, the button and the space around it.
        let room = rooms.window[0] - name_width - 24.0 - 44.0;
        // What the tool does comes first, so this only shows where there is room for both.
        let view = plain::view_hint(&desk);
        let view = (has_rows && normal(&says) + normal(&view) + 40.0 <= room).then_some(view);
        let fits = |text: &str| normal(text) <= room;
        let shown = match fits(&says) {
            true => says.as_str(),
            false => sentences(&says, fits),
        };
        let mut left = if has_rows {
            rooms.window[0] - 18.0
        } else {
            room - normal(shown).min(room) - 20.0
        };
        let fitting = ways.iter().take_while(|way| {
            left -= chip_width(way, window) + GAP;
            left >= 0.0
        });
        let chips: Vec<_> = fitting.map(|way| self.chip(way, cx)).collect();
        let shows = desk.shows_help;
        let is_open = desk.has_help_open;
        let more = look::button("more help", is_open)
            .h(px(20.0))
            .px(px(8.0))
            .text_size(px(15.0))
            .child("•••")
            .on_click(cx.listener(move |this, _, window, cx| {
                this.act(Action::OpenHelp(!is_open), window, cx);
            }));
        let tip = "Everything about this tool, step by step";
        let tip = match commands::help_key(desk.keymap) {
            Some(key) => format!("{tip} ({key})"),
            None => tip.to_owned(),
        };
        let more = look::with_tip(more, tip);
        let color = if has_told { ALARM } else { BONE };
        let line = div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .h(px(24.0))
            .children(name.map(|name| div().flex_none().font_weight(FontWeight::BOLD).child(name)))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(tint(color))
                    .when(is_held && !has_told, |says| {
                        says.px_2().rounded(px(5.0)).bg(tint(OXBLOOD))
                    })
                    .child(rich(shown)),
            )
            .child(more);
        let line = if has_rows {
            line.child(div().flex_1())
                .children(view.map(|view| div().flex_none().text_color(tint(DIM)).child(view)))
        } else {
            line
        };
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(px(rooms.bottom))
            .occlude()
            .overflow_hidden()
            .flex()
            .when(has_rows, |all| all.flex_col().justify_center())
            .when(!has_rows, |all| all.items_center().gap_3())
            .px_3()
            .bg(tint(DEEP))
            .text_size(px(TEXT))
            .when(shows || has_told, |all| {
                all.child(line).child(
                    div()
                        .flex()
                        .flex_none()
                        // The rims of the chips only show when they light up.
                        .ml(px(-6.0))
                        .gap(px(GAP))
                        .children(chips),
                )
            })
    }

    /// The whole card, beside the creature.
    pub(crate) fn help_card(
        &mut self,
        rooms: &Rooms,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let [left, top, wide, high] = rooms.help()?.map(px);
        let desk = self.app.desk();
        let topic = help::topic(&desk);
        let ways = help::ways(&desk);
        if self.help.shown.replace(topic) != Some(topic) {
            self.help.list.set_offset(gpui::Point::default());
        }
        let page = page::page(topic, desk.keymap);
        let heading = |text: &str| {
            div()
                .mt_2()
                .font_weight(FontWeight::BOLD)
                .text_color(tint(BONE))
                .child(text.to_owned())
        };
        let row = |sign: gpui::Div, text: &str| {
            div()
                .flex()
                .gap_2()
                .child(sign)
                .child(div().flex_1().min_w_0().child(rich(text)))
        };
        let mut shown = Vec::new();
        // The keys come right after the steps of the tool, and are true whatever its text says.
        let last_step = page
            .iter()
            .rposition(|block| matches!(block, Block::Step(..)));
        for (i, block) in page.iter().enumerate() {
            shown.push(match block {
                Block::Title(title) => div()
                    .when(i > 0, |title| {
                        title.mt_3().pt_3().border_t_1().border_color(tint(EDGE))
                    })
                    .text_size(px(20.0))
                    .line_height(px(26.0))
                    .font_weight(FontWeight::BOLD)
                    .child(title.clone())
                    .into_any_element(),
                Block::Heading(text) => heading(text).into_any_element(),
                Block::Text(text) => div().child(rich(text)).into_any_element(),
                Block::Step(number, text) => {
                    let sign = div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(20.0))
                        .rounded_full()
                        .bg(tint(OXBLOOD))
                        .text_size(px(12.0))
                        .font_weight(FontWeight::BOLD)
                        .child(number.to_string());
                    row(sign, text).into_any_element()
                }
                Block::Point(text) => {
                    let dot = div().mt(px(7.0)).size(px(5.0)).rounded_full().bg(tint(DIM));
                    row(dot.flex_none(), text).into_any_element()
                }
                Block::Picture(name, _) => match self.help_picture(name) {
                    // An image by itself is as high as its file says, however narrow the card.
                    Some(picture) => div()
                        .w_full()
                        .flex_none()
                        .aspect_ratio(page::PICTURE_RATIO)
                        .child(gpui::img(picture).size_full().rounded(px(6.0)))
                        .into_any_element(),
                    None => div().into_any_element(),
                },
            });
            if Some(i) == last_step && !ways.is_empty() {
                shown.push(heading("Keys").into_any_element());
                shown.push(
                    div()
                        .text_color(tint(DIM))
                        .child("Hold one while you drag, or click it here and it stays held.")
                        .into_any_element(),
                );
                let chips = ways.iter().map(|way| self.chip(way, cx).into_any_element());
                shown.extend(chips.collect::<Vec<_>>());
            }
        }
        let close = look::button("close help", false)
            .child("Close")
            .on_click(cx.listener(|this, _, window, cx| {
                this.act(Action::OpenHelp(false), window, cx);
            }));
        Some(
            div()
                .absolute()
                .left(left)
                .top(top)
                .w(wide)
                .h(high)
                .occlude()
                .flex()
                .flex_col()
                .bg(tint(PANEL))
                .border_l_1()
                .border_r_1()
                .border_color(tint(EDGE))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_between()
                        .px_3()
                        .py_2()
                        .text_color(tint(DIM))
                        .child("Help")
                        .child(look::with_tip(close, "Esc")),
                )
                .child(
                    div()
                        .id("help card")
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .px_3()
                        .pb_4()
                        .gap_2()
                        .overflow_y_scroll()
                        .track_scroll(&self.help.list)
                        .line_height(px(20.0))
                        .children(shown.into_iter().map(|part| div().flex_none().child(part))),
                ),
        )
    }

    fn help_picture(&self, name: &str) -> Option<std::sync::Arc<gpui::Image>> {
        let bytes = page::picture(name)?;
        let picture = gpui::Image::from_bytes(gpui::ImageFormat::Webp, bytes.to_vec());
        Some(std::sync::Arc::new(picture))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_long_hint_ends_with_a_whole_sentence() {
        let text = "One two. Three four. Five.";
        assert_eq!(
            super::sentences(text, |text| text.len() < 22),
            "One two. Three four."
        );
        assert_eq!(super::sentences(text, |_| false), "One two.");
        assert_eq!(super::sentences("Only one", |_| false), "Only one");
    }
}
