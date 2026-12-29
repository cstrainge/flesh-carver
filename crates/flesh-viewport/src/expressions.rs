//! The panel's list of what a creature's face can do.

use crate::{
    Tool,
    desk::{Action, Desk},
    settings::{About, Group, Own, Press, Setting, Slide},
};

/// What the panel shows for the expression that is being made.
pub fn shaping(desk: &Desk<'_>) -> Option<Group> {
    let shaped = desk.shaped.as_ref()?;
    let way = |pulls: bool, label: &str, more: &str| {
        Press::new(label, more, Action::PullSkin(pulls)).picked(desk.pulls_skin == pulls)
    };
    let done = Press::new(
        "Done",
        "Goes back to your pose. A slider plays this from now on.",
        Action::FinishExpression,
    );
    let more = "Puts everything back to how it was before";
    let cancel = Press::new("Cancel", more, Action::CancelExpression);
    let text = if desk.has_tug {
        "Scroll while you drag to take more or less skin along. Delete lets this place go."
    } else {
        "Jaw, lips, lids, eyes, brows, ears: whatever you move belongs to it."
    };
    let settings = vec![
        Setting::Own(Own::ExpressionName),
        Setting::Buttons(vec![done, cancel]),
        Setting::Choice {
            label: "A drag",
            options: vec![
                way(
                    false,
                    "Moves parts",
                    "Jaws, lids and eyes move and limbs bend. Lips and the skin of a head pull.",
                ),
                way(
                    true,
                    "Pulls skin",
                    "Pulls the skin wherever it starts, on limbs and jaws too",
                ),
            ],
        },
    ];
    // Last, because it changes and nothing should jump away from the pointer.
    let last = eyes(desk)
        .into_iter()
        .chain([Setting::Hint(text.to_owned())]);
    Some(Group {
        title: label(shaped),
        about: About::Creature,
        settings: settings.into_iter().chain(last).collect(),
    })
}

/// Whether one eye is posed at a time, on a creature with more than two.
pub(crate) fn eyes(desk: &Desk<'_>) -> Option<Setting> {
    let is_on = desk.eyes_together?;
    Some(Setting::Switch {
        label: "All eyes together",
        more: "Pose one eye, and all of them blink or look that way with it".to_owned(),
        is_on,
        act: Action::PoseEyes,
    })
}

/// The expressions, to play and to change.
pub fn group(desk: &Desk<'_>) -> Option<Group> {
    let is_free = desk.can_express && desk.shaped.is_none() && desk.shaping.is_none();
    if !is_free || (desk.expressions.is_empty() && desk.tool != Tool::Pose) {
        return None;
    }
    let slides = desk.expressions.iter().map(|(name, share)| {
        let own = name.clone();
        let slide = Slide::new(label(name), *share, [0.0, 1.0], move |to| {
            Action::Express(own.clone(), to)
        });
        let menu = vec![
            Press::new(
                "Reshape",
                "Change what it does or what it is called, by dragging the face",
                Action::EditExpression(name.clone()),
            ),
            Press::new(
                "Delete",
                "Takes out the expression and what it does",
                Action::DeleteExpression(name.clone()),
            ),
        ];
        Setting::Slide(Slide {
            menu,
            ..slide.more("Part of the pose. Exports have it as a blend shape.")
        })
    });
    Some(Group {
        title: "Expressions".to_owned(),
        about: About::Creature,
        settings: slides.chain([Setting::Own(Own::NewExpression)]).collect(),
    })
}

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
