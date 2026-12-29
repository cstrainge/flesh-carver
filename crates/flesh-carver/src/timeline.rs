//! The timeline at the bottom of the window, with the key poses of a move.

use egui::{Align2, Color32, DragValue, FontId, Id, Sense, Shape, Stroke, Ui, pos2, vec2};
use flesh_kernel::Move;
use flesh_viewport::desk::Timeline;

use crate::{
    masks::rename,
    ui::{Action, BONE, DIM, Desk, OXBLOOD, SUNNY},
};

/// How tall the line with the keys is.
const TALL: f32 = 44.0;
/// How wide it has to be for all buttons to fit in one row.
const WIDE: f32 = 680.0;
/// How far its ends stay from the edges, so that a key fits there.
const EDGE: f32 = 12.0;
/// How big a key is, from its middle.
const KEY: f32 = 7.0;
/// How close the pointer has to be to a key to grab it.
const REACH: f32 = 10.0;

pub fn show(ui: &mut Ui, desk: &Desk<'_>, timeline: &Timeline, actions: &mut Vec<Action>) {
    let is_narrow = ui.available_width() < WIDE;
    ui.horizontal(|ui| buttons(ui, desk, timeline, is_narrow, actions));
    if is_narrow {
        ui.horizontal(|ui| weight(ui, timeline, actions));
    }
    line(ui, desk, timeline, actions);
}

fn buttons(
    ui: &mut Ui,
    desk: &Desk<'_>,
    timeline: &Timeline,
    is_narrow: bool,
    actions: &mut Vec<Action>,
) {
    let label = if desk.is_playing { "Stop" } else { "Play" };
    let play = egui::Button::new(label).min_size(vec2(58.0, 0.0));
    if ui.add(play).on_hover_text("P").clicked() {
        actions.push(Action::Play);
    }
    let more = "Go back to the start when it is over, and on from there";
    let mut loops = timeline.loops;
    if ui
        .toggle_value(&mut loops, "Loop")
        .on_hover_text(more)
        .clicked()
    {
        actions.push(Action::LoopMove(loops));
    }
    if timeline.has_key() && !desk.is_playing {
        let more = "Take out the key at this frame (Delete)";
        if ui.button("Delete key").on_hover_text(more).clicked() {
            actions.push(Action::DeleteKey(timeline.frame.round() as u32));
        }
    } else {
        let more = "Keep how it stands at this frame (I). Posing it does that too";
        if ui.button("Set key").on_hover_text(more).clicked() {
            actions.push(Action::SetKey);
        }
    }
    if timeline.can_blink {
        let more = "Shut all eyes at this frame and open them again right after";
        if ui.button("Blink").on_hover_text(more).clicked() {
            actions.push(Action::Blink);
        }
    }
    if !is_narrow {
        weight(ui, timeline, actions);
    }
    let id = Id::unique("move length");
    let kept = ui.data(|data| data.get_temp::<u32>(id));
    let mut frames = kept.unwrap_or(timeline.frames);
    let seconds = frames as f32 / Move::RATE;
    let field = DragValue::new(&mut frames)
        .range(1..=Move::LONGEST)
        .suffix(" frames");
    let more = format!("How long it takes, {seconds:.2} seconds. Drag, or click to type");
    let field = ui.add(field).on_hover_text(more);
    if field.dragged() || field.has_focus() {
        // All of a drag is one step to undo.
        ui.data_mut(|data| data.insert_temp(id, frames));
    } else if kept.is_some() {
        ui.data_mut(|data| data.remove::<u32>(id));
        if frames != timeline.frames {
            actions.push(Action::MoveLength(frames));
        }
    }

    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if ui
            .button("Done")
            .on_hover_text("Close the timeline (N)")
            .clicked()
        {
            actions.push(Action::Animate(false));
        }
        ui.menu_button("Moves", |ui| {
            for name in &timeline.names {
                if ui
                    .selectable_label(*name == timeline.name, &**name)
                    .clicked()
                {
                    actions.push(Action::PickMove(name.to_string()));
                    ui.close();
                }
            }
            ui.separator();
            if ui.button("+ New move").clicked() {
                actions.push(Action::NewMove);
                ui.close();
            }
            let label = format!("Delete {}", timeline.name);
            let is_there = timeline.names.contains(&timeline.name);
            if ui.add_enabled(is_there, egui::Button::new(label)).clicked() {
                actions.push(Action::DeleteMove);
                ui.close();
            }
        });
        ui.scope(|ui| {
            ui.set_max_width(110.0);
            let id = Id::unique("move name").with(&*timeline.name);
            let more = "Click to rename. It is also the name in the creature's file.";
            if let Some(text) = rename(ui, id, &timeline.name, more, false) {
                actions.push(Action::NameMove(text));
            }
        });
    });
}

fn weight(ui: &mut Ui, timeline: &Timeline, actions: &mut Vec<Action>) {
    let mut shows = timeline.shows_weight;
    let more = "Show where its weight is, and a ghost where that wants the body to go";
    let toggle = ui.toggle_value(&mut shows, "Weight").on_hover_text(more);
    if toggle.clicked() {
        actions.push(Action::ShowWeight(shows));
    }
    if timeline.shows_weight && timeline.wants_elsewhere {
        let more = "Put the keys where the ghost is. Undo brings them back";
        if ui.button("Take it").on_hover_text(more).clicked() {
            actions.push(Action::TakeWeight);
        }
    }
}

/// A key that is being dragged, and where it is now.
#[derive(Clone, Copy)]
struct Held {
    from: u32,
    to: u32,
}

fn line(ui: &mut Ui, desk: &Desk<'_>, timeline: &Timeline, actions: &mut Vec<Action>) {
    let size = vec2(ui.available_width(), TALL);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let long = timeline.frames as f32;
    let place = |frame: f32| {
        let left = rect.left() + EDGE;
        left + (rect.width() - 2.0 * EDGE) * frame / long
    };
    let frame_at = |x: f32| {
        let part = (x - rect.left() - EDGE) / (rect.width() - 2.0 * EDGE);
        (part.clamp(0.0, 1.0) * long).round() as u32
    };
    let middle = rect.bottom() - 13.0;
    let key_at = |at: egui::Pos2| {
        let away = |key: &&u32| (place(**key as f32) - at.x).abs();
        let near = timeline.keys.iter();
        let near = near.min_by(|a, b| away(a).total_cmp(&away(b)))?;
        ((at.y - middle).abs() < REACH && away(&near) < REACH).then_some(*near)
    };

    let id = Id::unique("key in hand");
    let mut held = ui.data(|data| data.get_temp::<Held>(id));
    let copies = ui.input(|input| input.modifiers.alt);
    let origin = ui.input(|input| input.pointer.press_origin());
    if let Some(at) = response.interact_pointer_pos() {
        if response.drag_started() {
            // Where the press was, and not where the hand has got to since.
            held = origin.and_then(key_at).map(|from| Held { from, to: from });
        }
        match &mut held {
            Some(held) => held.to = frame_at(at.x),
            None if response.is_pointer_button_down_on() || response.clicked() => {
                let pressed = origin.filter(|_| !response.dragged()).and_then(key_at);
                let frame = pressed.unwrap_or_else(|| frame_at(at.x));
                if desk.is_playing || frame as f32 != timeline.frame {
                    actions.push(Action::GoToFrame(frame));
                }
            }
            None => {}
        }
    }
    if let Some(Held { from, to }) = held
        && response.drag_stopped()
    {
        held = None;
        if from != to {
            actions.push(Action::SlideKey { from, to, copies });
        }
    }
    ui.data_mut(|data| match held {
        Some(held) => {
            data.insert_temp(id, held);
        }
        None => {
            data.remove::<Held>(id);
        }
    });

    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, ui.visuals().extreme_bg_color);
    let step = steps(long / rect.width());
    for frame in (0..=timeline.frames).step_by(step as usize) {
        let x = place(frame as f32);
        let line = [pos2(x, rect.top() + 16.0), pos2(x, rect.bottom())];
        painter.line_segment(line, Stroke::new(1.0, DIM.gamma_multiply(0.4)));
        let font = FontId::proportional(11.0);
        let at = pos2(x, rect.top() + 2.0);
        painter.text(at, Align2::CENTER_TOP, frame, font, DIM);
    }
    if let Some(part) = timeline.worked_out {
        // Fills up while loose things are being worked out.
        let ends = [0.0, long * part].map(|frame| pos2(place(frame), rect.bottom() - 1.0));
        painter.line_segment(ends, Stroke::new(2.0, OXBLOOD));
    }
    let x = place(timeline.frame);
    let line = [pos2(x, rect.top()), pos2(x, rect.bottom())];
    painter.line_segment(line, Stroke::new(2.0, SUNNY));
    let hot = response.hover_pos().and_then(key_at);
    for key in &timeline.keys {
        let is_held = held.is_some_and(|held| held.from == *key);
        if !is_held || copies {
            let is_here = timeline.frame == *key as f32;
            let fill = if is_here || hot == Some(*key) {
                SUNNY
            } else {
                BONE
            };
            // One that leaves the body alone is smaller.
            let is_small = timeline.face_keys.contains(key);
            let size = if is_small { 0.6 * KEY } else { KEY };
            painter.add(diamond(place(*key as f32), middle, size, fill));
        }
    }
    if let Some(held) = held {
        let x = place(held.to as f32);
        painter.add(diamond(x, middle, KEY, OXBLOOD));
        let font = FontId::proportional(11.0);
        painter.text(
            pos2(x, rect.top() + 14.0),
            Align2::CENTER_TOP,
            held.to,
            font,
            BONE,
        );
    }
    if hot.is_some() && held.is_none() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
}

fn diamond(x: f32, y: f32, size: f32, fill: Color32) -> Shape {
    let points = [(0.0, -size), (size, 0.0), (0.0, size), (-size, 0.0)];
    let points = points.map(|(dx, dy)| pos2(x + dx, y + dy));
    Shape::convex_polygon(points.to_vec(), fill, Stroke::new(1.0, Color32::BLACK))
}

/// How many frames from one mark to the next, so that their numbers have room.
fn steps(frames_per_point: f32) -> u32 {
    let least = 34.0 * frames_per_point;
    let nice = [1, 2, 5, 10, 15, 30, 60, 150, 300, 600];
    let mut nice = nice.into_iter();
    nice.find(|step| *step as f32 >= least).unwrap_or(1500)
}
