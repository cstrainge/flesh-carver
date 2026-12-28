//! Shows how far joints turn, and which ones are locked.

use egui::{
    Align, Button, Color32, Layout, Painter, Pos2, Rect, RichText, Sense, Shape, Slider, Stroke,
    StrokeKind, Ui, pos2, vec2,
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
    pub stuck: Vec<[f32; 2]>,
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
    // As the dots that set it.
    let reach = if limits.is_cone { ALONG } else { NOD };
    // All that the limb can reach.
    let mut fill = egui::Mesh::default();
    fill.colored_vertex(middle, reach.gamma_multiply(0.22));
    for at in &edge {
        fill.colored_vertex(*at, reach.gamma_multiply(0.22));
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
    for (more, ring_color, color) in [(2.0, PANEL, PANEL), (0.0, AROUND, reach)] {
        painter.line(ring.clone(), Stroke::new(2.0 + more, ring_color));
        let twist_color = if more > 0.0 { PANEL } else { TWIST };
        painter.line(twist.clone(), Stroke::new(2.0 + more, twist_color));
        painter.line(sides.clone(), Stroke::new(2.0 + more, color));
        if edge.is_empty() {
            continue;
        }
        let needle = if more > 0.0 { PANEL } else { BONE };
        let ends = [middle, place(limits.needle)];
        painter.line_segment(ends, Stroke::new(2.0 + more, needle));
    }
    for lock in &limits.stuck {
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
            TurnGrip::Twist | TurnGrip::Spin => (6.5, TWIST),
            TurnGrip::Nod => (6.5, NOD),
            TurnGrip::Sway | TurnGrip::Aside => (6.5, SWAY),
            TurnGrip::Open | TurnGrip::Closed => (7.0, NOD),
            TurnGrip::Edge => (7.0, ALONG),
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

/// What to do with the pointer while limits are set.
pub const HINT: &str = "Click a joint, then drag its dots for how far it goes.";

/// Shows the limits, so that they can be changed.
pub fn open_button(ui: &mut Ui, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    if desk.turning.is_none() && !desk.sets_limits {
        return;
    }
    let more = "How far this joint bends and twists, so that you cannot overextend it.";
    let button = ui.add(Button::new("Set limits").selected(desk.sets_limits));
    if button.on_hover_text(more).clicked() {
        actions.push(Action::SetLimits(!desk.sets_limits));
    }
}

/// The limits of the selected joint, from top to bottom.
pub fn settings(ui: &mut Ui, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Joint limits").strong());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let more = "Back to posing (Esc). The limits stay on.";
            if ui.button("Done").on_hover_text(more).clicked() {
                actions.push(Action::SetLimits(false));
            }
        });
    });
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
            &[(Room::Aside, "How far"), (Room::Around, "All around")],
        ),
        (TurnGrip::Twist, "Twist", TWIST, &[(Room::Twist, "How far")]),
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
