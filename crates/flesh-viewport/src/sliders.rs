//! The creature's own sliders, as settings.

use crate::{
    OwnSlider,
    desk::{Action, Desk},
    settings::{About, Group, Own, Press, Setting, Slide},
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
        about: About::Creature,
        settings: vec![
            Setting::Hint(
                "Reshape the creature with any tool. How it looks when you press Done is the \
                 slider all the way up. All the way down comes by itself, as the opposite."
                    .to_owned(),
            ),
            Setting::Own(Own::SliderForm),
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
        about: About::Creature,
        settings: Vec::new(),
    }];
    for slider in &desk.sliders {
        let title = slider.group.as_deref().unwrap_or(desk.name);
        let group = match groups.iter_mut().find(|group| group.title == title) {
            Some(group) => group,
            None => {
                groups.push(Group {
                    title: title.to_owned(),
                    about: About::Creature,
                    settings: Vec::new(),
                });
                groups.last_mut().expect("one was just added")
            }
        };
        if desk.naming == Some(&slider.name) {
            group.settings.push(Setting::Own(Own::SliderForm));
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
