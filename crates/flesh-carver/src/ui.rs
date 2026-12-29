//! The panels around the creature: the tools on the left, the file on top, the settings on
//! the right ([`side`]), and what the tool in hand does at the bottom.
//!
//! They show a [`Desk`] and answer with [`Action`]s. They change nothing themselves.

use std::path::PathBuf;

use egui::{
    Align, Align2, Area, Button, Color32, Context, CornerRadius, FontId, Frame, Id, Layout, Margin,
    Order, Pos2, RichText, Sense, Slider, Stroke, Ui, Vec2, vec2,
};
use flesh_creature::Clay;
pub use flesh_viewport::desk::{Action, Desk};
use flesh_viewport::{
    Icon, Print, Tool, colors, commands,
    desk::{Saved, WHICH, command},
    export::{HERO, NORMAL, Parcel, SMALLER, TEXTURES},
    hand::CursorIcon,
    marks, plain,
    recovery::{Answer, Leftover},
    shelf,
};

use crate::{
    about, ball,
    paint::{self, paint},
    palette, side, timeline,
};

pub const PANEL: Color32 = paint::solid(colors::PANEL);
const RAISED: Color32 = paint::solid(colors::RAISED);
const EDGE: Color32 = paint::solid(colors::EDGE);
pub const OXBLOOD: Color32 = paint::solid(colors::OXBLOOD);
pub const BONE: Color32 = paint::solid(colors::BONE);
pub const DIM: Color32 = paint::solid(colors::DIM);
pub const SUNNY: Color32 = paint::solid(colors::OUT);
const ALARM: Color32 = paint::solid(colors::ALARM);

/// How far the panels stay from the edges of the window.
pub const GAP: f32 = 12.0;

pub fn set_look(context: &Context) {
    context.set_theme(egui::Theme::Dark);
    context.all_styles_mut(|style| {
        style.spacing.button_padding = vec2(10.0, 6.0);
        style.spacing.item_spacing = vec2(8.0, 8.0);
        style.spacing.slider_width = 170.0;
        style.interaction.selectable_labels = false;
        style.interaction.tooltip_delay = 0.3;
        for font in style.text_styles.values_mut() {
            font.size = font.size.max(13.0) + 1.0;
        }
        let visuals = &mut style.visuals;
        visuals.panel_fill = PANEL;
        visuals.window_fill = PANEL;
        visuals.window_stroke = Stroke::new(1.0, EDGE);
        visuals.extreme_bg_color = Color32::from_rgb(0x0D, 0x0F, 0x13);
        visuals.selection.bg_fill = OXBLOOD;
        visuals.selection.stroke = Stroke::new(1.0, BONE);
        visuals.slider_trailing_fill = true;
        let widgets = &mut visuals.widgets;
        widgets.noninteractive.fg_stroke.color = BONE;
        widgets.inactive.fg_stroke.color = BONE;
        widgets.inactive.weak_bg_fill = RAISED;
        widgets.inactive.bg_fill = EDGE;
        for (state, fill) in [
            (&mut widgets.hovered, EDGE),
            (&mut widgets.active, OXBLOOD),
            (&mut widgets.open, EDGE),
        ] {
            state.fg_stroke.color = BONE;
            state.weak_bg_fill = fill;
            state.bg_fill = fill;
            state.expansion = 0.0;
        }
    });
}

/// Whether a point of the window belongs to the panels and not to the creature.
pub fn covers(context: &Context, at: Pos2) -> bool {
    let layer = context.layer_id_at(at);
    layer.is_some_and(|layer| layer.order != Order::Background)
}

pub fn show(ui: &mut Ui, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    let context = ui.ctx().clone();
    let over_panel = context
        .pointer_latest_pos()
        .is_some_and(|at| covers(&context, at));
    let marks = marks::marks(desk, context.pixels_per_point(), !over_panel);
    paint(ui.painter(), &marks);
    if !over_panel {
        context.set_cursor_icon(shape(desk.cursor));
    }
    file_bar(&context, desk, actions);
    view_bar(&context, desk, actions);
    let ball_at = vec2(-GAP - side::room(&context), UNDER_FILE_BAR);
    ball::show(&context, desk, ball_at, actions);
    tool_bar(&context, desk, actions);
    tray(&context, desk, actions);
    side::show(&context, desk, actions);
    if let Some(choices) = desk.choices {
        chooser(&context, desk, choices, actions);
    }
    if let Some(order) = desk.order {
        exporting(&context, order, actions);
    }
    if let Some(print) = desk.print {
        printing(&context, print, actions);
    }
    if desk.asks_to_save {
        question(&context, desk, actions);
    } else if desk.asks_which {
        which(&context, desk, actions);
    }
    why(&context, desk, actions);
    palette::show(&context, desk, actions);
    about::show(&context);
}

/// The pointer in egui's words.
fn shape(cursor: CursorIcon) -> egui::CursorIcon {
    match cursor {
        CursorIcon::Default => egui::CursorIcon::Default,
        CursorIcon::Copy => egui::CursorIcon::Copy,
        CursorIcon::Alias => egui::CursorIcon::Alias,
        CursorIcon::Crosshair => egui::CursorIcon::Crosshair,
        CursorIcon::Grab => egui::CursorIcon::Grab,
        CursorIcon::Grabbing => egui::CursorIcon::Grabbing,
        CursorIcon::Move => egui::CursorIcon::Move,
        CursorIcon::NotAllowed => egui::CursorIcon::NotAllowed,
        CursorIcon::PointingHand => egui::CursorIcon::PointingHand,
        CursorIcon::ResizeHorizontal => egui::CursorIcon::ResizeHorizontal,
        CursorIcon::ResizeVertical => egui::CursorIcon::ResizeVertical,
        CursorIcon::ResizeNwSe => egui::CursorIcon::ResizeNwSe,
    }
}

pub fn panel() -> Frame {
    Frame::new()
        .fill(PANEL.gamma_multiply(0.94))
        .stroke(Stroke::new(1.0, EDGE))
        .corner_radius(10.0)
        .inner_margin(Margin::same(8))
}

fn file_bar(context: &Context, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    Area::new(Id::unique("file"))
        .anchor(Align2::LEFT_TOP, vec2(GAP, GAP))
        .show(context, |ui| {
            panel().show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .button("Creatures")
                        .on_hover_text("Start a new one or open another")
                        .clicked()
                    {
                        actions.push(Action::Choose);
                    }
                    let mut press = |button: Button<'_>, more: String, action| {
                        let button = ui
                            .add_enabled(desk.saved != Saved::Never, button)
                            .on_hover_text(more)
                            .on_disabled_hover_text("The demo arm cannot be saved");
                        if button.clicked() {
                            actions.push(action);
                        }
                    };
                    let command = command();
                    let mut save = Button::new("Save");
                    if matches!(desk.saved, Saved::No | Saved::Failed(_)) {
                        save = save.fill(OXBLOOD);
                    }
                    press(save, format!("{command}+S"), Action::Save);
                    let more = format!("Carry on under another name (Shift+{command}+S)");
                    press(Button::new("Save as"), more, Action::SaveAs);
                    let export = ui.menu_button("Export", |ui| {
                        for (in_layers, for_unreal, name, more) in [
                            (
                                false,
                                false,
                                "Whole creature",
                                "One file with everything in it",
                            ),
                            (
                                false,
                                true,
                                "For Unreal",
                                "One file to drop into Unreal, with nothing to set",
                            ),
                            (
                                true,
                                false,
                                "Bones and flesh apart",
                                "Two files on the same skeleton, for flesh that an engine \
                                 draws in its own way, like mist or slime",
                            ),
                        ] {
                            if ui.button(name).on_hover_text(more).clicked() {
                                actions.push(Action::AskToExport {
                                    in_layers,
                                    for_unreal,
                                });
                                ui.close();
                            }
                        }
                        let more =
                            "One closed solid, posed as it is now, with everything that shows";
                        let print = ui.button("For resin printing...");
                        if print.on_hover_text(more).clicked() {
                            actions.push(Action::AskToPrint);
                            ui.close();
                        }
                    });
                    export
                        .response
                        .on_hover_text("For Blender, game engines and 3D printers");
                    // A long one would push the rest under the next bar.
                    let name = egui::Label::new(RichText::new(desk.name).strong()).truncate();
                    ui.scope(|ui| {
                        ui.set_max_width(120.0);
                        ui.add(name);
                    });
                    let (text, color, more) = match desk.saved {
                        Saved::Yes => ("saved", DIM, "Everything is on disk"),
                        Saved::No => ("not saved", ALARM, "There are changes that only exist here"),
                        Saved::New => ("new", DIM, "It gets a file when you save it"),
                        Saved::Never => (
                            "just for play",
                            DIM,
                            "Nothing you do to the demo arm is saved",
                        ),
                        Saved::Failed(why) => ("NOT SAVED", ALARM, why),
                    };
                    ui.label(RichText::new(text).color(color))
                        .on_hover_text(more);
                    if !desk.notices.is_empty() {
                        let count = match desk.notices.len() {
                            1 => "1 thing is missing".to_owned(),
                            n => format!("{n} things are missing"),
                        };
                        ui.label(RichText::new(count).color(DIM))
                            .on_hover_text(desk.notices.join("\n"));
                    }
                });
            });
        });
}

fn view_bar(context: &Context, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    // In less, it would lie over the file bar with a long name in it.
    let is_wide = context.content_rect().width() >= 1100.0;
    let command = command();
    Area::new(Id::unique("view"))
        .anchor(Align2::RIGHT_TOP, vec2(-GAP, GAP))
        .show(context, |ui| {
            panel().show(ui, |ui| {
                ui.horizontal(|ui| {
                    record_button(ui, desk, is_wide, actions);
                    let mut press = |enabled, text: &str, more: String, action| {
                        let button = ui.add_enabled(enabled, Button::new(text));
                        if button.on_hover_text(more).clicked() {
                            actions.push(action);
                        }
                    };
                    let [keys, _] = commands::search_keys();
                    let find = format!("Find any tool or command ({})", keys.label());
                    press(true, "Find", find, Action::Search(true));
                    let undo = format!("{command}+Z");
                    let redo = format!("Shift+{command}+Z");
                    press(desk.can_undo, "Undo", undo, Action::Undo);
                    press(desk.can_redo, "Redo", redo, Action::Redo);
                    let whole = "Show the whole creature again (R)".to_owned();
                    if is_wide || desk.records.is_none() {
                        press(true, "Center", whole, Action::ResetView);
                    }
                    let bones = ui
                        .selectable_label(desk.show_bones, "Bones")
                        .on_hover_text("Show or hide the bones (B)");
                    if bones.clicked() {
                        actions.push(Action::ShowBones(!desk.show_bones));
                    }
                });
            });
        });
}

/// The space that the file bar takes, with the gaps around it.
pub const UNDER_FILE_BAR: f32 = 68.0;

/// How many tools stand side by side, so that none is ever below the edge of the window.
fn tools_abreast(window_height: f32) -> usize {
    let room = window_height - UNDER_FILE_BAR - GAP;
    // With the frame, the line and the mirror switch.
    let height = |abreast: usize| (Tool::ALL.len().div_ceil(abreast) + 1) as f32 * 40.0 + 30.0;
    (1..4).find(|n| height(*n) <= room).unwrap_or(4)
}

fn tool_bar(context: &Context, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    let id = Id::unique("tools");
    let size = || context.memory(|memory| memory.area_rect(id).map(|rect| rect.size()));
    let last_size = size();
    let abreast = tools_abreast(context.content_rect().height());
    Area::new(id)
        .anchor(Align2::LEFT_TOP, vec2(GAP, UNDER_FILE_BAR))
        .show(context, |ui| {
            panel().show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
                for row in Tool::ALL.chunks(abreast) {
                    ui.horizontal(|ui| {
                        for tool in row.iter().copied() {
                            let card = tool.card();
                            let button = tool_button(ui, card.label, &card.icon, tool == desk.tool);
                            if button
                                .on_hover_text(format!("{} ({})", card.hint, tool.key()))
                                .clicked()
                            {
                                actions.push(Action::Pick(tool));
                            }
                        }
                    });
                }
                // Not one more tool to pick.
                ui.scope(|ui| {
                    ui.set_max_width(64.0);
                    ui.separator();
                });
                mirror_switch(ui, desk, actions);
            });
        });
    // Like the tray: placed by its last size, it would cover the file bar.
    if size() != last_size {
        context.request_discard("the tool bar changed its size");
    }
}

/// A switch and not a tool: it stays on whichever tool is in hand.
fn mirror_switch(ui: &mut Ui, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    let icon = Icon {
        lines: &[
            &[[12.0, 2.0], [12.0, 6.0]],
            &[[12.0, 10.0], [12.0, 14.0]],
            &[[12.0, 18.0], [12.0, 22.0]],
            &[[8.0, 5.0], [2.0, 19.0], [8.0, 19.0], [8.0, 5.0]],
            &[[16.0, 5.0], [22.0, 19.0], [16.0, 19.0], [16.0, 5.0]],
        ],
        dots: &[],
    };
    let more = if !desk.can_mirror {
        "The demo arm has only one side. Start a new creature to use this."
    } else if desk.is_mirrored {
        "What you do on one side happens on the other too. Turn it off to change just one \
         side. (M)"
    } else {
        "Do the same on both sides of the body. (M)"
    };
    let button = tool_button(ui, "Mirror", &icon, desk.is_mirrored);
    if button.on_hover_text(more).clicked() {
        actions.push(Action::Mirror(!desk.is_mirrored));
    }
}

fn tool_button(ui: &mut Ui, label: &str, icon: &Icon, is_picked: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(64.0, 38.0), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::RadioButton, true, is_picked, label)
    });
    let fill = match (is_picked, response.hovered()) {
        (true, _) => OXBLOOD,
        (false, true) => RAISED,
        (false, false) => Color32::TRANSPARENT,
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(7), fill);
    let color = if is_picked || response.hovered() {
        BONE
    } else {
        DIM
    };
    let corner = rect.center_top() + vec2(-12.0, 2.0);
    let place = |at: &[f32; 2]| corner + Vec2::from(*at);
    for line in icon.lines {
        let points = line.iter().map(place).collect();
        painter.line(points, Stroke::new(2.0, color));
    }
    for dot in icon.dots {
        painter.circle_filled(place(dot), 2.8, color);
    }
    painter.text(
        rect.center_bottom() - vec2(0.0, 1.0),
        Align2::CENTER_BOTTOM,
        label,
        FontId::proportional(12.0),
        color,
    );
    response
}

/// What the tool in hand does, at the bottom between the tools and the settings.
fn tray(context: &Context, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    let id = Id::unique("tray");
    let size = || context.memory(|memory| memory.area_rect(id).map(|rect| rect.size()));
    let last_size = size();
    let window = context.content_rect();
    let abreast = tools_abreast(window.height()) as f32;
    let left = 2.0 * GAP + 18.0 + 66.0 * abreast;
    let right = side::room(context).max(110.0) + GAP;
    let room = window.width() - left - right;
    Area::new(id)
        .anchor(Align2::CENTER_BOTTOM, vec2(0.5 * (left - right), -GAP))
        .show(context, |ui| {
            // What the frames take.
            let most = if desk.timeline.is_some() {
                1100.0
            } else {
                620.0
            };
            ui.set_max_width((room - 30.0).min(most));
            if let Some(message) = desk.message {
                ui.vertical_centered(|ui| {
                    panel().show(ui, |ui| ui.label(RichText::new(message).color(ALARM)));
                });
            }
            let frame = panel().inner_margin(Margin::symmetric(14, 8));
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 4.0;
                if let Some(it) = &desk.timeline {
                    timeline::show(ui, desk, it, actions);
                    let hint = match it.keys.is_empty() {
                        true => {
                            "Click a frame on the line, then pose the creature. That makes a key."
                        }
                        false => {
                            "Posing makes a key at this frame. Drag a key to move it, with Alt to \
                             copy it."
                        }
                    };
                    ui.label(RichText::new(hint).color(DIM).size(12.0));
                    return;
                }
                if let Some(layer) = &desk.layer {
                    // Work on the wrong one is only noticed much later.
                    let text = match &desk.why_not_on_layer {
                        Some(why) => format!("{why}, so you can't work on it."),
                        None => format!("Working on {}", layer.label),
                    };
                    ui.label(RichText::new(text).strong());
                }
                ui.label(plain::hint(desk));
                ui.label(RichText::new(plain::view_hint(desk)).color(DIM).size(12.0));
            });
        });
    // It is placed by the size it had last, so after a change it has to be laid out again.
    if size() != last_size {
        context.request_discard("the tray changed its size");
    }
}

/// Records what the hand does. It stays red for as long as that goes on. Where there is little
/// room, only the search and the key start it.
fn record_button(ui: &mut Ui, desk: &Desk<'_>, is_wide: bool, actions: &mut Vec<Action>) {
    if !is_wide && desk.records.is_none() {
        return;
    }
    let (button, more) = match desk.records {
        None => (
            Button::new("Record"),
            "Write down what you do, to show Claude what is wrong. It has a copy of the \
             creature in it, and stays on this computer until you send it."
                .to_owned(),
        ),
        Some(marks) => {
            let text = match marks {
                _ if !is_wide => "Stop".to_owned(),
                0 => "Stop recording".to_owned(),
                1 => "Stop recording, 1 mark".to_owned(),
                n => format!("Stop recording, {n} marks"),
            };
            let button = Button::new(RichText::new(text).color(BONE)).fill(OXBLOOD);
            (button, "Press T when something sucks".to_owned())
        }
    };
    if ui.add(button).on_hover_text(more).clicked() {
        actions.push(Action::Record(desk.records.is_none()));
    }
}

/// One line for why the last mark sucks. Enter or a click elsewhere keeps it, and Escape
/// leaves the mark without a word.
fn why(context: &Context, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    let Some(mark) = desk.asks_why else {
        return;
    };
    let id = Id::unique("why").with(mark);
    let kept = context.data(|data| data.get_temp::<String>(id));
    let is_new = kept.is_none();
    let mut text = kept.unwrap_or_default();
    Area::new(Id::unique("why it sucks"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(context, |ui| {
            panel().show(ui, |ui| {
                let field = egui::TextEdit::singleline(&mut text)
                    .id(id)
                    .hint_text("What sucks? Enter to keep it")
                    .font(FontId::proportional(16.0))
                    .desired_width(380.0);
                let field = ui.add(field);
                if is_new {
                    field.request_focus();
                }
                if field.lost_focus() {
                    let is_dropped = ui.input(|input| input.key_pressed(egui::Key::Escape));
                    let text = if is_dropped { "" } else { &*text };
                    actions.push(Action::SayWhy(text.to_owned()));
                }
            });
        });
    context.data_mut(|data| data.insert_temp(id, text));
}

/// Asks before unsaved work is lost.
fn question(context: &Context, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    let modal = egui::Modal::new(Id::unique("question"))
        .frame(panel().inner_margin(Margin::same(24)))
        .backdrop_color(Color32::from_black_alpha(140));
    modal.show(context, |ui| {
        ui.set_width(380.0);
        let title = format!("Save {} first?", desk.name);
        ui.label(RichText::new(title).size(22.0).strong());
        ui.label(RichText::new("What you did since you last saved is gone otherwise.").color(DIM));
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let mut press = |button: Button<'_>, action| {
                if ui.add(button.min_size(vec2(0.0, 36.0))).clicked() {
                    actions.push(action);
                }
            };
            press(Button::new("Save").fill(OXBLOOD), Action::Save);
            press(Button::new("Don't save"), Action::Discard);
            press(Button::new("Keep working"), Action::KeepWorking);
        });
    });
}

/// Asks which creature to keep when the file was changed by something else.
fn which(context: &Context, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    let modal = egui::Modal::new(Id::unique("which"))
        .frame(panel().inner_margin(Margin::same(24)))
        .backdrop_color(Color32::from_black_alpha(140));
    modal.show(context, |ui| {
        ui.set_width(420.0);
        let title = format!("Which {} do you want?", desk.name);
        ui.label(RichText::new(title).size(22.0).strong());
        ui.label(RichText::new(WHICH).color(DIM));
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let mut press = |button: Button<'_>, action| {
                if ui.add(button.min_size(vec2(0.0, 36.0))).clicked() {
                    actions.push(action);
                }
            };
            press(
                Button::new("Take the file's").fill(OXBLOOD),
                Action::TakeTheirs,
            );
            press(Button::new("Keep mine"), Action::KeepMine);
            press(Button::new("Decide later"), Action::DecideLater);
        });
    });
}

/// Asks how fine the textures of an export should be.
fn exporting(context: &Context, mut order: Parcel, actions: &mut Vec<Action>) {
    let before = order;
    let modal = egui::Modal::new(Id::unique("exporting"))
        .frame(panel().inner_margin(Margin::same(24)))
        .backdrop_color(Color32::from_black_alpha(140));
    modal.show(context, |ui| {
        ui.set_width(380.0);
        let title = order.title();
        ui.label(RichText::new(title).size(22.0).strong());
        ui.label(RichText::new(TEXTURES).color(DIM));
        ui.add_space(10.0);
        ui.radio_value(&mut order.side, NORMAL, "4K textures, for most creatures");
        ui.radio_value(&mut order.side, HERO, "8K hero textures, for close-ups");
        let smaller =
            egui::CollapsingHeader::new("Smaller").default_open(SMALLER.contains(&before.side));
        smaller.show(ui, |ui| {
            for side in SMALLER {
                let text = format!("{}K textures, for crowds and small devices", side / 1024);
                ui.radio_value(&mut order.side, side, text);
            }
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let save = Button::new("Export").fill(OXBLOOD);
            if ui.add(save.min_size(vec2(0.0, 36.0))).clicked() {
                actions.push(Action::Export(true));
            }
            let stop = Button::new("Keep working");
            if ui.add(stop.min_size(vec2(0.0, 36.0))).clicked() {
                actions.push(Action::Export(false));
            }
        });
    });
    if order != before {
        // Before anything that was pressed.
        actions.insert(0, Action::SetExport(order));
    }
}

/// Asks how large and how hollow a print should be.
fn printing(context: &Context, mut print: Print, actions: &mut Vec<Action>) {
    let before = print;
    let modal = egui::Modal::new(Id::unique("printing"))
        .frame(panel().inner_margin(Margin::same(24)))
        .backdrop_color(Color32::from_black_alpha(140));
    modal.show(context, |ui| {
        ui.set_width(380.0);
        ui.label(RichText::new("Print it in resin").size(22.0).strong());
        let more = "One closed solid in the pose it is in now. Supports are up to your slicer.";
        ui.label(RichText::new(more).color(DIM));
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.label("Longest side");
            let size = Slider::new(&mut print.size, 20.0..=400.0).logarithmic(true);
            ui.add(size.suffix(" mm").fixed_decimals(0));
        });
        let mut is_hollow = print.wall.is_some();
        ui.checkbox(&mut is_hollow, "Hollow, with holes to drain it");
        let wall = print.wall.unwrap_or(Print::WALL);
        print.wall = is_hollow.then_some(wall);
        if let Some(wall) = &mut print.wall {
            ui.horizontal(|ui| {
                ui.label("Walls");
                let slider = Slider::new(wall, 1.0..=5.0);
                ui.add(slider.suffix(" mm").fixed_decimals(1));
            });
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let save = Button::new("Save .stl").fill(OXBLOOD);
            if ui.add(save.min_size(vec2(0.0, 36.0))).clicked() {
                actions.push(Action::Print(true));
            }
            let stop = Button::new("Keep working");
            if ui.add(stop.min_size(vec2(0.0, 36.0))).clicked() {
                actions.push(Action::Print(false));
            }
        });
    });
    if print != before {
        // Before anything that was pressed.
        actions.insert(0, Action::SetPrint(print));
    }
}

/// Offers what a crash left behind.
pub fn offer(context: &Context, leftover: &Leftover) -> Option<Answer> {
    let mut answer = None;
    let modal = egui::Modal::new(Id::unique("recovery"))
        .frame(panel().inner_margin(Margin::same(24)))
        .backdrop_color(egui::Color32::from_black_alpha(140));
    modal.show(context, |ui| {
        ui.set_width(400.0);
        let name = shelf::name(&leftover.work.path);
        let title = format!("Bring back {name}?");
        ui.label(RichText::new(title).size(22.0).strong());
        let told = format!(
            "Flesh Carver stopped before you saved. This is your work from {}.",
            leftover.ago()
        );
        ui.label(RichText::new(told).color(DIM));
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let mut press = |button: Button<'_>, choice| {
                if ui.add(button.min_size(vec2(0.0, 36.0))).clicked() {
                    answer = Some(choice);
                }
            };
            press(
                Button::new("Bring it back").fill(OXBLOOD),
                Answer::BringBack,
            );
            press(Button::new("Throw it away"), Answer::ThrowAway);
            press(Button::new("Ask me later"), Answer::Later);
        });
    });
    answer
}

fn chooser(context: &Context, desk: &Desk<'_>, choices: &[PathBuf], actions: &mut Vec<Action>) {
    let frame = panel().inner_margin(Margin::same(24));
    let modal = egui::Modal::new(Id::unique("chooser"))
        .frame(frame)
        .backdrop_color(Color32::from_black_alpha(110));
    let shown = modal.show(context, |ui| {
        ui.set_width(380.0);
        ui.horizontal(|ui| {
            about::picture(ui, 64.0);
            ui.vertical(|ui| {
                ui.add_space(6.0);
                ui.label(RichText::new("Flesh Carver").size(28.0).strong());
                ui.label(RichText::new("What are we making?").color(DIM));
            });
        });
        ui.add_space(6.0);
        let wide = |ui: &mut Ui, text: RichText, fill: Color32| {
            let button = Button::new(text).fill(fill);
            ui.add_sized([ui.available_width(), 44.0], button).clicked()
        };
        if wide(ui, RichText::new("New creature").size(18.0), OXBLOOD) {
            actions.push(Action::New(Clay::Torso));
        }
        if wide(ui, RichText::new("Start from a ball of clay"), RAISED) {
            actions.push(Action::New(Clay::Ball));
        }
        if !choices.is_empty() {
            ui.add_space(6.0);
            ui.label(RichText::new("Carry on with").color(DIM));
            egui::ScrollArea::vertical()
                .max_height(200.0)
                .show(ui, |ui| {
                    for path in choices {
                        let button = Button::new(shelf::name(path));
                        let size = [ui.available_width(), 32.0];
                        if ui.add_sized(size, button).clicked() {
                            actions.push(Action::Open(path.clone()));
                        }
                    }
                });
            ui.add_space(6.0);
        }
        if wide(ui, RichText::new("Open a file"), RAISED) {
            actions.push(Action::Browse);
        }
        if wide(ui, RichText::new("Try the sample arm"), RAISED) {
            actions.push(Action::Demo);
        }
        if let Some(message) = desk.message {
            ui.label(RichText::new(message).color(ALARM));
        }
        ui.horizontal(|ui| {
            if ui.button("About").clicked() {
                about::open(context);
            }
            if desk.can_go_back {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    if ui.button("Never mind").clicked() {
                        actions.push(Action::GoBack);
                    }
                });
            }
        });
    });
    let outside = shown.backdrop_response.clicked();
    if desk.can_go_back && outside && !about::is_open(context) {
        actions.push(Action::GoBack);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tools_stand_in_more_columns_in_a_low_window() {
        assert_eq!(tools_abreast(960.0), 1);
        // One column of 20 tools needs 950.
        assert_eq!(tools_abreast(800.0), 2);
        // Full HD at 150%, less the title and task bars.
        assert_eq!(tools_abreast(640.0), 2);
        assert_eq!(tools_abreast(560.0), 2);
    }
}
