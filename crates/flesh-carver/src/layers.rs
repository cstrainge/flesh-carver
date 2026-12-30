//! The edit layers, at the bottom of the right side whatever tab is open above them. That is
//! where people look for them who know them from painting programs, so they are there before
//! the first one is made.

use flesh_creature::EditLayer;
use flesh_viewport::{
    Icon, OwnSlider,
    colors::{BONE, DIM, EDGE, OXBLOOD, PANEL, RAISED},
    desk::{Action, Desk},
    plain,
    settings::{Press, Setting},
};
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, SharedString, Stateful, div, prelude::*, px,
};

use crate::{
    look::{self, DEEP, with_tip},
    paint::color as tint,
    rooms::Rooms,
    window::Shell,
};

/// The name of the group in the app's settings, and what folds under it.
pub const TITLE: &str = "Edit layers";

/// How far apart the rows are.
const ROW: f32 = 34.0;

const EYE: Icon = Icon {
    lines: &[&[
        [2.0, 12.0],
        [7.0, 7.2],
        [12.0, 5.6],
        [17.0, 7.2],
        [22.0, 12.0],
        [17.0, 16.8],
        [12.0, 18.4],
        [7.0, 16.8],
        [2.0, 12.0],
    ]],
    dots: &[[12.0, 12.0]],
};
const SHUT_EYE: Icon = Icon {
    lines: &[
        [
            [2.0, 10.0],
            [7.0, 14.2],
            [12.0, 15.6],
            [17.0, 14.2],
            [22.0, 10.0],
        ]
        .as_slice(),
        &[[6.0, 14.0], [4.2, 17.4]],
        &[[12.0, 15.6], [12.0, 19.4]],
        &[[18.0, 14.0], [19.8, 17.4]],
    ],
    dots: &[],
};
const LOCK: Icon = Icon {
    lines: &[
        [
            [5.0, 11.0],
            [19.0, 11.0],
            [19.0, 21.0],
            [5.0, 21.0],
            [5.0, 11.0],
        ]
        .as_slice(),
        &[
            [8.0, 11.0],
            [8.0, 6.5],
            [10.0, 4.0],
            [14.0, 4.0],
            [16.0, 6.5],
            [16.0, 11.0],
        ],
    ],
    dots: &[],
};
const MORE: Icon = Icon {
    lines: &[],
    dots: &[[5.0, 12.0], [12.0, 12.0], [19.0, 12.0]],
};

fn small(id: String, icon: Icon, color: flesh_viewport::colors::Color) -> Stateful<gpui::Div> {
    div()
        .id(SharedString::from(id))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(28.0))
        .rounded(px(6.0))
        .cursor_pointer()
        .hover(|style| style.bg(tint(EDGE)))
        .child(look::icon(icon, 18.0, color))
}

impl Shell {
    /// All edit layers, or nothing where there can be none.
    pub fn layers(
        &self,
        rooms: &Rooms,
        desk: &Desk<'_>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // While a slider or an expression is made, everything goes into that.
        if desk.shaping.is_some() || desk.shaped.is_some() || !desk.can_make_sliders {
            return None;
        }
        let is_folded = self.side.is_folded(TITLE);
        let in_hand = desk.layer.as_ref();
        let layers: Vec<_> = desk
            .sliders
            .iter()
            .rev()
            .filter_map(|layer| Some((layer, layer.layer?)))
            .collect();
        let title = match in_hand {
            Some(layer) if is_folded => format!("{TITLE}: {}", layer.label),
            _ => TITLE.to_owned(),
        };
        let title = div()
            .id("fold edit layers")
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap_2()
            .cursor_pointer()
            .font_weight(FontWeight::BOLD)
            .text_size(px(16.0))
            .child(div().min_w_0().truncate().child(title))
            .child(
                div()
                    .text_color(tint(DIM))
                    .child(if is_folded { "+" } else { "\u{2013}" }),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.side.turn_fold(TITLE);
                cx.notify();
            }));
        // At the bottom, so that it stays under the pointer while the list grows.
        let new = with_tip(
            look::button("new edit layer", false),
            "Everything but poses goes on it until you pick another, and you can hide all of that",
        )
        .child("+ New edit layer")
        .on_click(cx.listener(|this, _, window, cx| {
            this.act(Action::NewLayer, window, cx);
        }));
        let is_empty = layers.is_empty();
        let rows: Vec<_> = layers
            .iter()
            .map(|(layer, state)| self.layer(layer, *state, desk, cx))
            .collect();
        let bare = in_hand.is_none();
        let plain = self
            .layer_row("plain creature".into(), bare)
            .pl(px(32.0))
            .on_click(cx.listener(|this, _, window, cx| {
                this.act(Action::PickLayer(None), window, cx);
            }))
            .child("Plain creature");
        let plain = with_tip(
            plain,
            "What you do goes on the creature itself, and no edit layer hides it",
        );
        let most = ((rooms.window[1] - rooms.top - rooms.bottom) * 0.42 - 122.0).max(66.0);
        // Half a row at the edge shows that there is more.
        let most = match layers.len() as f32 * ROW - 2.0 > most {
            true => ((most / ROW - 0.5).floor().max(1.0) + 0.5) * ROW,
            false => most,
        };
        let list = div()
            .id("edit layers")
            .flex()
            .flex_col()
            .gap(px(2.0))
            .max_h(px(most))
            .overflow_y_scroll()
            .children(rows);
        let hint = is_empty.then(|| {
            div()
                .text_color(tint(DIM))
                .child("Sculpt on a new layer, and you can hide or fade all of that later.")
        });
        let is_lit = self.side.is_lit(TITLE);
        let all = div()
            .flex()
            .flex_none()
            .flex_col()
            .gap_2()
            .px_3()
            .py(px(10.0))
            .border_t_1()
            .border_color(tint(if is_lit { OXBLOOD } else { EDGE }))
            .bg(tint(PANEL))
            .child(title)
            .when(!is_folded, |all| {
                all.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(list)
                        .child(plain),
                )
                .children(hint)
                .child(new)
            });
        Some(all.into_any_element())
    }

    fn layer_row(&self, id: SharedString, is_on: bool) -> Stateful<gpui::Div> {
        div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.0))
            .h(px(32.0))
            .rounded(px(7.0))
            .cursor_pointer()
            .map(|row| match is_on {
                true => row.bg(tint(OXBLOOD)).font_weight(FontWeight::BOLD),
                false => row.bg(tint(DEEP)).hover(|style| style.bg(tint(RAISED))),
            })
    }

    fn layer(
        &self,
        layer: &OwnSlider,
        state: EditLayer,
        desk: &Desk<'_>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = layer.name.to_string();
        let label = &layer.label;
        let set = |is_hidden, is_locked| {
            let state = EditLayer {
                is_hidden,
                is_locked,
            };
            Action::SetLayer(name.clone(), state)
        };
        let press = |action: Action| {
            cx.listener(move |this, _: &ClickEvent, window, cx| {
                // Or the row under it would be picked too.
                cx.stop_propagation();
                this.act(action.clone(), window, cx);
            })
        };
        let is_in_hand = desk
            .layer
            .as_ref()
            .is_some_and(|other| other.name == layer.name);
        let color = if state.is_hidden { DIM } else { BONE };
        let eye = if state.is_hidden { SHUT_EYE } else { EYE };
        let eye = small(format!("eye {name}"), eye, color);
        let eye = with_tip(
            eye.on_click(press(set(!state.is_hidden, state.is_locked))),
            // It stays in sight after the click, so it has to be true then too.
            format!("Shows or hides all that is on {label}"),
        );
        let lock = state.is_locked.then(|| {
            let lock = small(format!("lock {name}"), LOCK, BONE);
            with_tip(
                lock.on_click(press(set(state.is_hidden, false))),
                format!("{label} is locked. Click to work on it again"),
            )
        });
        let strengths = plain::layer_strengths(desk);
        let slide = strengths.settings.iter().find_map(|setting| match setting {
            Setting::Slide(slide) if slide.label == name => Some(slide),
            _ => None,
        });
        let share = slide.map(|slide| {
            let track = self.track(&format!("strength {name}"), &strengths, slide, cx);
            with_tip(
                track
                    .flex_none()
                    .w(px(58.0))
                    .when(state.is_hidden, |track| track.opacity(0.35))
                    // What it is filled with is red too.
                    .when(is_in_hand, |track| track.rounded_full().bg(tint(DEEP))),
                match state.is_hidden {
                    true => format!("How much of {label} shows once it is not hidden any more"),
                    false => format!("How much of {label} shows"),
                },
            )
        });
        let more = small(format!("more {name}"), MORE, DIM);
        let opened = name.clone();
        let more = with_tip(
            more.on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.side.open_layer = Some((opened.clone(), event.position()));
                cx.notify();
            })),
            "Rename, lock, duplicate, merge or delete it",
        );
        let picked = name.clone();
        let said = if self.side.is_pulled(&strengths.title, &name) {
            format!("{:.0}%", 100.0 * layer.value)
        } else if layer.is_empty {
            format!("{label} (empty)")
        } else {
            label.clone()
        };
        let row = self
            .layer_row(SharedString::from(format!("edit layer {name}")), is_in_hand)
            .pr(px(2.0))
            .pl(px(2.0))
            .text_color(tint(color))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                // Whoever fades a layer goes on working where they were.
                if this.side.is_pulling() {
                    return;
                }
                let name = picked.clone();
                let action = match event.click_count() {
                    2 => Action::NameSlider(name),
                    _ => Action::PickLayer(Some(name)),
                };
                this.act(action, window, cx);
            }))
            .child(eye)
            .child(
                div()
                    .id(SharedString::from(format!("name {name}")))
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(said),
            )
            .children(lock)
            .children(share)
            .child(more);
        let form = (desk.naming == Some(&layer.name)).then(|| self.slider_form(desk, cx));
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(4.0))
            .child(row)
            .children(form)
            .into_any_element()
    }

    /// What else can be done with the layer whose dots were clicked. It lies over everything,
    /// so that no row moves away from the pointer.
    pub fn layer_menu(&self, rooms: &Rooms, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (name, at) = self.side.open_layer.as_ref()?;
        let desk = self.app.desk();
        let layer = desk.sliders.iter().find(|layer| layer.name == *name)?;
        let state = layer.layer?;
        let label = &layer.label;
        let mut menu = plain::layer_menu(layer);
        let (word, why) = match state.is_locked {
            true => ("Unlock", format!("Lets you work on {label} again")),
            false => ("Lock", format!("Keeps {label} from changing")),
        };
        let state = EditLayer {
            is_locked: !state.is_locked,
            ..state
        };
        menu.insert(
            1,
            Press::new(word, why, Action::SetLayer(name.clone(), state)),
        );
        let [x, y] = [at.x, at.y].map(f32::from);
        let [width, height] = rooms.window;
        let menu = div()
            .occlude()
            .absolute()
            .right(px((width - x - 14.0).max(8.0)))
            .map(|menu| match y > height * 0.5 {
                true => menu.bottom(px(height - y + 18.0)),
                false => menu.top(px(y + 18.0)),
            })
            .w(px(270.0))
            .p(px(8.0))
            .flex()
            .flex_col()
            .gap_2()
            .rounded(px(9.0))
            .border_1()
            .border_color(tint(EDGE))
            .bg(tint(PANEL))
            .shadow_lg()
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .truncate()
                    .child(label.clone()),
            )
            .child(self.presses(&format!("menu {name}"), &menu, cx));
        let behind = div()
            .id("behind the layer's menu")
            .absolute()
            .inset_0()
            .occlude()
            .on_any_mouse_down(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.side.open_layer = None;
                cx.notify();
            }))
            .child(menu);
        Some(behind.into_any_element())
    }
}
