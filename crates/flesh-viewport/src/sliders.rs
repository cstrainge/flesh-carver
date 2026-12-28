//! The creature's own sliders in the panel on the right, and the form to make one.

use egui::{Id, Key, TextEdit, Ui};
use flesh_viewport::OwnSlider;

use crate::{
    masks::focus_all,
    settings::{Group, Press, Setting, Slide},
    ui::{Action, Desk},
};

/// What the panel shows while a slider is being made, and nothing else about sliders.
pub fn shaping(desk: &Desk<'_>) -> Option<Group> {
    let slider = desk.shaping.as_ref()?;
    let title = match slider {
        Some(slider) => format!("Changing {}", slider.label),
        None => "New slider".to_owned(),
    };
    Some(Group {
        title,
        settings: vec![
            Setting::Hint(
                "Reshape the creature with any tool. How it looks when you press Done is the \
                 slider all the way up. All the way down comes by itself, as the opposite."
                    .to_owned(),
            ),
            Setting::Own(form),
            Setting::Hint(
                "What you sculpt, scar and paint stays on the creature wherever the slider is."
                    .to_owned(),
            ),
        ],
    })
}

/// The sliders of the creature, under the titles that they have.
pub fn groups(desk: &Desk<'_>) -> Vec<Group> {
    if desk.shaping.is_some() || !desk.can_make_sliders {
        return Vec::new();
    }
    let mut groups = vec![Group {
        title: desk.name.to_owned(),
        settings: Vec::new(),
    }];
    for slider in &desk.sliders {
        let title = slider.group.as_deref().unwrap_or(desk.name);
        let group = match groups.iter_mut().find(|group| group.title == title) {
            Some(group) => group,
            None => {
                groups.push(Group {
                    title: title.to_owned(),
                    settings: Vec::new(),
                });
                groups.last_mut().expect("one was just added")
            }
        };
        if desk.naming == Some(&slider.name) {
            group.settings.push(Setting::Own(form));
        } else {
            group.settings.push(Setting::Slide(slide(slider)));
        }
    }
    let mut buttons = vec![Press::new(
        "+ New slider",
        "Reshape the creature, give that a name, and you have a slider for it",
        Action::NewSlider,
    )];
    let mut reshaping = desk.sliders.iter().filter(|slider| slider.reshapes);
    if reshaping.clone().next().is_some() {
        let is_reset = reshaping.all(|slider| slider.value == 0.0);
        let more = "Put these sliders back to 0. Your own work on the creature stays.";
        let reset = Press::new("Reset", more, Action::ResetSliders);
        buttons.push(reset.unless(is_reset, "They are all at 0"));
        let more = "Put these sliders somewhere at random. Undo brings back what you had.";
        buttons.push(Press::new("Surprise me", more, Action::ShuffleSliders));
    }
    groups[0].settings.push(Setting::Buttons(buttons));
    groups
}

fn slide(slider: &OwnSlider) -> Slide {
    let name = slider.name.clone();
    let slide = Slide::new(&slider.label, slider.value, slider.range, move |value| {
        Action::Slider(name.clone(), value)
    });
    let menu = |label: &str, more: &str, act: fn(String) -> Action| {
        Press::new(label, more, act(slider.name.clone()))
    };
    let menu = vec![
        menu(
            "Reshape",
            "Change what it does, by reshaping the creature",
            Action::EditSlider,
        ),
        menu(
            "Rename",
            "Another name, or another title to go under",
            Action::NameSlider,
        ),
        menu(
            "Delete",
            "Takes out the slider and what it does",
            Action::DeleteSlider,
        ),
    ];
    Slide {
        menu: if slider.is_own { menu } else { Vec::new() },
        ..slide.more(match slider.reshapes {
            true => "Saved with the creature. Below the middle it does the opposite.",
            false => "Saved with the creature",
        })
    }
}

/// The name of a slider and the title that it goes under.
fn form(ui: &mut Ui, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    let is_shaping = desk.shaping.is_some();
    let slider = match &desk.shaping {
        Some(slider) => slider.as_ref(),
        None => {
            let mut all = desk.sliders.iter();
            all.find(|slider| desk.naming == Some(&slider.name))
        }
    };
    let id = Id::unique("slider form").with((is_shaping, slider.map(|slider| &slider.name)));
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
            if is_dropped || is_done && !is_shaping {
                ui.data_mut(|data| data.remove::<[String; 2]>(id));
            } else {
                ui.data_mut(|data| data.insert_temp(id, texts));
            }
        });
    });
}

/// Forgets the name that was typed for a slider that is done now.
pub fn forget_form(context: &egui::Context, slider: Option<&str>) {
    let id = Id::unique("slider form").with((true, slider));
    context.data_mut(|data| data.remove::<[String; 2]>(id));
}
