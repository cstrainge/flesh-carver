//! The creature's own sliders, as settings.

use flesh_creature::EditLayer;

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
                "What you sculpt, scar and paint now comes and goes with the slider.".to_owned(),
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
    for slider in desk.sliders.iter().filter(|slider| slider.layer.is_none()) {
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
    let mut reshaping = desk
        .sliders
        .iter()
        .filter(|slider| slider.reshapes && slider.layer.is_none());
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

/// The edit layers, the highest first, and what the one in hand is set to.
pub fn layers(desk: &Desk<'_>) -> Option<Group> {
    if desk.shaping.is_some() || desk.shaped.is_some() || !desk.can_make_sliders {
        return None;
    }
    let layers = desk.sliders.iter().rev();
    let layers = layers.filter_map(|slider| Some((slider, slider.layer?)));
    let mut settings = Vec::new();
    let in_hand = desk.layer.as_ref().map(|layer| &layer.name);
    for (slider, state) in layers {
        let name = &slider.name;
        let label = &slider.label;
        let set = |is_hidden, is_locked| {
            Action::SetLayer(
                name.clone(),
                EditLayer {
                    is_hidden,
                    is_locked,
                },
            )
        };
        let (hide, what) = match state.is_hidden {
            true => ("Show", format!("Brings back all that is on {label}")),
            false => ("Hide", format!("Hides all that is on {label}")),
        };
        let (lock, why) = match state.is_locked {
            true => ("Unlock", format!("Lets you work on {label} again")),
            false => ("Lock", format!("Keeps {label} from changing")),
        };
        let pick = Press::new(
            label,
            "Everything but poses goes on this edit layer",
            Action::PickLayer(Some(name.clone())),
        );
        settings.push(Setting::Buttons(vec![
            pick.picked(in_hand == Some(name)),
            Press::new(hide, what, set(!state.is_hidden, state.is_locked)),
            Press::new(lock, why, set(state.is_hidden, !state.is_locked)),
        ]));
        if desk.naming == Some(name) {
            settings.push(Setting::Own(Own::SliderForm));
        } else if in_hand == Some(name) {
            settings.push(Setting::Slide(strength(slider)));
        }
    }
    let has_layers = !settings.is_empty();
    let mut buttons = Vec::new();
    if has_layers {
        let plain = Press::new(
            "Plain creature",
            "What you do goes on the creature itself, and no edit layer hides it",
            Action::PickLayer(None),
        );
        buttons.push(plain.picked(in_hand.is_none()));
    }
    buttons.push(Press::new(
        "+ New edit layer",
        "Everything but poses goes on it until you pick another, and you can hide all of that",
        Action::NewLayer,
    ));
    settings.push(Setting::Buttons(buttons));
    if let Some(why) = &desk.why_not_on_layer {
        settings.push(Setting::Hint(format!("{why}, so you can't work on it.")));
    }
    Some(Group {
        title: "Edit layers".to_owned(),
        about: About::Layers,
        settings,
    })
}

fn strength(layer: &OwnSlider) -> Slide {
    let name = layer.name.clone();
    let slide = Slide::new("How much shows", layer.value, layer.range, move |value| {
        Action::Slider(name.clone(), value)
    });
    Slide {
        menu: layer_menu(layer),
        ..slide.more("The strength of this edit layer")
    }
}

/// The strength of each edit layer, by the name that it has in the file, because two can be
/// called the same.
pub fn layer_strengths(desk: &Desk<'_>) -> Group {
    let layers = desk.sliders.iter().filter(|slider| slider.layer.is_some());
    let slides = layers.map(|layer| Slide {
        label: layer.name.to_string(),
        ..strength(layer)
    });
    Group {
        title: "Strength of edit layers".to_owned(),
        about: About::Layers,
        settings: slides.map(Setting::Slide).collect(),
    }
}

/// What else can be done with an edit layer.
pub fn layer_menu(layer: &OwnSlider) -> Vec<Press> {
    let menu = |label: &str, more: &str, act: fn(String) -> Action| {
        Press::new(label, more, act(layer.name.clone()))
    };
    vec![
        menu("Rename", "Another name", Action::NameSlider),
        menu(
            "Duplicate",
            "Another edit layer that does the same",
            Action::CopyLayer,
        ),
        menu(
            "Merge down",
            "Puts all of it on the edit layer below",
            Action::MergeLayer,
        ),
        menu(
            "Make it a slider",
            "Goes with the creature's sliders, and below 0 it does the opposite",
            |name| Action::TurnLayer(name, false),
        ),
        menu(
            "Delete",
            "Takes out the edit layer and all that is on it",
            Action::DeleteSlider,
        ),
    ]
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
            "Make it an edit layer",
            "Then you can hide it, and go on working on it any time",
            |name| Action::TurnLayer(name, true),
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
