//! The form in the panel on the right that makes a slider or names it.

use egui::{Id, Key, TextEdit, Ui};
use flesh_viewport::desk::{Action, Desk};

use crate::masks::focus_all;

/// The name of a slider and the title that it goes under.
pub fn form(ui: &mut Ui, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    let is_shaping = desk.shaping.is_some();
    let slider = match &desk.shaping {
        Some(slider) => slider.as_ref(),
        None => {
            let mut all = desk.sliders.iter();
            all.find(|slider| desk.naming == Some(&slider.name))
        }
    };
    let id = Id::unique("slider form").with(desk.form);
    let kept = ui.data(|data| data.get_temp::<[String; 2]>(id));
    let is_new = kept.is_none();
    let mut texts = kept.unwrap_or_else(|| {
        let label = slider.map(|slider| slider.label.clone());
        let group = slider.and_then(|slider| slider.group.clone());
        [label.unwrap_or_default(), group.unwrap_or_default()]
    });
    ui.vertical(|ui| {
        let mut is_entered = false;
        let [name, group] = &mut texts;
        let has_name = !name.trim().is_empty();
        for (i, (text, hint)) in [(name, "Its name"), (group, "Title (if you like)")]
            .into_iter()
            .enumerate()
        {
            let field = TextEdit::singleline(text)
                .id(id.with(i))
                .hint_text(hint)
                .desired_width(f32::INFINITY);
            let field = ui.add(field);
            is_entered |= field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
            // Someone who reshapes needs the keys for the tools first.
            if is_new && i == 0 && !is_shaping {
                focus_all(ui, &field, text);
            }
        }
        ui.horizontal(|ui| {
            let done = ui.add_enabled(has_name, egui::Button::new("Done"));
            let done = done.on_disabled_hover_text("Give it a name first");
            let is_done = has_name && (done.clicked() || is_entered);
            let is_dropped = ui.button("Cancel").clicked();
            if is_done {
                let [label, group] = texts.clone();
                actions.push(match is_shaping {
                    true => Action::FinishSlider(label, group),
                    false => Action::LabelSlider(label, group),
                });
            } else if is_dropped {
                actions.push(match is_shaping {
                    true => Action::CancelSlider,
                    false => Action::KeepName,
                });
            }
            // Finishing may fail, and then the name is still wanted.
            ui.data_mut(|data| data.insert_temp(id, texts));
        });
    });
}
