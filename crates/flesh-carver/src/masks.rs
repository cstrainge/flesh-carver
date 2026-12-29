//! The list of masks in the panel on the right.

use egui::{Color32, Id, Sense, Ui, vec2};
use flesh_creature::MaskLabel;
use flesh_viewport::MASK_COLORS;

use crate::ui::{Action, Desk};

/// The masks to choose from, each with its color on the creature.
pub fn list(ui: &mut Ui, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    ui.vertical(|ui| {
        // The one on top comes first.
        for (i, mask) in desk.masks.iter().enumerate().rev() {
            ui.horizontal(|ui| {
                let [r, g, b] = MASK_COLORS[i % MASK_COLORS.len()];
                let (dot, _) = ui.allocate_exact_size(vec2(12.0, 28.0), Sense::hover());
                let color = Color32::from_rgb(r, g, b);
                ui.painter().circle_filled(dot.center(), 6.0, color);
                if mask.is_solid() {
                    let is_picked = desk.picked_mask == Some(i);
                    if ui.selectable_label(is_picked, "Solid clay").clicked() {
                        actions.push(Action::PickMask(i));
                    }
                } else if desk.picked_mask == Some(i) {
                    name(ui, i, &mask.name, actions);
                } else if ui.selectable_label(false, &*mask.name).clicked() {
                    actions.push(Action::PickMask(i));
                }
            });
        }
        let more = "Make another mask. Each one becomes a texture of its own.";
        if ui.button("+ New mask").on_hover_text(more).clicked() {
            ui.data_mut(|data| data.insert_temp(Id::unique(TO_NAME), true));
            actions.push(Action::AddMask);
        }
        let more = "Paint which clay keeps its shape when the creature moves.";
        if !desk.masks.iter().any(MaskLabel::is_solid)
            && ui.button("+ Solid clay").on_hover_text(more).clicked()
        {
            actions.push(Action::PickSolid);
        }
    });
}

/// Says that the next name shown is of a new mask.
const TO_NAME: &str = "mask to name";

/// The name of the mask in hand, to type another one.
fn name(ui: &mut Ui, mask: usize, old: &str, actions: &mut Vec<Action>) {
    let id = Id::unique("mask name").with((mask, old));
    let is_new = ui.data_mut(|data| data.remove_temp::<bool>(Id::unique(TO_NAME)));
    let more = "Click to rename. It is also the name of the texture.";
    if let Some(text) = rename(ui, id, old, more, is_new.is_some()) {
        actions.push(Action::RenameMask(mask, text));
    }
}

/// A field with a name to change. Returns another one when it was typed. `is_new` has it
/// typed over at once.
pub fn rename(ui: &mut Ui, id: Id, old: &str, more: &str, is_new: bool) -> Option<String> {
    let kept = ui.data(|data| data.get_temp::<String>(id));
    let mut text = kept.unwrap_or_else(|| old.to_owned());
    let field = egui::TextEdit::singleline(&mut text)
        .id(id)
        .desired_width(f32::INFINITY);
    let field = ui.add(field).on_hover_text(more);
    if is_new {
        focus_all(ui, &field, &text);
    }
    let is_dropped = ui.input(|input| input.key_pressed(egui::Key::Escape));
    if field.lost_focus() {
        ui.data_mut(|data| data.remove::<String>(id));
        return (!is_dropped && text != old).then_some(text);
    }
    if field.changed() {
        ui.data_mut(|data| data.insert_temp(id, text));
    }
    None
}

/// Goes to a field and selects all that is in it, so that typing replaces it.
pub fn focus_all(ui: &Ui, field: &egui::Response, text: &str) {
    field.request_focus();
    let mut state = egui::TextEdit::load_state(ui.ctx(), field.id).unwrap_or_default();
    let all = egui::text::CCursorRange::two(
        egui::text::CCursor::new(0),
        egui::text::CCursor::new(text.chars().count()),
    );
    state.cursor.set_char_range(Some(all));
    state.store(ui.ctx(), field.id);
}
