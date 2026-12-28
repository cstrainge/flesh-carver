//! What makes and names expressions in the panel on the right.

use egui::{Id, RichText, ScrollArea, Ui};
use flesh_kernel::CAPTURED;
use flesh_viewport::expressions::label;

use crate::{
    masks::rename,
    ui::{Action, DIM, Desk},
};

/// A button that lists what a face can do, for the next expression.
pub fn new(ui: &mut Ui, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    let button = ui.menu_button("+ New expression", |ui| {
        ui.set_width(230.0);
        let own = Id::unique("a new expression");
        let mut text = ui.data(|data| data.get_temp::<String>(own).unwrap_or_default());
        let field = egui::TextEdit::singleline(&mut text).hint_text("A name of your own");
        let field = ui.add(field.desired_width(f32::INFINITY));
        let is_done = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        if is_done && !text.trim().is_empty() {
            actions.push(Action::NewExpression(std::mem::take(&mut text)));
            ui.close();
        }
        ui.data_mut(|data| data.insert_temp(own, text));
        ui.label(RichText::new("Or one that face capture knows:").color(DIM));
        ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            let is_free = |name: &str| !desk.expressions.iter().any(|(own, _)| **own == *name);
            for (name, _, what) in CAPTURED.iter().filter(|(name, ..)| is_free(name)) {
                let choice = ui.selectable_label(false, label(name));
                if choice.on_hover_text(*what).clicked() {
                    actions.push(Action::NewExpression((*name).to_owned()));
                    ui.close();
                }
            }
        });
    });
    button.response.on_hover_text(
        "Pick what to call it, then drag the face into it. A slider plays it from then on.",
    );
}

/// The name of the one that is being made, to type another one.
pub fn name(ui: &mut Ui, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    let Some(old) = &desk.shaped else {
        return;
    };
    let id = Id::unique("expression name").with(old);
    let more = "Click to rename. Exports use this name, and face capture looks for its own names.";
    if let Some(new) = rename(ui, id, old, more, false) {
        actions.push(Action::RenameExpression(old.to_string(), new));
    }
}
