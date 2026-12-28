//! Shows how far joints turn, and which ones are locked.

use egui::{
    Color32, Painter, Pos2, Rect, RichText, Shape, Slider, Stroke, StrokeKind, Ui, pos2, vec2,
};
use flesh_viewport::{Kind, Room, TurnGrip};

use crate::ui::{ALONG, AROUND, Action, BONE, DIM, Desk, OUT, OXBLOOD, PANEL};

/// The limits of a joint, in pixels of the window. See
/// [`TurnDial`](flesh_viewport::TurnDial).
pub struct Limits {
    pub middle: [f32; 2],
    pub is_cone: bool,
    pub edge: Vec<[f32; 2]>,
    pub needle: [f32; 2],
    pub ring: Vec<[f32; 2]>,
    pub twist: Vec<[f32; 2]>,
    pub bends: Vec<(TurnGrip, Vec<[f32; 2]>)>,
    pub stuck: Vec<(Vec<[f32; 2]>, [f32; 2])>,
    pub grips: Vec<(TurnGrip, [f32; 2])>,
    /// The one in hand, or that a click would take hold of.
    pub hot: Option<TurnGrip>,
}

/// The ring that turns a limb about itself.
const TWIST: Color32 = Color32::from_rgb(0xD9, 0x8C, 0xE8);
/// The handles that bend it forward and back, and to the side.
const NOD: Color32 = Color32::from_rgb(0xF0, 0x95, 0x5A);
const SWAY: Color32 = Color32::from_rgb(0x5A, 0xD1, 0xC4);
/// Ways that it cannot go.
const STUCK: Color32 = Color32::from_rgb(0x7C, 0x82, 0x8E);

pub fn draw(ui: &Ui, desk: &Desk<'_>) {
    let scale = ui.ctx().pixels_per_point();
    let place = |[x, y]: [f32; 2]| pos2(x / scale, y / scale);
    let painter = ui.painter();
    for lock in &desk.locks {
        padlock(painter, place(*lock), OXBLOOD);
    }
    let rim: Vec<Pos2> = desk.glides.iter().map(|at| place(*at)).collect();
    painter.line(rim.clone(), Stroke::new(4.0, PANEL));
    painter.line(rim, Stroke::new(2.0, OUT));
    let Some(limits) = &desk.limits else {
        return;
    };
    let middle = place(limits.middle);
    let edge: Vec<Pos2> = limits.edge.iter().map(|at| place(*at)).collect();
    let ring: Vec<Pos2> = limits.ring.iter().map(|at| place(*at)).collect();
    let twist: Vec<Pos2> = limits.twist.iter().map(|at| place(*at)).collect();
    // All that the limb can reach.
    let mut fill = egui::Mesh::default();
    fill.colored_vertex(middle, ALONG.gamma_multiply(0.22));
    for at in &edge {
        fill.colored_vertex(*at, ALONG.gamma_multiply(0.22));
    }
    for i in 1..edge.len() as u32 {
        fill.add_triangle(0, i, i + 1);
    }
    painter.add(fill);
    let mut sides = edge.clone();
    if !limits.is_cone {
        sides.insert(0, middle);
        sides.push(middle);
    }
    for (more, ring_color, color) in [(2.0, PANEL, PANEL), (0.0, AROUND, ALONG)] {
        painter.line(ring.clone(), Stroke::new(2.0 + more, ring_color));
        let twist_color = if more > 0.0 { PANEL } else { TWIST };
        painter.line(twist.clone(), Stroke::new(2.0 + more, twist_color));
        painter.line(sides.clone(), Stroke::new(2.0 + more, color));
        let needle = if more > 0.0 { PANEL } else { BONE };
        let ends = [middle, place(limits.needle)];
        painter.line_segment(ends, Stroke::new(2.0 + more, needle));
    }
    for (way, lock) in &limits.stuck {
        let way: Vec<Pos2> = way.iter().map(|at| place(*at)).collect();
        painter.extend(Shape::dashed_line(&way, Stroke::new(1.5, STUCK), 4.0, 4.0));
        padlock(painter, place(*lock), STUCK);
    }
    for (grip, way) in &limits.bends {
        let way: Vec<Pos2> = way.iter().map(|at| place(*at)).collect();
        let color = if *grip == TurnGrip::Nod { NOD } else { SWAY };
        painter.line(way.clone(), Stroke::new(4.0, PANEL));
        painter.line(way, Stroke::new(2.0, color));
    }
    for (grip, at) in &limits.grips {
        let (size, color) = match grip {
            TurnGrip::Way => (6.5, AROUND),
            TurnGrip::Middle => (6.5, OUT),
            TurnGrip::Twist => (6.5, TWIST),
            TurnGrip::Nod => (6.5, NOD),
            TurnGrip::Sway => (6.5, SWAY),
            TurnGrip::Open | TurnGrip::Closed | TurnGrip::Edge => (7.0, ALONG),
        };
        let (size, color) = match limits.hot {
            Some(hot) if hot == *grip => (size + 1.5, Color32::WHITE),
            _ => (size, color),
        };
        painter.circle(place(*at), size, color, Stroke::new(2.0, PANEL));
    }
}

fn padlock(painter: &Painter, at: Pos2, color: Color32) {
    let body = Rect::from_center_size(at + vec2(0.0, 3.0), vec2(15.0, 11.0));
    let shackle: Vec<Pos2> = (0..=12)
        .map(|i| std::f32::consts::PI * i as f32 / 12.0)
        .map(|angle| at + vec2(-4.5 * angle.cos(), -3.0 - 6.0 * angle.sin()))
        .collect();
    for (width, color) in [(6.0, PANEL), (2.5, BONE)] {
        painter.add(Shape::line(shackle.clone(), Stroke::new(width, color)));
    }
    painter.rect(body, 2.5, color, Stroke::new(2.0, BONE), StrokeKind::Middle);
    painter.circle_filled(body.center(), 1.8, BONE);
}

/// How the selected joint turns.
pub fn choice(ui: &mut Ui, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    let Some(turning) = desk.turning else {
        return;
    };
    ui.end_row();
    // As tall as the buttons, so that it is level with them.
    ui.add_sized([36.0, 28.0], egui::Label::new("Turns"));
    for (kind, label, more) in [
        (Kind::Free, "Freely", "Any way, as far as it likes."),
        (
            Kind::Cone,
            "In a cone",
            "Like a hip or a shoulder. Drag the rim for how far, and the yellow dot for which way.",
        ),
        (
            Kind::Hinge,
            "Like a hinge",
            "Like an elbow or a knee. Drag the green dots for how far, and the blue one for \
             which way it bends. Pose it first, and it bends that way.",
        ),
        (
            Kind::Locked,
            "Locked",
            "Not at all. It stays as it is now, and both sides of it move as one piece.",
        ),
    ] {
        let choice = ui.selectable_label(turning == kind, label);
        if choice.on_hover_text(more).clicked() && turning != kind {
            actions.push(Action::Turning(kind));
        }
    }
    if desk.can_share_turning {
        let more = "Makes every joint of this limb turn like this one. Good for spines, necks \
                    and tails.";
        if ui
            .button("Copy to whole limb")
            .on_hover_text(more)
            .clicked()
        {
            actions.push(Action::ShareTurning);
        }
    }
    if !desk.rooms.is_empty() {
        ui.end_row();
    }
    let hint = match turning {
        Kind::Locked => "",
        // There is no space for both.
        Kind::Free if desk.can_share_turning => "",
        Kind::Free => "Orange and teal dots: bend it. Purple: twist it.",
        Kind::Cone => "Drag the rim or yellow dot.",
        Kind::Hinge => "Drag the green or blue dots.",
    };
    ui.spacing_mut().slider_width = 90.0;
    for (room, label, more) in [
        (
            Room::Twist,
            "Twist",
            "How far the limb turns about itself, like a forearm. Drag the purple dot to do it.",
        ),
        (
            Room::Aside,
            "Sideways",
            "How far the hinge gives to the side, like a knee.",
        ),
        (
            Room::Glide,
            "Glide",
            "How far the whole limb slides over the body it grows from, like a shoulder blade \
             over the ribs. Pull its first joint to slide it.",
        ),
    ] {
        let Some(&(_, [mut angle, most])) = desk.rooms.iter().find(|(other, _)| *other == room)
        else {
            continue;
        };
        let width = 7.0 * label.len() as f32;
        ui.add_sized([width, 28.0], egui::Label::new(label));
        let slider = Slider::new(&mut angle, 0.0..=most).show_value(false);
        if ui.add(slider).on_hover_text(more).changed() {
            actions.push(Action::Room(room, angle));
        }
    }
    ui.label(RichText::new(hint).color(DIM));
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
