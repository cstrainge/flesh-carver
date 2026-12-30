//! What [`Own`] stands for, as settings like all others, for windows that have no drawing of
//! their own for it.

use flesh_creature::MaskLabel;
use flesh_kernel::{Brush, CAPTURED};

pub use crate::sliders::{layer_menu, layer_strengths};
use crate::{
    Kind, MASK_COLORS, Print, Room, Tool, TurnGrip,
    colors::{Color, NOD, SWAY, TWIST},
    commands,
    desk::{Action, Desk},
    expressions,
    settings::{About, Group, Own, Press, Setting, Slide},
};

/// All that can be set right now, with as little of [`Own`] left in it as there can be.
pub fn groups(desk: &Desk<'_>) -> Vec<Group> {
    let mut groups = crate::settings::groups(desk);
    // It has the whole stack over the creature instead.
    groups.retain(|group| group.title != "Anatomy");
    for group in &mut groups {
        let settings = std::mem::take(&mut group.settings).into_iter();
        group.settings = settings
            .flat_map(|setting| match setting {
                Setting::Own(own) => plain(own, desk),
                other => vec![other],
            })
            .collect();
    }
    groups
}

/// How to look at the creature from elsewhere right now.
pub fn view_hint(desk: &Desk<'_>) -> String {
    let is_trimming = desk.tool == Tool::Sculpt && desk.brushes.picked == Brush::Trim;
    if is_trimming && !desk.picks_strokes {
        // A line can start beside the creature.
        return match commands::turning_keys(desk.keymap) {
            Some(keys) => format!("Right-drag to turn, or hold {keys} and drag. Scroll: zoom."),
            None => "Right-drag to turn. Scroll: zoom.".to_owned(),
        };
    }
    "Drag beside the creature to turn it, or right-drag to turn around a spot. Scroll: zoom."
        .to_owned()
}

/// How to print the creature, while that is being asked.
pub fn printing(desk: &Desk<'_>) -> Option<Group> {
    let print = desk.print?;
    let mut size = Slide::new("Longest side", print.size, [20.0, 400.0], move |size| {
        Action::SetPrint(Print { size, ..print })
    });
    size.is_logarithmic = true;
    size.millimeters = Some(0);
    let hollow = Press::new("Hollow", "With holes to drain it", {
        let wall = Some(print.wall.unwrap_or(Print::WALL));
        Action::SetPrint(Print { wall, ..print })
    });
    let solid = Action::SetPrint(Print {
        wall: None,
        ..print
    });
    let solid = Press::new("Solid", "Heavier, and it takes more resin", solid);
    let mut settings = vec![
        Setting::Slide(size),
        Setting::Choice {
            label: "Inside",
            options: vec![
                solid.picked(print.wall.is_none()),
                hollow.picked(print.wall.is_some()),
            ],
        },
    ];
    if let Some(wall) = print.wall {
        let mut wall = Slide::new("Walls", wall, [1.0, 5.0], move |wall| {
            let wall = Some(wall);
            Action::SetPrint(Print { wall, ..print })
        });
        wall.millimeters = Some(1);
        settings.push(Setting::Slide(wall));
    }
    let one = Action::SetPrint(Print {
        most: None,
        ..print
    });
    let one = Press::new("One piece", "Your printer has to be large enough", one);
    let several = Press::new("Pieces with pegs", "For more than fits in your printer", {
        let most = Some(print.most.unwrap_or(Print::MOST));
        Action::SetPrint(Print { most, ..print })
    });
    settings.push(Setting::Choice {
        label: "Comes in",
        options: vec![
            one.picked(print.most.is_none()),
            several.picked(print.most.is_some()),
        ],
    });
    if let Some(most) = print.most {
        let mut most = Slide::new("Longest piece", most, [40.0, 400.0], move |most| {
            let most = Some(most);
            Action::SetPrint(Print { most, ..print })
        });
        most.is_logarithmic = true;
        most.millimeters = Some(0);
        settings.push(Setting::Slide(most));
        let mut gap = Slide::new("Room around pegs", print.gap, [0.0, 1.0], move |gap| {
            Action::SetPrint(Print { gap, ..print })
        });
        gap.millimeters = Some(2);
        settings.push(Setting::Slide(gap));
    }
    Some(Group {
        title: "Print it in resin".to_owned(),
        about: About::Creature,
        settings,
    })
}

fn plain(own: Own, desk: &Desk<'_>) -> Vec<Setting> {
    match own {
        Own::Limits => limits(desk),
        Own::Lock => vec![Setting::Switch {
            label: "Locked",
            more: desk.keymap.tell(
                "Both sides of it move as one piece. To move one joint alone, hold Ctrl as \
                   you drag it.",
            ),
            is_on: desk.turning == Some(Kind::Locked),
            act: |locks| Action::Turning(if locks { Kind::Locked } else { Kind::Free }),
        }],
        Own::GroupLock => vec![Setting::Switch {
            label: "Locked together",
            more: "Makes one solid piece of these joints, like a hip or a shoulder. The limbs \
                   that start there still swing."
                .to_owned(),
            is_on: desk.is_group_locked == Some(true),
            act: Action::LockGroup,
        }],
        Own::Masks => masks(desk),
        Own::ExpressionName => desk.shaped.iter().map(expression_name).collect(),
        // Nothing happens until both are typed, or before one is picked.
        Own::SliderForm | Own::NewExpression => vec![Setting::Own(own)],
    }
}

fn limits(desk: &Desk<'_>) -> Vec<Setting> {
    let done = Press::new(
        "Done",
        "Back to posing (Esc). The limits stay on.",
        Action::SetLimits(false),
    );
    let done = Setting::Buttons(vec![done]);
    let Some(turning) = desk.turning else {
        let hint = "Click a joint on the creature.".to_owned();
        return vec![Setting::Hint(hint), done];
    };
    // First, so that it is in sight in a low window too.
    let mut list = vec![done];
    let mut way = |at: usize, label, color, act: fn(bool) -> Action, rooms: &[(Room, &str)]| {
        list.push(Setting::Heading(label, color));
        let is_locked = desk.locked_ways[at];
        list.push(Setting::Switch {
            label: "Lock",
            more: "It cannot go this way at all".to_owned(),
            is_on: is_locked,
            act,
        });
        if !is_locked {
            let slides = rooms
                .iter()
                .filter_map(|(room, label)| far(desk, *room, label));
            list.extend(slides.map(Setting::Slide));
        }
        !is_locked
    };
    let nods = way(
        0,
        "Forward and back",
        NOD,
        |locks| Action::LockWay(TurnGrip::Nod, locks),
        &[(Room::Back, "Back"), (Room::Forward, "Forward")],
    );
    way(
        1,
        "Side to side",
        SWAY,
        |locks| Action::LockWay(TurnGrip::Sway, locks),
        &[
            (Room::Aside, "One side"),
            (Room::OtherSide, "Other side"),
            (Room::Around, "All around"),
        ],
    );
    let twists = way(
        2,
        "Twist",
        TWIST,
        |locks| Action::LockWay(TurnGrip::Twist, locks),
        &[(Room::Twist, "One way"), (Room::OtherTwist, "Other way")],
    );
    if let Some(is_on) = desk.bend_follows.filter(|_| twists) {
        list.push(Setting::Switch {
            label: "The bend turns with it",
            more: "On, a hand that is turned over still bends toward its palm, like a wrist. \
                   Off, the limb only turns about itself, like an elbow."
                .to_owned(),
            is_on,
            act: Action::BendFollows,
        });
    }
    if let Some(wring) = desk.wring.filter(|_| twists) {
        let (label, more) = match desk.bend_follows {
            Some(false) => (
                "Down the limb",
                "How much of the twist is wound along the limb beyond it, the way a forearm \
                 starts still at the elbow and is turned over at the wrist. At 0% it all \
                 happens right at the joint.",
            ),
            _ => (
                "Up the limb",
                "How much of the twist runs back up the limb before it, the way a whole \
                 forearm turns with the hand. At 0% it all happens right at the joint.",
            ),
        };
        let slide = Slide::new(label, wring, [0.0, 1.0], Action::Wring);
        list.push(Setting::Slide(slide.more(more)));
    }
    if nods && turning != Kind::Cone {
        list.push(Setting::Hint(
            "The blue dot shows which way is forward.".to_owned(),
        ));
    }
    if let Some(glide) = far(desk, Room::Glide, "Glide") {
        list.push(Setting::Slide(glide.more(
            "How far the whole limb slides over the body it grows from, like a shoulder blade \
             over the ribs. Pull its first joint to slide it.",
        )));
    }
    let kinds = [
        (
            Kind::Hinge,
            "Hinge",
            "Bends one way, like an elbow or a knee",
        ),
        (
            Kind::Cone,
            "Ball",
            "Swings all around, like a hip or a shoulder",
        ),
        (Kind::Free, "No limits", "Turns any way, as far as it likes"),
    ];
    list.push(Setting::Choice {
        label: "Start from",
        options: kinds
            .map(|(kind, label, more)| {
                Press::new(label, more, Action::Turning(kind)).picked(turning == kind)
            })
            .into(),
    });
    if desk.can_share_turning {
        let more = "Gives every joint of this limb the same limits. Good for spines, necks and \
                    tails.";
        let share = Press::new("Copy to whole limb", more, Action::ShareTurning);
        list.push(Setting::Buttons(vec![share]));
    }
    if desk.has_free_joints {
        let more = "Gives every joint of the creature that has no limits some that suit its \
                    shape. Thick short pieces bend less than long thin ones, and limbs stop at \
                    the body. Joints with limits keep theirs.";
        let limit = Press::new("Limit all free joints", more, Action::LimitFreeJoints);
        list.push(Setting::Buttons(vec![limit]));
    }
    list
}

/// How far the joint goes one way, if it can.
fn far(desk: &Desk<'_>, room: Room, label: &str) -> Option<Slide> {
    let (_, [now, most]) = desk.rooms.iter().find(|(other, _)| *other == room)?;
    if room == Room::Glide {
        let slide = Slide::new(label, *now, [0.0, *most], move |to| Action::Room(room, to));
        return Some(slide);
    }
    let slide = Slide::new(
        label,
        now.to_degrees(),
        [0.0, most.to_degrees()],
        move |to| Action::Room(room, to.to_radians()),
    );
    Some(slide.degrees())
}

/// The masks to choose from, each with its color on the creature.
fn masks(desk: &Desk<'_>) -> Vec<Setting> {
    let mut list = Vec::new();
    // The one on top comes first.
    let masks = desk.masks.iter().enumerate().rev().map(|(i, mask)| {
        let label = if mask.is_solid() {
            "Solid clay"
        } else {
            &mask.name
        };
        let press = Press::new(label, "Paint this one", Action::PickMask(i));
        Press {
            color: Some(Color {
                rgb: MASK_COLORS[i % MASK_COLORS.len()],
                strength: 1.0,
            }),
            ..press.picked(desk.picked_mask == Some(i))
        }
    });
    let masks: Vec<_> = masks.collect();
    if !masks.is_empty() {
        list.push(Setting::Choice {
            label: "Paint on",
            options: masks,
        });
    }
    let named = desk
        .picked_mask
        .and_then(|at| Some((at, desk.masks.get(at)?)));
    if let Some((at, mask)) = named.filter(|(_, mask)| !mask.is_solid()) {
        list.push(Setting::Text {
            label: "Name",
            more: "It is also the name of the texture".to_owned(),
            value: mask.name.to_string(),
            act: Box::new(move |name| Action::RenameMask(at, name)),
        });
    }
    let more = "Make another mask. Each one becomes a texture of its own.";
    let mut buttons = vec![Press::new("+ New mask", more, Action::AddMask)];
    if !desk.masks.iter().any(MaskLabel::is_solid) {
        let more = "Paint which clay keeps its shape when the creature moves";
        buttons.push(Press::new("+ Solid clay", more, Action::PickSolid));
    }
    list.push(Setting::Buttons(buttons));
    list
}

fn expression_name(old: &std::sync::Arc<str>) -> Setting {
    let own = old.to_string();
    Setting::Text {
        label: "Name",
        more: "Exports use this name, and face capture looks for its own names".to_owned(),
        value: own.clone(),
        act: Box::new(move |new| Action::RenameExpression(own.clone(), new)),
    }
}

/// The expressions that face capture knows and that the creature does not have yet.
pub fn known_expressions(desk: &Desk<'_>) -> Vec<Press> {
    let is_free = |name: &str| !desk.expressions.iter().any(|(own, _)| **own == *name);
    let free = CAPTURED.iter().filter(|(name, ..)| is_free(name));
    free.map(|(name, _, what)| {
        let act = Action::NewExpression((*name).to_owned());
        Press::new(expressions::label(name), *what, act)
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use flesh_kernel::Floor;

    use super::*;
    use crate::{
        app::{self, App},
        shelf::Creature,
    };

    fn arm() -> App {
        let creature = Creature::demo();
        let camera = app::first_view(&creature.studio, false);
        let mut app = app::start_in(None, creature, camera, true);
        app.act(Action::GoBack);
        app
    }

    /// Without its settings the list gets shorter and jumps to the top under the hand.
    #[test]
    fn a_moved_ground_keeps_its_settings() {
        let mut app = arm();
        app.act(Action::ShowGround(true));
        app.frame();
        let floor = app.desk().floor.expect("the ground shows");
        let height = floor.height - 0.1;
        app.act(Action::Floor(Floor { height, ..floor }));
        assert_eq!(app.desk().floor.map(|floor| floor.height), Some(height));
        assert!(
            groups(&app.desk())
                .iter()
                .any(|group| group.title == "Ground")
        );
    }

    /// Two that share a title and a name could not be told apart by who drags one.
    #[test]
    fn no_two_sliders_in_a_group_have_the_same_name() {
        let mut app = arm();
        app.act(Action::SetLimits(true));
        for kind in [Kind::Free, Kind::Hinge, Kind::Cone] {
            app.act(Action::Turning(kind));
            for group in groups(&app.desk()) {
                let mut names: Vec<_> = group
                    .settings
                    .iter()
                    .filter_map(|setting| match setting {
                        Setting::Slide(slide) => Some(slide.label.clone()),
                        _ => None,
                    })
                    .collect();
                let count = names.len();
                names.sort();
                names.dedup();
                assert_eq!(names.len(), count, "{names:?}");
            }
        }
    }

    #[test]
    fn a_mask_can_be_named() {
        let mut app = arm();
        app.act(Action::Pick(crate::Tool::Mask));
        app.act(Action::AddMask);
        let rename = groups(&app.desk())
            .into_iter()
            .flat_map(|group| group.settings)
            .find_map(|setting| match setting {
                Setting::Text { act, .. } => Some(act("Rust".to_owned())),
                _ => None,
            });
        app.act(rename.expect("it has a name"));
        assert!(app.desk().masks.iter().any(|mask| &*mask.name == "Rust"));
    }
}
