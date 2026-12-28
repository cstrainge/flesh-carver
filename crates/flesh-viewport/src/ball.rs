//! The ball in the corner that shows which way the view looks. Drag it to turn the view,
//! drag a bar at its rim to turn around one axis only, or click one of its ends to look
//! from there.

use egui::{
    Align2, Area, Color32, Context, CursorIcon, FontId, Id, Painter, Pos2, Rect, Sense, Shape,
    Stroke, Ui, Vec2, pos2, vec2,
};
use flesh_viewport::{Axis, Face, OrbitCamera, bearing};

use crate::ui::{Action, BONE, DIM, Desk, OXBLOOD, PANEL};

/// The size of it all, with the words under the ball.
const ROOM: Vec2 = vec2(120.0, 138.0);
const MIDDLE: Vec2 = vec2(60.0, 56.0);
const RADIUS: f32 = 55.0;
/// How far the ends are from the middle.
const ARM: f32 = 34.0;
const END: f32 = 10.5;
/// Where the bars run, and how far a grab can miss them.
const RIM: f32 = 49.0;
const RIM_REACH: [f32; 2] = [43.0, 58.0];
/// An end that points further away than this is hidden behind the others.
const HIDDEN: f32 = -0.35;
/// The ball turns once for this many points.
const PACE: f32 = 1.0 / 55.0;

/// What the ball asks for. A drag tells how far it went in all.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spin {
    Start(Axis, f32),
    By([f32; 2]),
    End,
}

/// A turn that is going on, drawn over the creature in pixels of the window.
pub struct Spindle {
    pub around: [f32; 2],
    /// The ends of the axes it turns around.
    pub axes: Vec<[[f32; 2]; 2]>,
}

/// A part of the ball.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    End(Face),
    Bar(Axis),
    Middle,
}

/// The ends as they lie on the ball, the furthest one first, and how near they are.
fn ends(camera: &OrbitCamera) -> [(Face, Vec2, f32); 6] {
    let [right, up, forward] = camera.axes();
    let mut ends = Face::ALL.map(|face| {
        let way = face.way();
        let at = MIDDLE + ARM * vec2(way.dot(right), -way.dot(up));
        (face, at, -way.dot(forward))
    });
    ends.sort_by(|a, b| a.2.total_cmp(&b.2));
    ends
}

fn part_at(camera: &OrbitCamera, at: Vec2) -> Option<Part> {
    let end = ends(camera)
        .into_iter()
        .rev()
        .find(|(_, end, near)| *near > HIDDEN && (at - *end).length() < END);
    if let Some((face, ..)) = end {
        return Some(Part::End(face));
    }
    let off = at - MIDDLE;
    let [inner, outer] = RIM_REACH;
    match off.length() {
        away if away <= inner => Some(Part::Middle),
        away if away > outer => None,
        _ if off.x.abs() > 28.0 => Some(Part::Bar(Axis::Tilt)),
        _ if off.y > 0.0 => Some(Part::Bar(Axis::Around)),
        _ => None,
    }
}

/// The ball, with a way back and the switch for the ground under it.
pub fn show(context: &Context, desk: &Desk<'_>, at: Vec2, actions: &mut Vec<Action>) {
    Area::new(Id::unique("ball"))
        .anchor(Align2::RIGHT_TOP, at)
        .show(context, |ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            ball(ui, desk, actions);
            ui.horizontal(|ui| {
                ui.spacing_mut().button_padding = vec2(6.0, 4.0);
                let size = vec2(58.0, 26.0);
                let small = |text: &str| egui::RichText::new(text).size(12.5);
                let back = egui::Button::new(small("Back")).min_size(size);
                let back = ui
                    .add_enabled(desk.can_look_back, back)
                    .on_hover_text("The view before this one (comma)")
                    .on_disabled_hover_text("This is the first view there is");
                if back.clicked() {
                    actions.push(Action::LookBack);
                }
                let ground = egui::Button::new(small("Ground"))
                    .min_size(size)
                    .selected(desk.shows_ground);
                let more = "A grid under the creature that shows level (G)";
                if ui.add(ground).on_hover_text(more).clicked() {
                    actions.push(Action::ShowGround(!desk.shows_ground));
                }
            });
        });
}

fn ball(ui: &mut Ui, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    let (rect, response) = ui.allocate_exact_size(ROOM, Sense::click_and_drag());
    let camera = &desk.camera;
    let part = |at: Pos2| part_at(camera, at - rect.min);
    let hot = response.hover_pos().and_then(part);

    let pressed = ui.input(|input| input.pointer.press_origin());
    if response.drag_started()
        && let Some(part) = pressed.and_then(part)
    {
        let axis = match part {
            Part::Bar(axis) => axis,
            _ => Axis::Both,
        };
        actions.push(Action::Spin(Spin::Start(axis, PACE)));
    }
    if response.dragged()
        && let (Some(from), Some(at)) = (pressed, response.interact_pointer_pos())
    {
        actions.push(Action::Spin(Spin::By((at - from).into())));
    }
    if response.drag_stopped() {
        actions.push(Action::Spin(Spin::End));
    }
    if response.clicked()
        && let Some(Part::End(face)) = hot
    {
        actions.push(Action::Face(face));
    }
    let cursor = match (desk.turns, hot) {
        (Some(Axis::Around), _) | (None, Some(Part::Bar(Axis::Around))) => {
            CursorIcon::ResizeHorizontal
        }
        (Some(Axis::Tilt), _) | (None, Some(Part::Bar(Axis::Tilt))) => CursorIcon::ResizeVertical,
        (Some(Axis::Both), _) => CursorIcon::Grabbing,
        (None, Some(Part::End(_))) => CursorIcon::PointingHand,
        (None, Some(_)) => CursorIcon::Grab,
        (None, None) => CursorIcon::Default,
    };
    if response.hovered() || response.dragged() {
        ui.set_cursor_icon(cursor);
    }
    paint(ui.painter(), rect, desk, hot);
}

fn paint(painter: &Painter, rect: Rect, desk: &Desk<'_>, hot: Option<Part>) {
    let middle = rect.min + MIDDLE;
    let shade = PANEL.gamma_multiply(0.88);
    painter.circle_filled(middle, RADIUS, shade);
    let lit = |axis: Axis| match (desk.turns, hot) {
        (Some(turns), _) => turns == axis || turns == Axis::Both,
        (None, Some(Part::Bar(bar))) => bar == axis,
        (None, Some(Part::Middle)) => true,
        _ => false,
    };
    for (axis, from, to) in [
        (Axis::Around, 0.28, 0.72),
        (Axis::Tilt, -0.24, 0.2),
        (Axis::Tilt, 0.8, 1.24),
    ] {
        let (width, color) = match lit(axis) {
            true => (6.0, BONE),
            false => (3.5, BONE.gamma_multiply(0.4)),
        };
        let points = (0..=20).map(|i| {
            let angle = std::f32::consts::PI * (from + (to - from) * i as f32 / 20.0);
            middle + RIM * Vec2::angled(angle)
        });
        painter.line(points.collect(), Stroke::new(width, color));
    }
    for (face, at, near) in ends(&desk.camera) {
        let at = rect.min + at;
        let is_hot = hot == Some(Part::End(face));
        let is_front = near > -0.05;
        if near > HIDDEN {
            let color = BONE.gamma_multiply(if is_front { 0.6 } else { 0.2 });
            painter.line_segment([middle, at], Stroke::new(2.0, color));
        }
        let (size, fill) = match (is_hot, is_front) {
            (true, _) => (11.0, Color32::WHITE),
            (_, true) => (9.5, BONE),
            _ => (9.5, DIM.gamma_multiply(0.55).blend(Color32::TRANSPARENT)),
        };
        painter.circle(at, size, fill, Stroke::new(1.0, PANEL));
        let letter = &face.label()[..1];
        let font = FontId::proportional(13.0);
        painter.text(at, Align2::CENTER_CENTER, letter, font, PANEL);
    }
    let words = match hot {
        Some(Part::End(face)) if desk.turns.is_none() => face.label().to_owned(),
        _ => bearing(&desk.camera, desk.turns),
    };
    let words = painter.layout_no_wrap(words, FontId::proportional(12.5), BONE);
    let at = pos2(middle.x, rect.max.y - 10.0);
    let label = Rect::from_center_size(at, words.size() + vec2(12.0, 5.0));
    let fill = if desk.turns.is_some() { OXBLOOD } else { shade };
    painter.rect_filled(label, 6.0, fill);
    painter.galley(at - 0.5 * words.size(), words, BONE);
}

/// While the view turns: what it turns around, standing in the scene.
pub fn spindle(ui: &Ui, desk: &Desk<'_>) {
    let Some(spindle) = &desk.spindle else {
        return;
    };
    let scale = ui.ctx().pixels_per_point();
    let place = |[x, y]: [f32; 2]| pos2(x / scale, y / scale);
    let painter = ui.painter();
    for axis in &spindle.axes {
        let line = axis.map(place);
        for (width, color) in [(5.0, PANEL.gamma_multiply(0.5)), (2.2, Color32::WHITE)] {
            let stroke = Stroke::new(width, color);
            painter.extend(Shape::dashed_line(&line, stroke, 7.0, 7.0));
        }
    }
    let edge = Stroke::new(1.5, PANEL);
    painter.circle(place(spindle.around), 5.0, Color32::WHITE, edge);
}

#[cfg(test)]
mod tests {
    use glam::Vec3;

    use super::*;

    #[test]
    fn every_end_that_shows_can_be_clicked() {
        let camera = OrbitCamera {
            target: Vec3::ZERO,
            yaw: 0.6,
            pitch: 0.4,
            distance: 3.0,
        };
        for (face, at, near) in ends(&camera) {
            if near > 0.0 {
                assert_eq!(part_at(&camera, at), Some(Part::End(face)));
            }
        }
        let bottom = MIDDLE + vec2(0.0, RIM);
        assert_eq!(part_at(&camera, bottom), Some(Part::Bar(Axis::Around)));
        let side = MIDDLE - vec2(RIM, 0.0);
        assert_eq!(part_at(&camera, side), Some(Part::Bar(Axis::Tilt)));
        assert_eq!(part_at(&camera, ROOM), None);
    }
}
