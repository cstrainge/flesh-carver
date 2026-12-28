//! The panel's list of what a creature's face can do.

use egui::{Id, RichText, ScrollArea, Ui};
use flesh_kernel::CAPTURED;

use crate::{
    masks::rename,
    ui::{Action, DIM, Desk},
};

/// `noseSneer` is "Nose sneer".
pub fn label(name: &str) -> String {
    let mut label = String::new();
    for c in name.replace('_', " ").chars() {
        if c.is_uppercase() && !label.is_empty() {
            label.push(' ');
        }
        match label.is_empty() {
            true => label.extend(c.to_uppercase()),
            false => label.extend(c.to_lowercase()),
        }
    }
    label
}

/// What an expression that the artist calls `text` is called in the file and in exports.
/// `None` if nothing is left of it.
pub fn name_from(text: &str) -> Option<String> {
    let fits = |c: char| c.is_ascii_alphanumeric();
    let words = text.split(|c| !fits(c)).filter(|word| !word.is_empty());
    let mut name = String::new();
    for word in words {
        let (first, rest) = word.split_at(1);
        match name.is_empty() {
            true => name += &first.to_ascii_lowercase(),
            false => name += &first.to_ascii_uppercase(),
        }
        name += rest;
    }
    let is_word = name.starts_with(|c: char| c.is_ascii_alphabetic());
    is_word.then_some(name)
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_go_there_and_back() {
        assert_eq!(label("noseSneer"), "Nose sneer");
        assert_eq!(name_from("Nose sneer").as_deref(), Some("noseSneer"));
        assert_eq!(name_from("noseSneer").as_deref(), Some("noseSneer"));
        assert_eq!(name_from(" ears  back!").as_deref(), Some("earsBack"));
        assert_eq!(name_from("17 eyes"), None);
        assert_eq!(name_from("?"), None);
    }
}
