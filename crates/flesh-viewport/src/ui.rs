//! The panels around the creature: the tools on the left, the file on top, and what
//! goes with the tool in hand at the bottom.
//!
//! They show a [`Desk`] and answer with [`Action`]s. They change nothing themselves.

use std::path::PathBuf;

use egui::{
    Align, Align2, Area, Button, Color32, Context, CornerRadius, CursorIcon, FontId, Frame, Id,
    Layout, Margin, Order, Pos2, RichText, Sense, Slider, Stroke, Ui, Vec2, pos2, vec2,
};
use flesh_creature::{Clay, MaskLabel};
use flesh_kernel::{Brush, Pupil};
use flesh_viewport::{
    Axis, Brushes, Dial, Face, Feature, Grip, Icon, Kind, MASK_COLORS, MaskBrush, MuscleKind,
    OrbitCamera, Pull, Room, Studio, Tool,
};

use crate::{
    app::Tunes,
    ball::{self, Spin, Spindle},
    limits::{self, Limits},
    pulls, shelf,
};

pub const PANEL: Color32 = Color32::from_rgb(0x16, 0x19, 0x1F);
const RAISED: Color32 = Color32::from_rgb(0x2A, 0x2F, 0x39);
const EDGE: Color32 = Color32::from_rgb(0x3A, 0x40, 0x4C);
pub const OXBLOOD: Color32 = Color32::from_rgb(0x7A, 0x23, 0x2D);
pub const BONE: Color32 = Color32::from_rgb(0xF7, 0xF5, 0xF0);
pub const DIM: Color32 = Color32::from_rgb(0xA9, 0xAD, 0xB6);
const ALARM: Color32 = Color32::from_rgb(0xFF, 0x8A, 0x7A);
/// The gizmo's arrows. None of them looks like flesh or bone.
pub const ALONG: Color32 = Color32::from_rgb(0x8F, 0xD1, 0x5A);
pub const AROUND: Color32 = Color32::from_rgb(0x5A, 0xB4, 0xF0);
pub const OUT: Color32 = Color32::from_rgb(0xF2, 0xC1, 0x4E);

/// How far the panels stay from the edges of the window.
const GAP: f32 = 12.0;

/// The brush, in pixels of the window.
pub struct Ring {
    pub middle: [f32; 2],
    pub radius: f32,
    /// From 0 for an empty circle to 1 for a full one.
    pub strength: f32,
    /// What is being changed about it, and to what.
    pub label: Option<String>,
}

/// A string over the creature, in pixels of the window.
pub struct Line {
    pub points: Vec<[f32; 2]>,
    /// From plate to plate.
    pub bunch: Vec<[f32; 2]>,
    pub bead: Option<[f32; 2]>,
    /// Below 0 it does the opposite, which looks different.
    pub pull: f32,
}

/// A beat that strings can be tied to.
pub struct Heart {
    /// In pixels of the window, like its size.
    pub at: [f32; 2],
    pub size: f32,
    /// How full it is, from 0 to 1.
    pub full: f32,
    pub is_held: bool,
    /// Whether nothing is tied to it yet.
    pub is_spare: bool,
}

/// A dot on the muscle or plate in hand, in pixels of the window.
pub struct Dot {
    pub at: [f32; 2],
    pub look: Look,
    /// Whether it is in hand, or a click would take hold of it.
    pub is_hot: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// Holds an end of a muscle.
    End,
    /// A bulge, or a corner.
    Bulge,
    /// A sharp corner.
    Point,
    /// A place for one more.
    Between,
    /// Letting go removes it.
    Doomed,
    /// Two limbs touch here.
    Touching,
    /// Two limbs are melted together here.
    Fused,
}

/// The gizmo, in pixels of the window.
pub struct Handles {
    pub middle: [f32; 2],
    pub arrows: [(Grip, Vec<[f32; 2]>); 3],
    pub ring: Option<f32>,
    pub knob: [f32; 2],
    pub aim: Option<[f32; 2]>,
    /// The one in hand, or that a click would take hold of.
    pub hot: Option<Grip>,
}

/// What the panels show.
pub struct Desk<'a> {
    pub camera: OrbitCamera,
    /// What the view turns around right now.
    pub turns: Option<Axis>,
    pub spindle: Option<Spindle>,
    pub can_look_back: bool,
    pub shows_ground: bool,
    pub tool: Tool,
    pub name: &'a str,
    pub saved: Saved<'a>,
    /// Whether to ask what to do with unsaved work.
    pub asks_to_save: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub show_bones: bool,
    /// How strongly they cover what is behind them.
    pub bone_strength: f32,
    pub is_mirrored: bool,
    /// Whether the creature has two sides to work on.
    pub can_mirror: bool,
    pub can_play: bool,
    pub is_playing: bool,
    pub is_posed: bool,
    /// How thick the selected joint is.
    pub thickness: Option<f32>,
    /// What that is colored with, if it is solid.
    pub solid_color: Option<[f32; 3]>,
    /// How firm the flesh is at the selected joint.
    pub tone: Option<f32>,
    /// How bony or plump the creature is, from -1 to 1.
    pub fat: f32,
    /// Whether a drag only fattens one place.
    pub fattens_spot: bool,
    pub shapes_spot: bool,
    /// Whether what is selected could be on the other side too, but is not.
    pub can_copy: bool,
    /// Whether what is selected can be repeated in a row.
    pub can_row: bool,
    /// Whether the limb of the selected joint can be split in two from there on.
    pub can_split: bool,
    /// Whether the next drag pulls out a row.
    pub pulls_row: bool,
    /// Whether the dials are for the last row.
    pub tunes_row: bool,
    pub limb_follows: bool,
    /// Whether the selected joint takes its whole limb over the body.
    pub starts_limb: bool,
    /// Whether the joint is on a limb that could be selected as a whole.
    pub has_whole_limb: bool,
    pub brush: f32,
    /// What can be dragged out of the body, and what the next drag pulls out.
    pub pieces: Vec<String>,
    pub piece: Option<String>,
    /// Whether the selected joint's limb can become another piece.
    pub can_keep: bool,
    pub muscles: MuscleKind,
    /// What a click makes, if not a fan.
    pub feature: Option<Feature>,
    /// The pupil of the eye that was in hand last.
    pub pupil: Option<Pupil>,
    /// The color inside of the mouth that was in hand last.
    pub mouth_color: Option<[f32; 3]>,
    /// Whether that eye has a ball, and the colors of its iris and the rest.
    pub ball: Option<(bool, [[f32; 3]; 2])>,
    pub brushes: Brushes,
    pub masks: &'a [MaskLabel],
    pub picked_mask: Option<usize>,
    pub mask_brush: MaskBrush,
    /// The brush on the skin.
    pub ring: Option<Ring>,
    /// What the dials are for.
    pub tunes: Tunes,
    pub dials: Vec<Dial>,
    pub sliders: Vec<Dial>,
    pub notices: &'a [String],
    pub message: Option<&'a str>,
    pub strings: Vec<Line>,
    pub hearts: Vec<Heart>,
    pub dots: Vec<Dot>,
    pub gizmo: Option<Handles>,
    /// How far the selected joint turns, to drag.
    pub limits: Option<Limits>,
    /// Around the places that its limb can glide to, in pixels of the window.
    pub glides: Vec<[f32; 2]>,
    /// The joints that are locked, in pixels of the window.
    pub locks: Vec<[f32; 2]>,
    /// The joints that are pinned, and those that are forced past their limits, in pixels of
    /// the window.
    pub pins: Vec<[f32; 2]>,
    pub cracks: Vec<[f32; 2]>,
    /// The line that a limb is being laid along.
    pub drawn: Vec<[f32; 2]>,
    /// What a drag with Pose does.
    pub pull: Pull,
    /// Whether the selected joint is pinned, if there is one.
    pub is_pinned: Option<bool>,
    pub is_broken: bool,
    /// How the selected joint turns, if it can.
    pub turning: Option<Kind>,
    /// Whether the selected limb stays out of the exported skeleton, if it can.
    pub is_secondary: Option<bool>,
    /// How much it twists and gives to the side, if that has a limit.
    pub rooms: Vec<(Room, [f32; 2])>,
    /// Whether the rest of its limb turns in another way.
    pub can_share_turning: bool,
    /// Whether the selected joints are one solid piece. `None` if there are not several.
    pub is_group_locked: Option<bool>,
    /// The edges of all parts that are selected together, or one point for a joint.
    pub marks: Vec<Vec<[f32; 2]>>,
    /// Whether two plates are selected that could be one.
    pub can_join: bool,
    /// Where a plate is about to be cut in two.
    pub cut: Option<[[f32; 2]; 2]>,
    /// The corners of the box that is being dragged.
    pub frame: Option<[[f32; 2]; 2]>,
    /// Whether the plate tool draws ribs.
    pub draws_ribs: bool,
    /// Whether the skin over the plate in hand stretches or tears.
    pub skin_stretches: Option<bool>,
    /// The edge of the plate that is being drawn, in pixels of the window.
    pub sketch: Vec<[f32; 2]>,
    /// What a click would cut off, in pixels of the window.
    pub doomed: Vec<[f32; 2]>,
    /// The pointer to show over the creature.
    pub cursor: CursorIcon,
    /// The creatures to choose from, while choosing one.
    pub choices: Option<&'a [PathBuf]>,
    /// Whether there is a creature to go back to without choosing.
    pub can_go_back: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Saved<'a> {
    Yes,
    /// Something would be lost.
    No,
    /// It has no file yet, but nothing was done to it either.
    New,
    /// The demo arm has no file.
    Never,
    Failed(&'a str),
}

/// What the artist asked for.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Pick(Tool),
    /// Lists the creatures to choose from.
    Choose,
    GoBack,
    New(Clay),
    Demo,
    Open(PathBuf),
    Browse,
    Save,
    SaveAs,
    /// To another tool, as one or with its bones and its flesh in a file each.
    Export {
        in_layers: bool,
    },
    /// Goes on without saving.
    Discard,
    /// Stays with the creature after all.
    KeepWorking,
    Undo,
    Redo,
    ShowBones(bool),
    /// How strongly the bones cover what is behind them, and whether to remember it.
    BoneStrength(f32, bool),
    Mirror(bool),
    /// Makes a twin of what is selected.
    CopyAcross,
    /// Makes one plate of the two that are selected.
    Join,
    /// Splits the limb of the selected joint in two from there on.
    Split,
    /// Lets the next drag repeat what is selected, or not.
    Row(bool),
    ResetView,
    /// Goes to a side of the creature.
    Face(Face),
    /// Turns the view with the ball in the corner.
    Spin(Spin),
    LookBack,
    ShowGround(bool),
    Play,
    Relax,
    Thickness(f32),
    Tone(f32),
    /// Keeps the limb out of the exported skeleton, or puts it back.
    Secondary(bool),
    Turning(Kind),
    Room(Room, f32),
    ShareTurning,
    /// What the next drag with Pose does.
    Pull(Pull),
    /// Pins the selected joint where it is, or lets it go.
    Pin(bool),
    /// Lets all pins go.
    Unpin,
    /// Holds the selected joint to its limits again.
    Heal,
    /// Makes one solid piece of the joints that are selected, or not.
    LockGroup(bool),
    Fat(f32),
    FattenSpot(bool),
    ShapeSpot(bool),
    LimbFollows(bool),
    Brush(f32),
    Sculpt(Brushes),
    AddMask,
    PickMask(usize),
    RenameMask(usize, String),
    ExportMask(usize, bool),
    ClearMask(usize),
    RemoveMask(usize),
    MaskBrush(MaskBrush),
    DrawRibs(bool),
    StretchSkin(bool),
    Piece(String),
    /// Makes a piece of the selected limb.
    KeepPiece,
    Muscles(MuscleKind),
    Feature(Feature),
    Pupil(Pupil),
    Ball(bool),
    MouthColor([f32; 3]),
    EyeColors([[f32; 3]; 2]),
    Dial(usize, f32),
    /// What a solid limb is colored with.
    SolidColor([f32; 3]),
    WholeLimb,
    Slider(String, f32),
}

pub fn set_look(context: &Context) {
    context.set_theme(egui::Theme::Dark);
    context.all_styles_mut(|style| {
        style.spacing.button_padding = vec2(10.0, 6.0);
        style.spacing.item_spacing = vec2(8.0, 8.0);
        style.spacing.slider_width = 170.0;
        style.interaction.selectable_labels = false;
        style.interaction.tooltip_delay = 0.3;
        for font in style.text_styles.values_mut() {
            font.size = font.size.max(13.0) + 1.0;
        }
        let visuals = &mut style.visuals;
        visuals.panel_fill = PANEL;
        visuals.window_fill = PANEL;
        visuals.window_stroke = Stroke::new(1.0, EDGE);
        visuals.extreme_bg_color = Color32::from_rgb(0x0D, 0x0F, 0x13);
        visuals.selection.bg_fill = OXBLOOD;
        visuals.selection.stroke = Stroke::new(1.0, BONE);
        visuals.slider_trailing_fill = true;
        let widgets = &mut visuals.widgets;
        widgets.noninteractive.fg_stroke.color = BONE;
        widgets.inactive.fg_stroke.color = BONE;
        widgets.inactive.weak_bg_fill = RAISED;
        widgets.inactive.bg_fill = EDGE;
        for (state, fill) in [
            (&mut widgets.hovered, EDGE),
            (&mut widgets.active, OXBLOOD),
            (&mut widgets.open, EDGE),
        ] {
            state.fg_stroke.color = BONE;
            state.weak_bg_fill = fill;
            state.bg_fill = fill;
            state.expansion = 0.0;
        }
    });
}

/// Whether a point of the window belongs to the panels and not to the creature.
pub fn covers(context: &Context, at: Pos2) -> bool {
    let layer = context.layer_id_at(at);
    layer.is_some_and(|layer| layer.order != Order::Background)
}

pub fn show(ui: &mut Ui, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    let context = ui.ctx().clone();
    let over_panel = context
        .pointer_latest_pos()
        .is_some_and(|at| covers(&context, at));
    strings(ui, desk);
    hearts(ui, desk);
    marks(ui, desk);
    gizmo(ui, desk);
    limits::draw(ui, desk);
    pulls::draw(ui, desk);
    dots(ui, desk);
    ring(ui, desk);
    sketch(ui, desk);
    ball::spindle(ui, desk);
    if !over_panel {
        context.set_cursor_icon(desk.cursor);
        cross_out(ui, desk);
    }
    file_bar(&context, desk, actions);
    view_bar(&context, desk, actions);
    ball::show(&context, desk, vec2(-GAP, UNDER_FILE_BAR), actions);
    tool_bar(&context, desk, actions);
    tray(&context, desk, actions);
    creature_sliders(&context, desk, actions);
    if let Some(choices) = desk.choices {
        chooser(&context, desk, choices, actions);
    }
    if desk.asks_to_save {
        question(&context, desk, actions);
    }
}

pub fn panel() -> Frame {
    Frame::new()
        .fill(PANEL.gamma_multiply(0.94))
        .stroke(Stroke::new(1.0, EDGE))
        .corner_radius(10.0)
        .inner_margin(Margin::same(8))
}

fn strings(ui: &Ui, desk: &Desk<'_>) {
    let scale = ui.ctx().pixels_per_point();
    let place = |[x, y]: [f32; 2]| pos2(x / scale, y / scale);
    let painter = ui.painter();
    for line in &desk.strings {
        let color = if line.pull < 0.0 { ALARM } else { BONE };
        let points: Vec<Pos2> = line.points.iter().map(|at| place(*at)).collect();
        let bunch: Vec<Pos2> = line.bunch.iter().map(|at| place(*at)).collect();
        for (width, color) in [(4.5, PANEL), (2.0, color)] {
            painter.line(bunch.clone(), Stroke::new(width, color));
            painter.line(points.clone(), Stroke::new(width, color));
        }
        for at in &bunch {
            painter.circle_filled(*at, 3.5, color);
        }
        // The middle, where it does nothing.
        if line.bead.is_some() {
            let middle = points[points.len() / 2];
            painter.circle(middle, 3.0, PANEL, Stroke::new(1.5, color));
        }
        if let Some(bead) = line.bead {
            painter.circle(place(bead), 7.5, color, Stroke::new(2.0, PANEL));
        }
    }
}

fn ring(ui: &Ui, desk: &Desk<'_>) {
    let scale = ui.ctx().pixels_per_point();
    let Some(ring) = &desk.ring else {
        return;
    };
    let middle = pos2(ring.middle[0] / scale, ring.middle[1] / scale);
    let radius = ring.radius / scale;
    // It grows inward from the edge, and what is under it still shows.
    let color = BONE.gamma_multiply(0.22);
    let hole = (1.0 - ring.strength) * radius;
    if hole < 0.5 {
        ui.painter().circle_filled(middle, radius, color);
    } else {
        // Strokes lie outside of a circle.
        let band = Stroke::new(radius - hole, color);
        ui.painter().circle_stroke(middle, hole, band);
    }
    let edge = Stroke::new(1.2, BONE.gamma_multiply(0.7));
    ui.painter().circle_stroke(middle, radius, edge);
    if let Some(label) = &ring.label {
        let at = middle + vec2(radius + 10.0, 0.0);
        let font = FontId::proportional(15.0);
        for (offset, color) in [(1.0, PANEL), (0.0, BONE)] {
            let at = at + vec2(offset, offset);
            ui.painter()
                .text(at, Align2::LEFT_CENTER, label, font.clone(), color);
        }
    }
}

fn dots(ui: &Ui, desk: &Desk<'_>) {
    let scale = ui.ctx().pixels_per_point();
    let painter = ui.painter();
    for dot in &desk.dots {
        let at = pos2(dot.at[0] / scale, dot.at[1] / scale);
        let more = if dot.is_hot { 1.5 } else { 0.0 };
        if dot.look == Look::Point {
            let size = 5.5 + more;
            let ends = [
                vec2(size, 0.0),
                vec2(0.0, size),
                vec2(-size, 0.0),
                vec2(0.0, -size),
            ];
            let ends = ends.map(|end| at + end).to_vec();
            let edge = Stroke::new(1.5, PANEL);
            painter.add(egui::Shape::convex_polygon(ends, BONE, edge));
            continue;
        }
        let (size, fill, edge) = match dot.look {
            Look::End => (5.5, OXBLOOD, Stroke::new(2.0, BONE)),
            Look::Bulge | Look::Point => (4.0, BONE, Stroke::new(1.5, PANEL)),
            Look::Between if dot.is_hot => (3.5, BONE, Stroke::new(1.5, PANEL)),
            Look::Between => (2.5, BONE.gamma_multiply(0.55), Stroke::new(1.0, PANEL)),
            Look::Doomed => (6.0, ALARM, Stroke::new(2.0, BONE)),
            Look::Touching | Look::Fused => {
                meeting(painter, at, dot);
                continue;
            }
        };
        painter.circle(at, size + more, fill, edge);
    }
}

/// Two drops side by side, or one that both ran into.
fn meeting(painter: &egui::Painter, at: egui::Pos2, dot: &Dot) {
    let size = if dot.is_hot { 8.0 } else { 6.5 };
    let edge = Stroke::new(2.0, PANEL);
    if dot.look == Look::Fused {
        let drop = egui::Rect::from_center_size(at, vec2(3.6 * size, 2.0 * size));
        let round = CornerRadius::same(size as u8);
        painter.rect(
            drop,
            round,
            OXBLOOD,
            Stroke::new(2.0, BONE),
            egui::StrokeKind::Middle,
        );
        return;
    }
    for side in [-1.0, 1.0] {
        painter.circle(at + vec2(side * (size + 1.0), 0.0), size, BONE, edge);
    }
}

/// Shows what is selected together, and the box that selects.
fn marks(ui: &Ui, desk: &Desk<'_>) {
    let scale = ui.ctx().pixels_per_point();
    let place = |[x, y]: [f32; 2]| pos2(x / scale, y / scale);
    let painter = ui.painter();
    for mark in &desk.marks {
        for (width, color) in [(5.0, PANEL), (2.5, OUT)] {
            let stroke = Stroke::new(width, color);
            match &mark[..] {
                [joint] => {
                    painter.circle_stroke(place(*joint), 11.0, stroke);
                }
                edge => {
                    painter.line(edge.iter().map(|at| place(*at)).collect(), stroke);
                }
            }
        }
    }
    if let Some(cut) = desk.cut {
        for (width, color) in [(6.0, PANEL), (3.0, ALARM)] {
            painter.line_segment(cut.map(place), Stroke::new(width, color));
        }
    }
    if let Some([from, to]) = desk.frame {
        let frame = egui::Rect::from_two_pos(place(from), place(to));
        painter.rect_filled(frame, 0.0, OUT.gamma_multiply(0.12));
        let stroke = Stroke::new(1.5, OUT);
        painter.rect_stroke(frame, 0.0, stroke, egui::StrokeKind::Middle);
    }
}

/// The arrows, the ring and the square for exact moves.
fn gizmo(ui: &Ui, desk: &Desk<'_>) {
    let Some(gizmo) = &desk.gizmo else {
        return;
    };
    let scale = ui.ctx().pixels_per_point();
    let place = |[x, y]: [f32; 2]| pos2(x / scale, y / scale);
    let painter = ui.painter();
    let paint = |grip: Grip, color: Color32| match gizmo.hot {
        Some(hot) if hot == grip => (3.5, Color32::WHITE),
        _ => (2.5, color),
    };
    let middle = place(gizmo.middle);
    let (width, color) = paint(Grip::Turn, BONE);
    for (width, color) in [(width + 2.0, PANEL), (width - 1.0, color)] {
        match gizmo.ring {
            Some(ring) => {
                painter.circle_stroke(middle, ring / scale, Stroke::new(width, color));
            }
            None => {
                painter.line_segment([middle, place(gizmo.knob)], Stroke::new(width, color));
            }
        }
    }
    for (grip, line) in &gizmo.arrows {
        let color = match grip {
            Grip::Along => ALONG,
            Grip::Around => AROUND,
            _ => OUT,
        };
        let (width, color) = paint(*grip, color);
        let points: Vec<Pos2> = line.iter().map(|at| place(*at)).collect();
        let [.., before, tip] = &points[..] else {
            continue;
        };
        let way = (*tip - *before).normalized();
        let side = way.rot90();
        for (more, color) in [(2.0, PANEL), (0.0, color)] {
            painter.line(points.clone(), Stroke::new(width + more, color));
            let head = [
                *tip + way * (9.0 + more),
                *tip + side * (6.0 + more) - way * (3.0 + more),
                *tip - side * (6.0 + more) - way * (3.0 + more),
            ];
            painter.add(egui::Shape::convex_polygon(
                head.to_vec(),
                color,
                Stroke::NONE,
            ));
        }
    }
    if let Some(aim) = gizmo.aim {
        let (width, color) = paint(Grip::Aim, BONE);
        let aim = place(aim);
        painter.line_segment([middle, aim], Stroke::new(width + 1.0, PANEL));
        painter.line_segment([middle, aim], Stroke::new(width - 1.0, color));
        painter.circle_filled(aim, width + 5.5, PANEL);
        painter.circle_filled(aim, width + 4.0, color);
    }
    let (width, color) = paint(Grip::Size, BONE);
    let knob = egui::Rect::from_center_size(place(gizmo.knob), vec2(1.0, 1.0) * (width + 9.5));
    painter.rect_filled(knob.expand(1.5), 2.0, PANEL);
    painter.rect_filled(knob, 1.0, color);
}

fn hearts(ui: &Ui, desk: &Desk<'_>) {
    let scale = ui.ctx().pixels_per_point();
    let painter = ui.painter();
    for heart in &desk.hearts {
        let at = pos2(heart.at[0] / scale, heart.at[1] / scale);
        let size = heart.size / scale * (1.0 + 0.45 * heart.full);
        // Two lobes and a point.
        let shape = |size: f32, color: Color32| {
            for side in [-1.0, 1.0] {
                let lobe = vec2(0.5 * side, -0.3) * size;
                painter.circle_filled(at + lobe, 0.62 * size, color);
            }
            let corners = [[-1.02, 0.03], [0.0, -0.6], [1.02, 0.03], [0.0, 1.15]];
            let corners = corners.map(|[x, y]| at + vec2(x, y) * size).to_vec();
            painter.add(egui::Shape::convex_polygon(corners, color, Stroke::NONE));
        };
        let (edge, fill) = match heart {
            Heart { is_spare: true, .. } => (DIM, PANEL),
            Heart { is_held: true, .. } => (BONE, ALARM),
            _ => (BONE, OXBLOOD),
        };
        shape(size + 2.0, edge);
        shape(size, fill);
        if heart.is_spare {
            for arm in [vec2(4.0, 0.0), vec2(0.0, 4.0)] {
                painter.line_segment([at - arm, at + arm], Stroke::new(2.0, DIM));
            }
        }
    }
}

/// Fills in the plate that letting go would make.
fn sketch(ui: &Ui, desk: &Desk<'_>) {
    let [Some(first), Some(last)] = [desk.sketch.first(), desk.sketch.last()] else {
        return;
    };
    let scale = ui.ctx().pixels_per_point();
    let place = |[x, y]: [f32; 2]| pos2(x / scale, y / scale);
    let painter = ui.painter();
    let mut fill = egui::Mesh::default();
    for [from, to] in rows(&desk.sketch) {
        let row = egui::Rect::from_min_max(place(from), place(to));
        fill.add_colored_rect(row, BONE.gamma_multiply(0.45));
    }
    painter.add(fill);
    let close = [place(*last), place(*first)];
    painter.extend(egui::Shape::dashed_line(
        &close,
        Stroke::new(2.0, BONE),
        6.0,
        5.0,
    ));
}

/// Cuts a closed shape into flat boxes, given by their corners.
fn rows(edge: &[[f32; 2]]) -> Vec<[[f32; 2]; 2]> {
    const HIGH: f32 = 2.0;
    let heights = || edge.iter().map(|at| at[1]);
    let top = heights().fold(f32::INFINITY, f32::min);
    let bottom = heights().fold(f32::NEG_INFINITY, f32::max);
    let count = ((bottom - top) / HIGH).clamp(0.0, 4000.0) as usize;
    let mut rows = Vec::new();
    for row in 0..count {
        let y = top + row as f32 * HIGH;
        let middle = y + 0.5 * HIGH;
        let sides = edge.iter().zip(edge.iter().cycle().skip(1));
        let crossed = sides.filter(|(a, b)| (a[1] > middle) != (b[1] > middle));
        let mut crossings: Vec<f32> = crossed
            .map(|(a, b)| a[0] + (b[0] - a[0]) * (middle - a[1]) / (b[1] - a[1]))
            .collect();
        crossings.sort_by(f32::total_cmp);
        let (pairs, _) = crossings.as_chunks();
        rows.extend(pairs.iter().map(|[a, b]| [[*a, y], [*b, y + HIGH]]));
    }
    rows
}

fn cross_out(ui: &Ui, desk: &Desk<'_>) {
    let scale = ui.ctx().pixels_per_point();
    for [x, y] in &desk.doomed {
        let at = pos2(x / scale, y / scale);
        for (width, color) in [(6.0, PANEL), (3.0, ALARM)] {
            for tilt in [1.0, -1.0] {
                let arm = vec2(8.0, 8.0 * tilt);
                ui.painter()
                    .line_segment([at - arm, at + arm], Stroke::new(width, color));
            }
        }
    }
}

fn file_bar(context: &Context, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    Area::new(Id::unique("file"))
        .anchor(Align2::LEFT_TOP, vec2(GAP, GAP))
        .show(context, |ui| {
            panel().show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .button("Creatures")
                        .on_hover_text("Start a new one or open another")
                        .clicked()
                    {
                        actions.push(Action::Choose);
                    }
                    let mut press = |button: Button<'_>, more: String, action| {
                        let button = ui
                            .add_enabled(desk.saved != Saved::Never, button)
                            .on_hover_text(more)
                            .on_disabled_hover_text("The demo arm cannot be saved");
                        if button.clicked() {
                            actions.push(action);
                        }
                    };
                    let command = command();
                    let mut save = Button::new("Save");
                    if matches!(desk.saved, Saved::No | Saved::Failed(_)) {
                        save = save.fill(OXBLOOD);
                    }
                    press(save, format!("{command}+S"), Action::Save);
                    let more = format!("Carry on under another name (Shift+{command}+S)");
                    press(Button::new("Save as"), more, Action::SaveAs);
                    let export = ui.menu_button("Export", |ui| {
                        for (in_layers, name, more) in [
                            (false, "Whole creature", "One file with everything in it"),
                            (
                                true,
                                "Bones and flesh apart",
                                "Two files on the same skeleton, for flesh that an engine \
                                 draws in its own way, like mist or slime",
                            ),
                        ] {
                            if ui.button(name).on_hover_text(more).clicked() {
                                actions.push(Action::Export { in_layers });
                                ui.close();
                            }
                        }
                    });
                    export
                        .response
                        .on_hover_text("Quads and bones for Blender and game engines");
                    ui.label(RichText::new(desk.name).strong());
                    let (text, color, more) = match desk.saved {
                        Saved::Yes => ("saved", DIM, "Everything is on disk"),
                        Saved::No => ("not saved", ALARM, "There are changes that only exist here"),
                        Saved::New => ("new", DIM, "It gets a file when you save it"),
                        Saved::Never => (
                            "just for play",
                            DIM,
                            "Nothing you do to the demo arm is saved",
                        ),
                        Saved::Failed(why) => ("NOT SAVED", ALARM, why),
                    };
                    ui.label(RichText::new(text).color(color))
                        .on_hover_text(more);
                    if !desk.notices.is_empty() {
                        let count = match desk.notices.len() {
                            1 => "1 thing is missing".to_owned(),
                            n => format!("{n} things are missing"),
                        };
                        ui.label(RichText::new(count).color(DIM))
                            .on_hover_text(desk.notices.join("\n"));
                    }
                });
            });
        });
}

/// The key that goes with the letters of shortcuts.
fn command() -> &'static str {
    if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    }
}

fn view_bar(context: &Context, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    let command = command();
    Area::new(Id::unique("view"))
        .anchor(Align2::RIGHT_TOP, vec2(-GAP, GAP))
        .show(context, |ui| {
            panel().show(ui, |ui| {
                ui.horizontal(|ui| {
                    let mut press = |enabled, text: &str, more: String, action| {
                        let button = ui.add_enabled(enabled, Button::new(text));
                        if button.on_hover_text(more).clicked() {
                            actions.push(action);
                        }
                    };
                    let undo = format!("{command}+Z");
                    let redo = format!("Shift+{command}+Z");
                    press(desk.can_undo, "Undo", undo, Action::Undo);
                    press(desk.can_redo, "Redo", redo, Action::Redo);
                    let whole = "Show the whole creature again (R)".to_owned();
                    press(true, "Center", whole, Action::ResetView);
                    let bones = ui
                        .selectable_label(desk.show_bones, "Bones")
                        .on_hover_text("Show or hide the bones (B)");
                    if bones.clicked() {
                        actions.push(Action::ShowBones(!desk.show_bones));
                    }
                    if desk.show_bones {
                        ui.spacing_mut().slider_width = 60.0;
                        let mut strength = desk.bone_strength;
                        let slider = Slider::new(&mut strength, 0.05..=1.0).show_value(false);
                        let slider = ui
                            .add(slider)
                            .on_hover_text("How see-through the bones are");
                        if slider.changed() || slider.drag_stopped() {
                            let is_done = !slider.dragged();
                            actions.push(Action::BoneStrength(strength, is_done));
                        }
                    }
                });
            });
        });
}

/// The space that the file bar takes, with the gaps around it.
const UNDER_FILE_BAR: f32 = 68.0;

/// How many tools stand side by side, so that none is ever below the edge of the window.
fn tools_abreast(window_height: f32) -> usize {
    let room = window_height - UNDER_FILE_BAR - GAP;
    // With the frame, the line and the mirror switch.
    let height = |abreast: usize| (Tool::ALL.len().div_ceil(abreast) + 1) as f32 * 42.0 + 30.0;
    (1..4).find(|n| height(*n) <= room).unwrap_or(4)
}

fn tool_bar(context: &Context, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    let id = Id::unique("tools");
    let size = || context.memory(|memory| memory.area_rect(id).map(|rect| rect.size()));
    let last_size = size();
    let abreast = tools_abreast(context.content_rect().height());
    Area::new(id)
        .anchor(Align2::LEFT_TOP, vec2(GAP, UNDER_FILE_BAR))
        .show(context, |ui| {
            panel().show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
                for row in Tool::ALL.chunks(abreast) {
                    ui.horizontal(|ui| {
                        for tool in row.iter().copied() {
                            let card = tool.card();
                            let button = tool_button(ui, card.label, &card.icon, tool == desk.tool);
                            if button
                                .on_hover_text(format!("{} ({})", card.hint, tool.key()))
                                .clicked()
                            {
                                actions.push(Action::Pick(tool));
                            }
                        }
                    });
                }
                // Not one more tool to pick.
                ui.scope(|ui| {
                    ui.set_max_width(64.0);
                    ui.separator();
                });
                mirror_switch(ui, desk, actions);
            });
        });
    // Like the tray: placed by its last size, it would cover the file bar.
    if size() != last_size {
        context.request_discard("the tool bar changed its size");
    }
}

/// A switch and not a tool: it stays on whichever tool is in hand.
fn mirror_switch(ui: &mut Ui, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    let icon = Icon {
        lines: &[
            &[[12.0, 2.0], [12.0, 6.0]],
            &[[12.0, 10.0], [12.0, 14.0]],
            &[[12.0, 18.0], [12.0, 22.0]],
            &[[8.0, 5.0], [2.0, 19.0], [8.0, 19.0], [8.0, 5.0]],
            &[[16.0, 5.0], [22.0, 19.0], [16.0, 19.0], [16.0, 5.0]],
        ],
        dots: &[],
    };
    let more = if !desk.can_mirror {
        "The demo arm has only one side. Start a new creature to use this."
    } else if desk.is_mirrored {
        "What you do on one side happens on the other too. Turn it off to change just one \
         side. (M)"
    } else {
        "Do the same on both sides of the body. (M)"
    };
    let button = tool_button(ui, "Mirror", &icon, desk.is_mirrored);
    if button.on_hover_text(more).clicked() {
        actions.push(Action::Mirror(!desk.is_mirrored));
    }
}

fn tool_button(ui: &mut Ui, label: &str, icon: &Icon, is_picked: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(64.0, 40.0), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::RadioButton, true, is_picked, label)
    });
    let fill = match (is_picked, response.hovered()) {
        (true, _) => OXBLOOD,
        (false, true) => RAISED,
        (false, false) => Color32::TRANSPARENT,
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(7), fill);
    let color = if is_picked || response.hovered() {
        BONE
    } else {
        DIM
    };
    let corner = rect.center_top() + vec2(-12.0, 2.0);
    let place = |at: &[f32; 2]| corner + Vec2::from(*at);
    for line in icon.lines {
        let points = line.iter().map(place).collect();
        painter.line(points, Stroke::new(2.0, color));
    }
    for dot in icon.dots {
        painter.circle_filled(place(dot), 2.8, color);
    }
    painter.text(
        rect.center_bottom() - vec2(0.0, 1.0),
        Align2::CENTER_BOTTOM,
        label,
        FontId::proportional(12.0),
        color,
    );
    response
}

/// What the tool in hand does, and what can be set about it.
fn tray(context: &Context, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    let id = Id::unique("tray");
    let size = || context.memory(|memory| memory.area_rect(id).map(|rect| rect.size()));
    let last_size = size();
    Area::new(id)
        .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -GAP))
        .show(context, |ui| {
            if let Some(message) = desk.message {
                ui.vertical_centered(|ui| {
                    panel().show(ui, |ui| ui.label(RichText::new(message).color(ALARM)));
                });
            }
            panel()
                .inner_margin(Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    // As wide for every tool, so it does not jump around.
                    ui.set_width(560.0);
                    let card = desk.tool.card();
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(card.label).strong());
                        let hint = match desk.tool {
                            Tool::Pose => pulls::hint(desk.pull),
                            _ => card.hint,
                        };
                        ui.label(RichText::new(hint).color(DIM));
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.set_min_height(30.0);
                        tool_settings(ui, desk, actions);
                    });
                    // Side by side, so that they do not cover the creature.
                    let columns = if desk.dials.len() > 6 { 3 } else { 2 };
                    for (row, dials) in desk.dials.chunks(columns).enumerate() {
                        ui.horizontal(|ui| {
                            if columns == 3 {
                                ui.spacing_mut().slider_width = 90.0;
                            }
                            for (i, dial) in dials.iter().enumerate() {
                                if columns == 3 {
                                    let left = ui.min_rect().left() + 188.0 * i as f32;
                                    ui.add_space((left - ui.cursor().left()).max(0.0));
                                }
                                if let Some(value) = turn(ui, dial) {
                                    actions.push(Action::Dial(columns * row + i, value));
                                }
                            }
                        });
                    }
                    let hint = "Drag beside the creature to turn it, or right-drag to turn around a spot. \
                            Scroll: zoom. Shift-drag: slide.";
                    ui.label(RichText::new(hint).color(DIM).size(12.0));
                });
        });
    // It is placed by the size it had last, so after a change it has to be laid out again.
    if size() != last_size {
        context.request_discard("the tray changed its size");
    }
}

fn play_button(ui: &mut Ui, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    let text = if desk.is_playing { "Stop" } else { "Play" };
    let button = ui
        .add_enabled(desk.can_play, Button::new(text))
        .on_hover_text("Watch it move between rest and this pose (P)")
        .on_disabled_hover_text("Move a limb first, then watch it go");
    if button.clicked() {
        actions.push(Action::Play);
    }
}

fn pupil_choice(ui: &mut Ui, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    for (pupil, label) in [
        (Pupil::Round, "Round"),
        (Pupil::Slit, "Slit"),
        (Pupil::Bar, "Goat"),
    ] {
        let choice = ui.selectable_label(desk.pupil == Some(pupil), label);
        if choice.clicked() {
            actions.push(Action::Pupil(pupil));
        }
    }
}

fn tool_settings(ui: &mut Ui, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    match desk.tool {
        Tool::Pose => {
            play_button(ui, desk, actions);
            let button = ui
                .add_enabled(desk.is_posed, Button::new("Relax"))
                .on_hover_text("Let everything go back to rest")
                .on_disabled_hover_text("It is at rest");
            if button.clicked() {
                actions.push(Action::Relax);
            }
            ui.separator();
            pulls::choice(ui, desk, actions);
            ui.end_row();
            tone_setting(
                ui,
                desk,
                "Drag a limb, jaw or eyelid. Click a joint to pin it, lock it or set how it turns.",
                actions,
            );
            pulls::marks(ui, desk, actions);
            limits::choice(ui, desk, actions);
        }
        Tool::Select if desk.pulls_row => {
            row_button(ui, desk, actions);
            let hint = "Now drag over the body. Go back to make it shorter.";
            ui.label(RichText::new(hint).color(DIM));
        }
        Tool::Select if desk.tunes_row => {
            let hint = format!("A row of {}. Drag one and they all go.", desk.marks.len());
            ui.label(RichText::new(hint).color(DIM));
        }
        Tool::Select if desk.tunes == Tunes::Strap && !desk.dials.is_empty() => {
            let hint = "The ring turns them. Click one again to have it alone.";
            ui.label(RichText::new(hint).color(DIM));
        }
        Tool::Select if desk.tunes == Tunes::Eye && !desk.dials.is_empty() => {
            pupil_choice(ui, desk, actions);
        }
        Tool::Select if desk.tunes == Tunes::Mouth => {
            let hint = "Click a joint of the head to move that instead.";
            ui.label(RichText::new(hint).color(DIM));
        }
        Tool::Select if desk.tunes == Tunes::Fan => {
            let hint = "Click a finger to change that one alone.";
            ui.label(RichText::new(hint).color(DIM));
        }
        Tool::Select if desk.tunes == Tunes::Plate && !desk.dials.is_empty() => {
            row_button(ui, desk, actions);
            let hint = "Double-click a plate for a hole, or a dot for a sharp corner.";
            ui.label(RichText::new(hint).color(DIM));
            skin_choice(ui, desk, actions);
            copy_button(ui, desk, actions);
        }
        // Without a part there is no thickness either.
        Tool::Select if desk.thickness.is_none() && !desk.starts_limb => {
            let key = if cfg!(target_os = "macos") {
                "Cmd"
            } else {
                "Ctrl"
            };
            let hint = match desk.marks.len() {
                0 => format!("Shift-click to pick several, or {key}-drag a box around them."),
                count => format!("{count} parts. Drag one and they all go. Delete takes them out."),
            };
            ui.label(RichText::new(hint).color(DIM));
            limits::group_lock(ui, desk, actions);
            if desk.can_join
                && ui
                    .button("Join")
                    .on_hover_text("Make one plate of these two")
                    .clicked()
            {
                actions.push(Action::Join);
            }
        }
        Tool::Select | Tool::Stretch | Tool::Grow => {
            match desk.thickness {
                Some(thickness) => {
                    ui.label("Thickness");
                    let mut now = thickness;
                    let slider = Slider::new(&mut now, 0.002..=thickness.max(0.2))
                        .logarithmic(true)
                        .show_value(false);
                    if ui.add(slider).on_hover_text("[ and ]").changed() {
                        actions.push(Action::Thickness(now));
                    }
                }
                // A whole limb has a dial for that.
                None if desk.starts_limb => {}
                None => {
                    let hint = "Click a joint to set how thick it is.";
                    ui.label(RichText::new(hint).color(DIM));
                }
            }
            if let Some(mut color) = desk.solid_color {
                ui.label("Color");
                if ui.color_edit_button_rgb(&mut color).changed() {
                    actions.push(Action::SolidColor(color));
                }
            }
            limits::lock(ui, desk, actions);
            if let Some(mut is_secondary) = desk.is_secondary {
                let more = "This limb still holds muscles, shapes the flesh and moves, but it is \
                            not in the exported skeleton. Its bones show as blue dashes. What \
                            grows from it can still be primary.";
                let choice = ui.checkbox(&mut is_secondary, "Secondary bone");
                if choice.on_hover_text(more).changed() {
                    actions.push(Action::Secondary(is_secondary));
                }
            }
            row_button(ui, desk, actions);
            if desk.can_split {
                let more = "Splits the limb in two along its length, from this joint on. A hand \
                            shares out its fingers.";
                if ui.button("Split in two").on_hover_text(more).clicked() {
                    actions.push(Action::Split);
                }
            }
            copy_button(ui, desk, actions);
            if desk.can_keep {
                let more = "Save this limb and all that is on it, to drag it out of any \
                            creature. Sculpted clay and scars do not come along yet.";
                let button = ui.button("Keep as piece");
                if button.on_hover_text(more).clicked() {
                    actions.push(Action::KeepPiece);
                }
            }
            if desk.starts_limb {
                let hint = "The whole limb: drag its middle to slide it, the dot to swing it, \
                            and the ring to turn which way it faces.";
                ui.label(RichText::new(hint).color(DIM));
            } else if desk.has_whole_limb {
                let more = "Move, turn and size all of it. A click on its flesh does the same.";
                let button = ui.button("Whole limb");
                if button.on_hover_text(more).clicked() {
                    actions.push(Action::WholeLimb);
                }
            }
            if desk.tool == Tool::Stretch {
                let mut follows = desk.limb_follows;
                let more = "Whether the limb beyond a joint comes along, or stays where it is";
                if ui
                    .checkbox(&mut follows, "Bring the rest of the limb")
                    .on_hover_text(more)
                    .changed()
                {
                    actions.push(Action::LimbFollows(follows));
                }
            }
        }
        Tool::Shape => {
            for (spot, label, more) in [
                (
                    false,
                    "All around",
                    "A pull makes the body wider or deeper there.",
                ),
                (
                    true,
                    "Just here",
                    "A pull only takes the skin near it along, at the end of any limb.",
                ),
            ] {
                let choice = ui.selectable_label(desk.shapes_spot == spot, label);
                if choice.on_hover_text(more).clicked() {
                    actions.push(Action::ShapeSpot(spot));
                }
            }
            let hint = if desk.shapes_spot {
                "Pull brows, cheeks and snouts out of the end of a limb, or push them in."
            } else {
                "Try a broad chest and a narrow waist."
            };
            ui.label(RichText::new(hint).color(DIM));
        }
        Tool::Fan => {
            for piece in &desk.pieces {
                let is_next = desk.feature.is_none() && desk.piece.as_ref() == Some(piece);
                let choice = ui.selectable_label(is_next, piece_label(piece));
                let more = "What your next drag pulls out of the body. Scroll while you pull.";
                if choice.on_hover_text(more).clicked() {
                    actions.push(Action::Piece(piece.clone()));
                }
            }
            if desk.pieces.is_empty() {
                let hint = "There are no pieces. Select a limb and click Keep as piece.";
                ui.label(RichText::new(hint).color(DIM));
            }
            let eye = "Click anywhere on the skin to open an eye. Drag its middle to move it, or its edge \
                       to shape it.";
            let mouth = "Click the end of a limb to cut a mouth. Drag a jaw to open it, its lips to \
                         bend them, or a tooth to make it longer.";
            for (feature, label, more) in
                [(Feature::Eye, "Eye", eye), (Feature::Mouth, "Mouth", mouth)]
            {
                let choice = ui.selectable_label(desk.feature == Some(feature), label);
                if choice.on_hover_text(more).clicked() {
                    actions.push(Action::Feature(feature));
                }
            }
            if desk.feature == Some(Feature::Mouth) {
                if desk.dials.is_empty() {
                    ui.label(RichText::new(mouth).color(DIM));
                } else if let Some(mut color) = desk.mouth_color {
                    ui.label("Inside");
                    if ui.color_edit_button_rgb(&mut color).changed() {
                        actions.push(Action::MouthColor(color));
                    }
                }
            } else if desk.feature.is_some() && desk.pupil.is_none() {
                ui.label(RichText::new(eye).color(DIM));
            } else if desk.feature.is_some() {
                ui.end_row();
                let has_ball = desk.ball.is_some_and(|(has_ball, _)| has_ball);
                let mut fills = has_ball;
                let more = "An eyeball that turns in the opening. Without one it is a hole.";
                if ui
                    .checkbox(&mut fills, "Ball")
                    .on_hover_text(more)
                    .changed()
                {
                    actions.push(Action::Ball(fills));
                }
                if has_ball {
                    pupil_choice(ui, desk, actions);
                }
                if let Some((true, mut colors)) = desk.ball {
                    let mut has_changed = false;
                    for (color, label) in colors.iter_mut().zip(["Iris", "White"]) {
                        has_changed |= ui.color_edit_button_rgb(color).changed();
                        ui.label(label);
                    }
                    if has_changed {
                        actions.push(Action::EyeColors(colors));
                    }
                }
                let hint = "Drag its edge to shape it.";
                ui.label(RichText::new(hint).color(DIM));
            }
        }
        Tool::Muscle => {
            for kind in MuscleKind::ALL {
                let choice = ui.selectable_label(desk.muscles == kind, kind.label());
                if choice.on_hover_text(kind.hint()).clicked() {
                    actions.push(Action::Muscles(kind));
                }
            }
            ui.separator();
            let hint = desk.muscles.hint();
            // A strung muscle has a tone of its own.
            if desk.dials.is_empty() {
                tone_setting(ui, desk, hint, actions);
            } else {
                let hint = "Grab it anywhere between the dots for another bulge or a pinch.";
                ui.label(RichText::new(hint).color(DIM));
            }
        }
        Tool::Fat => {
            for (spot, label, more) in [
                (false, "Whole creature", "A drag changes all of it."),
                (
                    true,
                    "Just here",
                    "A drag only changes the place you take hold of.",
                ),
            ] {
                let choice = ui.selectable_label(desk.fattens_spot == spot, label);
                if choice.on_hover_text(more).clicked() {
                    actions.push(Action::FattenSpot(spot));
                }
            }
            ui.separator();
            if desk.fattens_spot {
                let hint = "Try a big belly, or skinny legs.";
                ui.label(RichText::new(hint).color(DIM));
                return;
            }
            let mut fat = desk.fat;
            ui.label("Bony");
            let slider = Slider::new(&mut fat, -1.0..=1.0)
                .show_value(false)
                .trailing_fill(false);
            if ui.add(slider).changed() {
                actions.push(Action::Fat(fat));
            }
            ui.label("Plump");
        }
        Tool::Plate => {
            ui.label("Draw a");
            for (ribs, label, more) in [
                (
                    false,
                    "Plate",
                    "Draw around it. The end joins the start by itself.",
                ),
                (true, "Rib", "Draw along it."),
            ] {
                let choice = ui.selectable_label(desk.draws_ribs == ribs, label);
                if choice.on_hover_text(more).clicked() {
                    actions.push(Action::DrawRibs(ribs));
                }
            }
            if desk.dials.is_empty() {
                let hint = "Click one on the creature to tune it.";
                ui.label(RichText::new(hint).color(DIM));
            }
            skin_choice(ui, desk, actions);
        }
        Tool::String => {
            play_button(ui, desk, actions);
            if desk.dials.is_empty() {
                let hint = "Click a plate or a heart to tune how it moves.";
                ui.label(RichText::new(hint).color(DIM));
            }
        }
        Tool::Scar => {
            ui.label("Width");
            let [narrow, wide] = Studio::BRUSHES;
            let mut width = desk.brush;
            let slider = Slider::new(&mut width, narrow..=wide).show_value(false);
            if ui.add(slider).on_hover_text("[ and ]").changed() {
                actions.push(Action::Brush(width));
            }
        }
        Tool::Sculpt => {
            let mut brushes = desk.brushes;
            for brush in Brushes::ALL {
                let (label, more) = match brush {
                    Brush::Clay => ("Clay", "Builds up in flat strips. Alt digs."),
                    Brush::Crease => ("Crease", "Cuts a sharp line. Alt raises a ridge."),
                    Brush::Inflate => {
                        ("Inflate", "Swells the flesh straight out. Alt sinks it in.")
                    }
                    Brush::Smooth => ("Smooth", "Irons out lumps and creases, in the body too."),
                    Brush::Move => ("Move", "Grabs a lump and pulls it along."),
                    Brush::Folds => ("Folds", "Wrinkles the skin, most of all at the joints."),
                    Brush::Edge => ("Edge", "Sharpens a rim into a blade. Alt cuts it flat."),
                    // It is a tool of its own.
                    Brush::Scar | Brush::Paint => continue,
                };
                let choice = ui.selectable_label(brushes.picked == brush, label);
                if choice.on_hover_text(more).clicked() {
                    brushes.picked = brush;
                }
            }
            ui.separator();
            ui.label("Size");
            let [narrow, wide] = Brushes::WIDTHS;
            let mut width = brushes.width();
            let slider = Slider::new(&mut width, narrow..=wide)
                .logarithmic(true)
                .show_value(false);
            if ui
                .add(slider)
                .on_hover_text(format!("{}+wheel, or [ and ]", command()))
                .changed()
            {
                brushes.set_width(width);
            }
            // What moves goes where the hand goes.
            if brushes.picked != Brush::Move {
                ui.label("Strength");
                let mut strength = brushes.strength();
                let slider = Slider::new(&mut strength, 0.0..=1.0).show_value(false);
                let keys = format!("{}+Shift+wheel", command());
                if ui.add(slider).on_hover_text(keys).changed() {
                    brushes.set_strength(strength);
                }
            }
            if brushes != desk.brushes {
                actions.push(Action::Sculpt(brushes));
            }
        }
        Tool::Mask => mask_settings(ui, desk, actions),
        Tool::Cut => {
            ui.label(RichText::new("Undo brings it back.").color(DIM));
        }
        Tool::Fuse => {
            if desk.dots.is_empty() && !desk.is_playing {
                let hint = "Nothing touches yet. Pose two parts against each other first.";
                ui.label(RichText::new(hint).color(DIM));
            }
        }
    }
}

/// The masks to choose from, the brush, and what can be done with the mask in hand.
fn mask_settings(ui: &mut Ui, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    for (i, mask) in desk.masks.iter().enumerate() {
        let [r, g, b] = MASK_COLORS[i % MASK_COLORS.len()];
        let is_picked = desk.picked_mask == Some(i);
        // Its color, as on the creature.
        let (rect, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
        ui.painter()
            .circle_filled(rect.center(), 6.0, Color32::from_rgb(r, g, b));
        if is_picked {
            mask_name(ui, i, &mask.name, actions);
        } else if ui.selectable_label(false, &*mask.name).clicked() {
            actions.push(Action::PickMask(i));
        }
    }
    let more = "Make another mask. Each one becomes a texture of its own.";
    if ui.button("+ New mask").on_hover_text(more).clicked() {
        ui.data_mut(|data| data.insert_temp(Id::unique("mask to name"), true));
        actions.push(Action::AddMask);
    }
    ui.separator();
    let mut brush = desk.mask_brush;
    ui.label("Size");
    let [narrow, wide] = Brushes::WIDTHS;
    let slider = Slider::new(&mut brush.width, narrow..=wide)
        .logarithmic(true)
        .show_value(false);
    ui.add(slider)
        .on_hover_text(format!("{}+wheel, or [ and ]", command()));
    ui.label("Strength");
    let slider = Slider::new(&mut brush.strength, 0.05..=1.0).show_value(false);
    ui.add(slider).on_hover_text(format!(
        "How much one stroke leaves. Go over it again for more. {}+Shift+wheel",
        command()
    ));
    if brush != desk.mask_brush {
        actions.push(Action::MaskBrush(brush));
    }
    let Some((picked, mask)) = desk
        .picked_mask
        .and_then(|picked| Some((picked, desk.masks.get(picked)?)))
    else {
        return;
    };
    ui.separator();
    let mut exports = mask.exports;
    if ui
        .checkbox(&mut exports, "Export")
        .on_hover_text("Whether this mask comes out as a texture")
        .changed()
    {
        actions.push(Action::ExportMask(picked, exports));
    }
    if ui
        .button("Clear")
        .on_hover_text("Take all paint off this mask")
        .clicked()
    {
        actions.push(Action::ClearMask(picked));
    }
    if ui
        .button("Delete mask")
        .on_hover_text("Undo brings it back")
        .clicked()
    {
        actions.push(Action::RemoveMask(picked));
    }
}

/// The name of the mask in hand, to type another one.
fn mask_name(ui: &mut Ui, mask: usize, name: &str, actions: &mut Vec<Action>) {
    let id = Id::unique("mask name").with((mask, name));
    let kept = ui.data(|data| data.get_temp::<String>(id));
    let mut text = kept.unwrap_or_else(|| name.to_owned());
    let field = egui::TextEdit::singleline(&mut text)
        .id(id)
        .desired_width(120.0);
    let field = ui
        .add(field)
        .on_hover_text("Click to rename. It is also the name of the texture.");
    // Type over the name of a new one at once.
    let to_name = Id::unique("mask to name");
    if ui
        .data_mut(|data| data.remove_temp::<bool>(to_name))
        .is_some()
    {
        field.request_focus();
        let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
        let all = egui::text::CCursorRange::two(
            egui::text::CCursor::new(0),
            egui::text::CCursor::new(text.chars().count()),
        );
        state.cursor.set_char_range(Some(all));
        state.store(ui.ctx(), id);
    }
    let is_dropped = ui.input(|input| input.key_pressed(egui::Key::Escape));
    if field.lost_focus() {
        ui.data_mut(|data| data.remove::<String>(id));
        if !is_dropped && text != name {
            actions.push(Action::RenameMask(mask, text));
        }
    } else if field.changed() {
        ui.data_mut(|data| data.insert_temp(id, text));
    }
}

fn row_button(ui: &mut Ui, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    if !desk.can_row {
        return;
    }
    let button = ui
        .add(Button::new("Row").selected(desk.pulls_row))
        .on_hover_text("Repeat it along a line that you drag: armor, ribs, spines or teeth");
    if button.clicked() {
        actions.push(Action::Row(!desk.pulls_row));
    }
}

fn copy_button(ui: &mut Ui, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    if desk.can_copy {
        ui.separator();
        let more = "Makes the same on the other side, with all that is on it. From then on \
                    the mirror changes both.";
        if ui
            .button("Copy to other side")
            .on_hover_text(more)
            .clicked()
        {
            actions.push(Action::CopyAcross);
        }
    }
}

/// What the skin does over the plate in hand.
fn skin_choice(ui: &mut Ui, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    if let Some(stretches) = desk.skin_stretches {
        ui.separator();
        ui.label("Skin");
        for (choice, label, more) in [
            (
                true,
                "Stretches",
                "Pull it up, and the skin stays over it like a tent.",
            ),
            (
                false,
                "Tears",
                "Pull it up, and it breaks out through the skin.",
            ),
        ] {
            let button = ui.selectable_label(stretches == choice, label);
            if button.on_hover_text(more).clicked() {
                actions.push(Action::StretchSkin(choice));
            }
        }
    }
}

/// How firm the selected joint is, or a hint if there is none.
fn tone_setting(ui: &mut Ui, desk: &Desk<'_>, hint: &str, actions: &mut Vec<Action>) {
    let Some(mut tone) = desk.tone else {
        ui.label(RichText::new(hint).color(DIM));
        return;
    };
    let more = "How firm the flesh is where this joint folds. Soft flesh squashes into rolls. \
                Past the middle it stops the bend, sooner on a thick limb.";
    ui.label("Tone").on_hover_text(more);
    ui.label(RichText::new("soft").color(DIM));
    let slider = Slider::new(&mut tone, 0.0..=1.0).show_value(false);
    if ui.add(slider).on_hover_text(more).changed() {
        actions.push(Action::Tone(tone));
    }
    ui.label(RichText::new("dense").color(DIM));
}

/// A slider for something. Returns the value if it moved.
fn turn(ui: &mut Ui, dial: &Dial) -> Option<f32> {
    let row = ui.horizontal(|ui| {
        let mut value = dial.value;
        let [low, high] = dial.range;
        ui.label(&dial.label);
        let slider = Slider::new(&mut value, low..=high);
        // What goes in whole steps shows which one it is at.
        let counts = low >= 1.0 && low.fract() == 0.0 && high.fract() == 0.0;
        let slider = if counts {
            slider.integer()
        } else {
            slider.show_value(false)
        };
        ui.add(slider).changed().then_some(value)
    });
    row.inner
}

/// The sliders that the creature's own file defines.
fn creature_sliders(context: &Context, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    if desk.sliders.is_empty() {
        return;
    }
    Area::new(Id::unique("sliders"))
        .anchor(Align2::RIGHT_CENTER, vec2(-GAP, 0.0))
        .show(context, |ui| {
            panel().show(ui, |ui| {
                ui.label(RichText::new("Try it out").strong())
                    .on_hover_text("These go back to where they were when you close it");
                for dial in &desk.sliders {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(RichText::new(dial.label.replace('_', " ")).color(DIM));
                        let mut value = dial.value;
                        let [low, high] = dial.range;
                        let slider = Slider::new(&mut value, low..=high).show_value(false);
                        if ui.add(slider).changed() {
                            actions.push(Action::Slider(dial.label.clone(), value));
                        }
                    });
                }
            });
        });
}

/// Asks before unsaved work is lost.
fn question(context: &Context, desk: &Desk<'_>, actions: &mut Vec<Action>) {
    let modal = egui::Modal::new(Id::unique("question"))
        .frame(panel().inner_margin(Margin::same(24)))
        .backdrop_color(Color32::from_black_alpha(140));
    modal.show(context, |ui| {
        ui.set_width(380.0);
        let title = format!("Save {} first?", desk.name);
        ui.label(RichText::new(title).size(22.0).strong());
        ui.label(RichText::new("What you did since you last saved is gone otherwise.").color(DIM));
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let mut press = |button: Button<'_>, action| {
                if ui.add(button.min_size(vec2(0.0, 36.0))).clicked() {
                    actions.push(action);
                }
            };
            press(Button::new("Save").fill(OXBLOOD), Action::Save);
            press(Button::new("Don't save"), Action::Discard);
            press(Button::new("Keep working"), Action::KeepWorking);
        });
    });
}

fn chooser(context: &Context, desk: &Desk<'_>, choices: &[PathBuf], actions: &mut Vec<Action>) {
    let frame = panel().inner_margin(Margin::same(24));
    let modal = egui::Modal::new(Id::unique("chooser"))
        .frame(frame)
        .backdrop_color(Color32::from_black_alpha(110));
    let shown = modal.show(context, |ui| {
        ui.set_width(380.0);
        ui.label(RichText::new("FleshCarver").size(28.0).strong());
        ui.label(RichText::new("What are we making?").color(DIM));
        ui.add_space(6.0);
        let wide = |ui: &mut Ui, text: RichText, fill: Color32| {
            let button = Button::new(text).fill(fill);
            ui.add_sized([ui.available_width(), 44.0], button).clicked()
        };
        if wide(ui, RichText::new("New creature").size(18.0), OXBLOOD) {
            actions.push(Action::New(Clay::Torso));
        }
        if wide(ui, RichText::new("Start from a ball of clay"), RAISED) {
            actions.push(Action::New(Clay::Ball));
        }
        if !choices.is_empty() {
            ui.add_space(6.0);
            ui.label(RichText::new("Carry on with").color(DIM));
            egui::ScrollArea::vertical()
                .max_height(200.0)
                .show(ui, |ui| {
                    for path in choices {
                        let button = Button::new(shelf::name(path));
                        let size = [ui.available_width(), 32.0];
                        if ui.add_sized(size, button).clicked() {
                            actions.push(Action::Open(path.clone()));
                        }
                    }
                });
            ui.add_space(6.0);
        }
        if wide(ui, RichText::new("Open a file"), RAISED) {
            actions.push(Action::Browse);
        }
        if wide(ui, RichText::new("Play with the demo arm"), RAISED) {
            actions.push(Action::Demo);
        }
        if let Some(message) = desk.message {
            ui.label(RichText::new(message).color(ALARM));
        }
        if desk.can_go_back {
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                if ui.button("Never mind").clicked() {
                    actions.push(Action::GoBack);
                }
            });
        }
    });
    let outside = shown.backdrop_response.clicked();
    if desk.can_go_back && outside {
        actions.push(Action::GoBack);
    }
}

/// How the file of a piece is shown: `long_claw` is "Long claw".
fn piece_label(name: &str) -> String {
    let name = name.replace(['_', '-'], " ");
    let mut letters = name.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tools_stand_in_more_columns_in_a_low_window() {
        assert_eq!(tools_abreast(800.0), 1);
        // Full HD at 150%, less the title and task bars.
        assert_eq!(tools_abreast(640.0), 2);
        assert_eq!(tools_abreast(560.0), 2);
    }
}
