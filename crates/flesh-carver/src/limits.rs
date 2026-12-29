//! The settings for how far joints turn.

use egui::{Align, Color32, Layout, RichText, Sense, Slider, Ui, vec2};
use flesh_viewport::{Kind, Room, TurnGrip, colors};

use crate::{
    paint::solid,
    ui::{Action, DIM, Desk},
};

/// The ring that turns a limb about itself.
const TWIST: Color32 = solid(colors::TWIST);
/// The handles that bend it forward and back, and to the side.
const NOD: Color32 = solid(colors::NOD);
const SWAY: Color32 = solid(colors::SWAY);

/// The limits of the selected joint, from top to bottom.
pub fn settings(ui: &mut Ui, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    ui.vertical(|ui| {
        rows(ui, desk, actions);
        ui.add_space(6.0);
        let more = "Back to posing (Esc). The limits stay on.";
        if ui.button("Done").on_hover_text(more).clicked() {
            actions.push(Action::SetLimits(false));
        }
    });
}

fn rows(ui: &mut Ui, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    let Some(turning) = desk.turning else {
        ui.label(RichText::new("Click a joint on the creature.").color(DIM));
        return;
    };
    for (i, (way, label, color, rooms)) in [
        (
            TurnGrip::Nod,
            "Forward and back",
            NOD,
            &[(Room::Back, "Back"), (Room::Forward, "Forward")][..],
        ),
        (
            TurnGrip::Sway,
            "Side to side",
            SWAY,
            &[
                (Room::Aside, "One side"),
                (Room::OtherSide, "Other side"),
                (Room::Around, "All around"),
            ],
        ),
        (
            TurnGrip::Twist,
            "Twist",
            TWIST,
            &[(Room::Twist, "One way"), (Room::OtherTwist, "Other way")],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let is_locked = desk.locked_ways[i];
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let (dot, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
            ui.painter().circle_filled(dot.center(), 5.0, color);
            ui.label(label);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut locks = is_locked;
                let more = "It cannot go this way at all";
                let choice = ui.checkbox(&mut locks, "Lock").on_hover_text(more);
                if choice.changed() {
                    actions.push(Action::LockWay(way, locks));
                }
            });
        });
        if !is_locked {
            for (room, label) in rooms {
                room_slider(ui, desk, *room, label, actions);
            }
            if way == TurnGrip::Twist
                && let Some(mut follows) = desk.bend_follows
            {
                let more = "On, a hand that is turned over still bends toward its palm, like a \
                            wrist. Off, the limb only turns about itself, like an elbow.";
                let choice = ui.checkbox(&mut follows, "The bend turns with it");
                if choice.on_hover_text(more).changed() {
                    actions.push(Action::BendFollows(follows));
                }
            }
            if way == TurnGrip::Twist
                && let Some(mut wring) = desk.wring
            {
                let more = "How much of the twist runs back up the limb before it, the way a \
                            whole forearm turns with the hand. At 0% it all happens right at \
                            the joint.";
                let slider = ui.horizontal(|ui| {
                    let label = egui::Label::new(RichText::new("Up the limb").color(DIM));
                    ui.add_sized([62.0, 18.0], label);
                    ui.spacing_mut().slider_width = 96.0;
                    let slider = Slider::new(&mut wring, 0.0..=1.0);
                    let slider = slider
                        .custom_formatter(|share, _| format!("{:.0}%", 100.0 * share))
                        .custom_parser(|text| {
                            let share: f64 = text.trim().trim_end_matches('%').parse().ok()?;
                            Some(0.01 * share)
                        });
                    ui.add(slider)
                });
                if slider.inner.on_hover_text(more).changed() {
                    actions.push(Action::Wring(wring));
                }
            }
            if way == TurnGrip::Nod && turning != Kind::Cone {
                ui.label(RichText::new("Blue dot: which way is forward").color(DIM));
            }
        }
    }
    ui.add_space(6.0);
    room_slider(ui, desk, Room::Glide, "Glide", actions);
    ui.separator();
    ui.label(RichText::new("Start from").color(DIM));
    ui.horizontal_wrapped(|ui| {
        for (kind, label, more) in [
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
        ] {
            let choice = ui.selectable_label(turning == kind, label);
            if choice.on_hover_text(more).clicked() && turning != kind {
                actions.push(Action::Turning(kind));
            }
        }
    });
    if desk.can_share_turning {
        let more = "Gives every joint of this limb the same limits. Good for spines, necks and \
                    tails.";
        let button = ui.button("Copy to whole limb");
        if button.on_hover_text(more).clicked() {
            actions.push(Action::ShareTurning);
        }
    }
}

/// How far the joint goes one way, if it can.
fn room_slider(ui: &mut Ui, desk: &Desk<'_>, room: Room, label: &str, actions: &mut Vec<Action>) {
    let Some(&(_, [mut now, most])) = desk.rooms.iter().find(|(other, _)| *other == room) else {
        return;
    };
    let row = ui.horizontal(|ui| {
        ui.add_sized(
            [62.0, 18.0],
            egui::Label::new(RichText::new(label).color(DIM)),
        );
        ui.spacing_mut().slider_width = 96.0;
        let slider = Slider::new(&mut now, 0.0..=most);
        let slider = if room == Room::Glide {
            slider.show_value(false)
        } else {
            slider
                .custom_formatter(|angle, _| format!("{:.0}°", angle.to_degrees()))
                .custom_parser(|text| {
                    let angle: f64 = text.trim().trim_end_matches('°').parse().ok()?;
                    Some(angle.to_radians())
                })
        };
        ui.add(slider)
    });
    let slider = if room == Room::Glide {
        row.inner.on_hover_text(
            "How far the whole limb slides over the body it grows from, like a shoulder blade \
             over the ribs. Pull its first joint to slide it.",
        )
    } else {
        row.inner
    };
    if slider.changed() {
        actions.push(Action::Room(room, now));
    }
}

/// Whether the selected joint is locked.
pub fn lock(ui: &mut Ui, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    let Some(turning) = desk.turning else {
        return;
    };
    let mut is_locked = turning == Kind::Locked;
    let more = "Both sides of it move as one piece. To move one joint alone, hold Ctrl or Cmd \
                as you drag it.";
    let choice = ui.checkbox(&mut is_locked, "Locked").on_hover_text(more);
    if choice.changed() {
        let kind = if is_locked { Kind::Locked } else { Kind::Free };
        actions.push(Action::Turning(kind));
    }
}

/// Makes one piece of several joints.
pub fn group_lock(ui: &mut Ui, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    let (label, locks) = match desk.is_group_locked {
        Some(true) => ("Unlock", false),
        Some(false) => ("Lock together", true),
        None => return,
    };
    let more = "Makes one solid piece of these joints, like a hip or a shoulder. The limbs that \
                start there still swing.";
    if ui.button(label).on_hover_text(more).clicked() {
        actions.push(Action::LockGroup(locks));
    }
}
