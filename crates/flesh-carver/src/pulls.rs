//! What a drag with the Pose tool does, and the marks it leaves: pins and cracked joints.

use egui::{Painter, Pos2, Stroke, Ui, pos2, vec2};
use flesh_viewport::Pull;

use crate::ui::{BONE, Desk, OXBLOOD, PANEL};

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

/// What to do with the pointer.
pub fn hint(pull: Pull) -> &'static str {
    match pull {
        Pull::Reach => "Drag any part of a limb to move it. Bones keep their length.",
        Pull::Draw => "Press where the bend starts and draw. The limb lies along your line.",
        Pull::Stretch => "Drag the end of a neck, spine or limb to make it longer or shorter.",
        Pull::Crack => "Drag what is beyond a joint to bend it past where it should stop.",
    }
}
