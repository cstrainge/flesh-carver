//! What a drag with the Pose tool does, and the marks it leaves: pins and cracked joints.

use egui::{Painter, Pos2, Stroke, Ui, pos2, vec2};
use flesh_viewport::Pull;

use crate::ui::{Action, BONE, Desk, OXBLOOD, PANEL};

pub fn draw(ui: &Ui, desk: &Desk<'_>) {
    let scale = ui.ctx().pixels_per_point();
    let place = |[x, y]: [f32; 2]| pos2(x / scale, y / scale);
    let painter = ui.painter();
    let line: Vec<Pos2> = desk.drawn.iter().map(|at| place(*at)).collect();
    painter.line(line.clone(), Stroke::new(4.0, PANEL));
    painter.line(line, Stroke::new(2.0, BONE));
    for pin in &desk.pins {
        nail(painter, place(*pin));
    }
    for crack in &desk.cracks {
        bolt(painter, place(*crack));
    }
}

/// A map pin with its tip on the joint.
fn nail(painter: &Painter, at: Pos2) {
    let head = at + vec2(6.0, -15.0);
    painter.line_segment([at, head], Stroke::new(4.5, PANEL));
    painter.line_segment([at, head], Stroke::new(2.0, BONE));
    painter.circle(head, 5.5, OXBLOOD, Stroke::new(2.0, BONE));
}

/// A jagged line across the joint.
fn bolt(painter: &Painter, at: Pos2) {
    let corners = [
        (-11.0, -3.0),
        (-4.0, 4.0),
        (0.0, -5.0),
        (5.0, 5.0),
        (11.0, -3.0),
    ];
    let line: Vec<Pos2> = corners.iter().map(|(x, y)| at + vec2(*x, *y)).collect();
    painter.line(line.clone(), Stroke::new(5.0, PANEL));
    painter.line(line, Stroke::new(2.5, OXBLOOD));
}

/// What the next drag does.
pub fn choice(ui: &mut Ui, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    ui.add_sized([36.0, 28.0], egui::Label::new("Drag"));
    for (pull, label, more) in [
        (
            Pull::Reach,
            "Pulls",
            "Brings the joint to the pointer, and its limb along. Pinned joints stay put.",
        ),
        (
            Pull::Draw,
            "Draws",
            "Press where the bend should start and draw. All of the limb from there on lies \
             along your line. Zigzag across a leg to wind around it.",
        ),
        (
            Pull::Stretch,
            "Stretches",
            "Pulls the limb longer or shorter in this pose. Its shape at rest stays as it is.",
        ),
        (
            Pull::Crack,
            "Cracks",
            "Bends only the joint before the one you hold, past its limits too. The limits come \
             back when you heal it.",
        ),
    ] {
        let choice = ui.selectable_label(desk.pull == pull, label);
        if choice.on_hover_text(more).clicked() {
            actions.push(Action::Pull(pull));
        }
    }
}

/// What to do with the pointer.
pub fn hint(pull: Pull) -> &'static str {
    match pull {
        Pull::Reach => "Drag any part of a limb to move it. Bones keep their length.",
        Pull::Draw => "Press where the bend starts and draw. The limb lies along your line.",
        Pull::Stretch => "Drag the end of a neck, spine or limb to make it longer or shorter.",
        Pull::Crack => "Drag what is beyond a joint to bend it past where it should stop.",
    }
}

/// Pins the selected joint, and heals it.
pub fn marks(ui: &mut Ui, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    if let Some(mut is_pinned) = desk.is_pinned {
        let more = "It stays exactly here while you pull anything else, like a planted foot.";
        let choice = ui.checkbox(&mut is_pinned, "Pinned").on_hover_text(more);
        if choice.changed() {
            actions.push(Action::Pin(is_pinned));
        }
    }
    if !desk.pins.is_empty() {
        let button = ui.button("Unpin all");
        if button.on_hover_text("Lets every pin go").clicked() {
            actions.push(Action::Unpin);
        }
    }
    if desk.is_broken {
        let more = "Snaps the joint back to where its limits allow";
        if ui.button("Heal").on_hover_text(more).clicked() {
            actions.push(Action::Heal);
        }
    }
}
