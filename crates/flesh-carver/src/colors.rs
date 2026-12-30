//! Picking a color: a square for how strong and how bright it is, and a bar for its hue.

use std::{cell::Cell, rc::Rc};

use flesh_viewport::{
    base_clay,
    colors::{BONE, Color, DIM, EDGE, PANEL},
    desk::Action,
    plain,
    prefs::Preference,
    settings::{Group, Setting},
};
use gpui::{
    AnyElement, Bounds, Context, Hsla, MouseButton, MouseDownEvent, Pixels, Point, SharedString,
    Window, canvas, div, hsla, linear_color_stop, linear_gradient, prelude::*, px, relative,
};

use crate::{paint::color as tint, window::Shell};

/// The color that is open to be changed.
pub struct Picker {
    of: Of,
    /// Its hue, how strong and how bright it is, from 0 to 1. Kept here, because gray has no
    /// hue to find again.
    shade: [f32; 3],
    /// What that looks like, as the creature keeps it.
    color: [f32; 3],
    held: Option<(Part, Bounds<Pixels>)>,
}

/// What has the color.
#[derive(Clone, PartialEq)]
enum Of {
    /// A setting, with the name of its group and its own.
    Setting([String; 2]),
    /// All clay that nobody has painted.
    BaseClay,
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Square,
    Bar,
}

impl Picker {
    pub fn base_clay(clay: [u8; 3]) -> Self {
        let color = base_clay::linear(clay).to_array();
        Self {
            of: Of::BaseClay,
            shade: shade(color),
            color,
            held: None,
        }
    }

    pub fn is_held(&self) -> bool {
        self.held.is_some()
    }
}

impl Shell {
    pub fn colors(
        &self,
        id: &str,
        group: &Group,
        colors: &[(&'static str, [f32; 3])],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = |label: &str| {
            let picker = self.side.picker.as_ref();
            let is_it = |of: &Of| matches!(of, Of::Setting([title, own]) if *title == group.title && own == label);
            picker.filter(|picker| is_it(&picker.of))
        };
        let swatches = colors.iter().map(|(label, color)| {
            let names = [group.title.clone(), (*label).to_owned()];
            let is_open = open(label).is_some();
            let color = *color;
            div()
                .id(SharedString::from(format!("{id} {label}")))
                .flex()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .child(
                    div()
                        .size(px(26.0))
                        .rounded(px(7.0))
                        .border_2()
                        .border_color(tint(if is_open { BONE } else { EDGE }))
                        .bg(tint(shown(color))),
                )
                .child(*label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.side.picker = (!is_open).then(|| Picker {
                        of: Of::Setting(names.clone()),
                        shade: shade(color),
                        color,
                        held: None,
                    });
                    cx.notify();
                }))
        });
        let swatches: Vec<_> = swatches.collect();
        let picker = colors
            .iter()
            .find_map(|(label, color)| Some((open(label)?, *color)));
        let picker = picker.map(|(picker, color)| {
            // Something else, such as undo, may have changed it.
            let is_same = picker
                .color
                .iter()
                .zip(color)
                .all(|(a, b)| (a - b).abs() < 0.01);
            let shade = if is_same { picker.shade } else { shade(color) };
            let picker = self.picker(shade, cx);
            let how = "Drag to pick. Click the color again to close.";
            let how = div().text_size(px(12.0)).text_color(tint(DIM)).child(how);
            picker.child(how)
        });
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().flex().flex_wrap().gap_3().children(swatches))
            .children(picker)
            .into_any_element()
    }

    /// To pick the color of clay that nobody has painted.
    pub fn base_clay_picker(
        &self,
        clay: [u8; 3],
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        // The hue of gray and of black is only known from before, unless undo or a ready one
        // changed the color since.
        let picker = self.side.picker.as_ref();
        let same = picker.filter(|picker| picker.of == Of::BaseClay && picked(picker) == clay);
        let shade = same.map_or_else(
            || shade(base_clay::linear(clay).to_array()),
            |picker| picker.shade,
        );
        self.picker(shade, cx)
    }

    fn picker(&self, [hue, strong, bright]: [f32; 3], cx: &mut Context<Self>) -> gpui::Div {
        const DOT: f32 = 14.0;
        let clear = |color: Hsla| Hsla { a: 0.0, ..color };
        let fade = |angle, from: Hsla, to: Hsla| {
            let layer = div().absolute().size_full().rounded(px(7.0));
            layer.bg(linear_gradient(
                angle,
                linear_color_stop(from, 0.0),
                linear_color_stop(to, 1.0),
            ))
        };
        let [white, black] = [hsla(0.0, 0.0, 1.0, 1.0), hsla(0.0, 0.0, 0.0, 1.0)];
        let dot = || {
            div()
                .absolute()
                .size(px(DOT))
                .rounded_full()
                .border_2()
                .border_color(tint(BONE))
        };
        // Half a dot off at each side, so that it never leaves the field.
        let room = || {
            div()
                .absolute()
                .left_0()
                .top_0()
                .right(px(DOT))
                .bottom(px(DOT))
        };
        let square = div()
            .relative()
            .h(px(130.0))
            .child(fade(90.0, white, hsla(hue, 1.0, 0.5, 1.0)))
            .child(fade(180.0, clear(black), black))
            .child(
                room().child(
                    dot()
                        .left(relative(strong))
                        .top(relative(1.0 - bright))
                        .bg(tint(shown(linear([hue, strong, bright])))),
                ),
            );
        let hues = (0..6).map(|i| {
            let [from, to] = [i, i + 1].map(|i| hsla(i as f32 / 6.0, 1.0, 0.5, 1.0));
            div().flex_1().h_full().bg(linear_gradient(
                90.0,
                linear_color_stop(from, 0.0),
                linear_color_stop(to, 1.0),
            ))
        });
        let bar = div()
            .relative()
            .h(px(DOT))
            .child(div().absolute().size_full().flex().children(hues))
            .child(room().child(dot().left(relative(hue)).bg(hsla(hue, 1.0, 0.5, 1.0))));
        let held = |part: Part, field: gpui::Div| {
            let area: Rc<Cell<Bounds<Pixels>>> = Rc::default();
            let placed = area.clone();
            field
                .child(
                    canvas(move |bounds, _, _| placed.set(bounds), |_, _, _, _| {})
                        .absolute()
                        .size_full(),
                )
                .cursor_crosshair()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        if let Some(picker) = &mut this.side.picker {
                            picker.shade = [hue, strong, bright];
                            picker.held = Some((part, area.get()));
                        }
                        this.pull_color(event.position, window, cx);
                    }),
                )
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_2()
            .rounded(px(9.0))
            .border_1()
            .border_color(tint(EDGE))
            .bg(tint(PANEL))
            .child(held(Part::Square, square))
            .child(held(Part::Bar, bar))
    }

    /// Goes on picking. Returns whether a color is held at all.
    pub fn pull_color(
        &mut self,
        to: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        const HALF: f32 = 7.0;
        let Some(picker) = &mut self.side.picker else {
            return false;
        };
        let Some((part, area)) = picker.held else {
            return false;
        };
        let share = |at: Pixels, start: Pixels, long: Pixels| {
            let long = (f32::from(long) - 2.0 * HALF).max(1.0);
            ((f32::from(at - start) - HALF) / long).clamp(0.0, 1.0)
        };
        let across = share(to.x, area.left(), area.size.width);
        match part {
            Part::Square => {
                picker.shade[1] = across;
                picker.shade[2] = 1.0 - share(to.y, area.top(), area.size.height);
            }
            Part::Bar => picker.shade[0] = across,
        }
        picker.color = linear(picker.shade);
        let color = picker.color;
        let action = match picker.of.clone() {
            Of::BaseClay => Some(Action::Prefer(Preference::Clay(shown(color).rgb))),
            Of::Setting(names) => self.picked_setting(&names, color),
        };
        self.app.answer(action.into_iter().collect(), None, true);
        self.follow(window, cx);
        cx.notify();
        true
    }

    /// What gives a setting this color.
    fn picked_setting(&self, names: &[String; 2], color: [f32; 3]) -> Option<Action> {
        // The settings are made anew each time, so it is looked up by its name.
        let groups = plain::groups(&self.app.desk());
        let group = groups.iter().find(|group| group.title == names[0]);
        group.and_then(|group| {
            group.settings.iter().find_map(|setting| {
                let Setting::Colors { colors, act } = setting else {
                    return None;
                };
                let at = colors.iter().position(|(label, _)| *label == names[1])?;
                let mut all: Vec<_> = colors.iter().map(|(_, color)| *color).collect();
                all[at] = color;
                Some(act(&all))
            })
        })
    }

    pub fn drop_color(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let picker = self.side.picker.as_mut();
        if picker.and_then(|picker| picker.held.take()).is_none() {
            return false;
        }
        self.app.answer(Vec::new(), None, false);
        self.follow(window, cx);
        cx.notify();
        true
    }
}

/// The color that was picked, as on the screen.
fn picked(picker: &Picker) -> [u8; 3] {
    shown(picker.color).rgb
}

fn shown(color: [f32; 3]) -> Color {
    Color {
        rgb: color.map(|part| (255.0 * to_screen(part)).round() as u8),
        strength: 1.0,
    }
}

fn to_screen(part: f32) -> f32 {
    let part = part.clamp(0.0, 1.0);
    if part <= 0.003_130_8 {
        12.92 * part
    } else {
        1.055 * part.powf(1.0 / 2.4) - 0.055
    }
}

fn from_screen(part: f32) -> f32 {
    if part <= 0.040_45 {
        part / 12.92
    } else {
        ((part + 0.055) / 1.055).powf(2.4)
    }
}

/// The color with this hue, strength and brightness, as the creature keeps it.
fn linear([hue, strong, bright]: [f32; 3]) -> [f32; 3] {
    [5.0, 3.0, 1.0].map(|start: f32| {
        let at = (start + 6.0 * hue) % 6.0;
        let away = at.min(4.0 - at).clamp(0.0, 1.0);
        from_screen(bright - bright * strong * away)
    })
}

fn shade(color: [f32; 3]) -> [f32; 3] {
    let [red, green, blue] = color.map(to_screen);
    let bright = red.max(green).max(blue);
    let range = bright - red.min(green).min(blue);
    if range <= 0.0 {
        return [0.0, 0.0, bright];
    }
    let hue = if bright == red {
        (green - blue) / range
    } else if bright == green {
        2.0 + (blue - red) / range
    } else {
        4.0 + (red - green) / range
    };
    [(hue / 6.0).rem_euclid(1.0), range / bright, bright]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_color_stays_the_same_when_it_is_only_looked_at() {
        for color in [
            [0.2, 0.02, 0.03],
            [0.0, 0.5, 1.0],
            [0.3, 0.3, 0.3],
            [0.9, 0.8, 0.1],
            [0.0; 3],
        ] {
            let again = linear(shade(color));
            let off = color.iter().zip(again).map(|(a, b)| (a - b).abs());
            assert!(off.fold(0.0, f32::max) < 1e-3, "{color:?} {again:?}");
        }
    }
}
