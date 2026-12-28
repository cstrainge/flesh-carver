//! The panel on the right with the [settings](crate::settings) of the tool in hand and of
//! what is selected.

use egui::{
    Area, Atom, Button, Context, Id, Layout, Margin, Rect, RichText, ScrollArea, Slider, Ui, pos2,
    vec2,
};

use flesh_viewport::{
    colors,
    settings::{self, Own, Setting, Slide},
};

use crate::{
    expressions, limits, masks, naming,
    paint::solid,
    ui::{Action, DIM, Desk, GAP, UNDER_FILE_BAR, panel},
};

const FOLDED: &str = "the settings are folded away";
/// What the frame takes on both sides.
const FRAME: f32 = 2.0 * 12.0 + 2.0;

const POINTED_AT: &str = "the setting that was searched for";
/// How long it stays marked, in seconds.
const POINT_SECONDS: f64 = 2.5;

/// Shows the panel, and marks the setting with this name in it, such as "Sculpt: Size".
pub fn point_at(context: &Context, setting: &str) {
    fold(context, false);
    let until = context.input(|input| input.time) + POINT_SECONDS;
    let mark = (setting.to_owned(), until);
    context.data_mut(|data| data.insert_temp(Id::unique(POINTED_AT), mark));
}

/// Marks what was just drawn, if that is what was searched for.
fn mark(ui: &Ui, response: &egui::Response, group: &str, setting: &str) {
    let id = Id::unique(POINTED_AT);
    let Some((name, until)) = ui.data(|data| data.get_temp::<(String, f64)>(id)) else {
        return;
    };
    let left = until - ui.input(|input| input.time);
    if left <= 0.0 {
        ui.data_mut(|data| data.remove::<(String, f64)>(id));
    } else if name == format!("{group}: {setting}") {
        let rect = response.rect.expand(4.0);
        let stroke = egui::Stroke::new(2.0, solid(colors::AROUND));
        ui.painter()
            .rect_stroke(rect, 6.0, stroke, egui::StrokeKind::Inside);
        if left > POINT_SECONDS - 0.3 {
            response.scroll_to_me(None);
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(left));
    }
}

fn is_folded(context: &Context) -> bool {
    context.data(|data| data.get_temp(Id::unique(FOLDED)).unwrap_or(false))
}

pub fn fold(context: &Context, folds: bool) {
    context.data_mut(|data| data.insert_temp(Id::unique(FOLDED), folds));
    context.request_repaint();
}

/// How wide the panel is. In a narrow window it leaves more to the creature.
fn width(window: f32) -> f32 {
    (0.22 * window).clamp(224.0, 280.0)
}

/// How much of the right side of the window is taken, with the gap beside it.
pub fn room(context: &Context) -> f32 {
    if is_folded(context) {
        0.0
    } else {
        width(context.content_rect().width()) + GAP
    }
}

pub fn show(context: &Context, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    let window = context.content_rect();
    if is_folded(context) {
        Area::new(Id::unique("unfold"))
            .anchor(egui::Align2::RIGHT_BOTTOM, vec2(-GAP, -GAP))
            .show(context, |ui| {
                panel().show(ui, |ui| {
                    if ui
                        .button("Settings")
                        .on_hover_text("Show the settings again")
                        .clicked()
                    {
                        fold(context, false);
                    }
                });
            });
        return;
    }
    let size = vec2(
        width(window.width()),
        window.height() - UNDER_FILE_BAR - GAP,
    );
    let corner = pos2(window.right() - GAP - size.x, window.top() + UNDER_FILE_BAR);
    Area::new(Id::unique("settings"))
        .fixed_pos(corner)
        .constrain_to(Rect::from_min_size(corner, size))
        .show(context, |ui| {
            panel().inner_margin(Margin::same(12)).show(ui, |ui| {
                ui.set_width(size.x - FRAME);
                ui.set_height(size.y - FRAME);
                // Always in sight, so that it shows when there is more below.
                ui.spacing_mut().scroll = egui::style::ScrollStyle::thin();
                // Another tool starts at the top again.
                ScrollArea::vertical()
                    .id_salt(desk.tool.card().label)
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        for (i, group) in settings::groups(desk).iter().enumerate() {
                            if i > 0 {
                                ui.add_space(4.0);
                                ui.separator();
                                ui.add_space(4.0);
                            }
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&group.title).size(16.0).strong());
                                if i == 0 {
                                    fold_button(ui);
                                }
                            });
                            for setting in &group.settings {
                                draw(ui, &group.title, setting, desk, actions);
                            }
                        }
                    });
            });
        });
}

fn fold_button(ui: &mut Ui) {
    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
        let button = Button::new(RichText::new("Hide").size(12.5).color(DIM)).frame(false);
        let more = "Fold the settings away for more room";
        if ui.add(button).on_hover_text(more).clicked() {
            fold(ui.ctx(), true);
        }
    });
}

fn draw(ui: &mut Ui, title: &str, setting: &Setting, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    match setting {
        // Only for windows that draw nothing of their own.
        Setting::Heading(label, color) => {
            ui.label(RichText::new(*label).color(solid(*color)));
        }
        Setting::Hint(text) => {
            ui.label(RichText::new(text).color(DIM));
        }
        Setting::Slide(slide) => {
            if let Some(value) = turn(ui, title, slide, actions) {
                actions.push((slide.act)(value));
            }
        }
        Setting::Choice { label, options } => {
            ui.label(RichText::new(*label).color(DIM));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                for option in options {
                    let choice = ui.selectable_label(option.is_on, &option.label);
                    if with_more(choice, &option.more).clicked() {
                        actions.push(option.act.clone());
                    }
                }
            });
        }
        Setting::Pairs { label, rows } => {
            ui.label(RichText::new(*label).color(DIM));
            let gap = 4.0;
            ui.spacing_mut().item_spacing = vec2(gap, gap);
            let wide = 0.5 * (ui.available_width() - gap);
            for row in rows {
                ui.horizontal(|ui| {
                    for option in row {
                        // Its color goes in the gap before its name.
                        let atoms = ("     ", &*option.label, Atom::grow());
                        let shown = Button::selectable(option.is_on, atoms);
                        let shown = ui.add(shown.min_size(vec2(wide, 26.0)));
                        if let Some(color) = option.color {
                            let at = shown.rect.left_center() + vec2(14.0, 0.0);
                            ui.painter().circle_filled(at, 5.0, solid(color));
                        }
                        if with_more(shown, &option.more).clicked() {
                            actions.push(option.act.clone());
                        }
                    }
                });
            }
        }
        Setting::Switch {
            label,
            more,
            is_on,
            act,
        } => {
            let mut is_on = *is_on;
            let switch = ui.checkbox(&mut is_on, *label);
            if with_more(switch, more).changed() {
                actions.push(act(is_on));
            }
        }
        Setting::Text {
            label,
            more,
            value,
            act,
        } => {
            ui.horizontal(|ui| {
                ui.label(*label);
                let id = Id::unique("typed").with((title, label));
                // What is being typed stays until it is done.
                let typed = ui.data(|data| data.get_temp::<String>(id));
                let mut text = typed.unwrap_or_else(|| value.clone());
                let field = egui::TextEdit::singleline(&mut text).id(id);
                let field = ui.add(field.desired_width(f32::INFINITY));
                mark(ui, &field, title, label);
                if field.has_focus() {
                    ui.data_mut(|data| data.insert_temp(id, text));
                } else if field.lost_focus() {
                    ui.data_mut(|data| data.remove_temp::<String>(id));
                    if text != *value && !ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                        actions.push(act(text));
                    }
                }
                with_more(field, more);
            });
        }
        Setting::Buttons(buttons) => {
            ui.horizontal_wrapped(|ui| {
                for button in buttons {
                    let shown = Button::new(&button.label).selected(button.is_on);
                    let shown = ui.add_enabled(button.why_not.is_none(), shown);
                    let shown = shown.on_disabled_hover_text(button.why_not.unwrap_or_default());
                    if with_more(shown, &button.more).clicked() {
                        actions.push(button.act.clone());
                    }
                }
            });
        }
        Setting::Colors { colors, act } => {
            let mut values: Vec<_> = colors.iter().map(|(_, color)| *color).collect();
            let mut has_changed = false;
            ui.horizontal_wrapped(|ui| {
                for ((label, _), value) in colors.iter().zip(&mut values) {
                    let button = ui.color_edit_button_rgb(value);
                    mark(ui, &button, title, label);
                    has_changed |= button.changed();
                    ui.label(*label);
                }
            });
            if has_changed {
                actions.push(act(&values));
            }
        }
        Setting::Own(own) => {
            let show = match own {
                Own::Limits => limits::settings,
                Own::Lock => limits::lock,
                Own::GroupLock => limits::group_lock,
                Own::Masks => masks::list,
                Own::SliderForm => naming::form,
                Own::NewExpression => expressions::new,
                Own::ExpressionName => expressions::name,
            };
            ui.horizontal_wrapped(|ui| show(ui, desk, actions));
        }
    }
}

fn with_more(response: egui::Response, more: &str) -> egui::Response {
    if more.is_empty() {
        response
    } else {
        response.on_hover_text(more)
    }
}

/// A slider under its name, as wide as the panel. Returns the value if it moved.
fn turn(ui: &mut Ui, title: &str, slide: &Slide, actions: &mut Vec<Action>) -> Option<f32> {
    let mut value = slide.value;
    let shown = ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.horizontal(|ui| {
            ui.label(&slide.label);
            let beside = match slide.ends {
                Some([low, high]) => format!("{low} to {high}"),
                None if slide.counts => format!("{:.0}", slide.value),
                None => String::new(),
            };
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                if !beside.is_empty() {
                    ui.label(RichText::new(beside).color(DIM));
                }
                if !slide.menu.is_empty() {
                    ui.menu_button("...", |ui| {
                        for press in &slide.menu {
                            let button = ui.button(&press.label);
                            if with_more(button, &press.more).clicked() {
                                actions.push(press.act.clone());
                                ui.close();
                            }
                        }
                    });
                }
            });
        });
        ui.spacing_mut().slider_width = ui.available_width();
        let [low, high] = slide.range;
        let mut slider = Slider::new(&mut value, low..=high)
            .logarithmic(slide.is_logarithmic)
            // What has a middle does not fill up from one end.
            .trailing_fill(low >= 0.0)
            .show_value(false);
        if slide.counts {
            slider = slider.integer();
        }
        ui.add(slider)
    });
    mark(ui, &shown.response, title, &slide.label);
    with_more(shown.inner, &slide.more)
        .changed()
        .then_some(value)
}
