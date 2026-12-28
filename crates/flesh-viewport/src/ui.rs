//! The panels around the creature: the tools on the left, the file on top, the settings on
//! the right ([`side`]), and what the tool in hand does at the bottom.
//!
//! They show a [`Desk`] and answer with [`Action`]s. They change nothing themselves.

use std::{path::PathBuf, sync::Arc};

use egui::{
    Align, Align2, Area, Button, Color32, Context, CornerRadius, FontId, Frame, Id, Layout, Margin,
    Order, Pos2, RichText, Sense, Stroke, Ui, Vec2, pos2, vec2,
};
use flesh_creature::{Clay, MaskLabel};
use flesh_kernel::Pupil;
use flesh_viewport::{
    Axis, Brushes, Dial, Face, Feature, Grip, Icon, Kind, MaskBrush, MuscleKind, OrbitCamera,
    OwnSlider, Pull, Room, Tool, TurnGrip,
};

use crate::{
    about,
    app::Tunes,
    ball::{self, Spin, Spindle},
    commands,
    hand::CursorIcon,
    limits::{self, Limits},
    palette, pulls, shelf, side,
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
pub const GAP: f32 = 12.0;

/// The brush, in pixels of the window.
pub struct Ring {
    /// Where that is on the skin.
    pub at: flesh_kernel::Vec3,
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
    /// How many limbs are like the one that it is on.
    pub alike: usize,
    pub muscles: MuscleKind,
    /// What a click makes, if not a fan.
    pub feature: Option<Feature>,
    /// The pupil of the eye that was in hand last.
    pub pupil: Option<Pupil>,
    /// The color inside of the mouth that was in hand last.
    pub mouth_color: Option<[f32; 3]>,
    /// Whether that eye has a ball, and the colors of its iris and the rest.
    pub ball: Option<(bool, [[f32; 3]; 2])>,
    /// Whether it is round behind that eye where it has none.
    pub is_socket: bool,
    pub brushes: Brushes,
    /// Whether a click picks a stroke that was sculpted before, and whether one is in hand,
    /// which the brushes then are for.
    pub picks_strokes: bool,
    pub has_stroke: bool,
    /// The lines of the stroke that a click would pick, in pixels of the window.
    pub faint: Vec<Vec<[f32; 2]>>,
    pub masks: &'a [MaskLabel],
    pub picked_mask: Option<usize>,
    pub mask_brush: MaskBrush,
    /// The brush on the skin.
    pub ring: Option<Ring>,
    /// What the dials are for.
    pub tunes: Tunes,
    pub dials: Vec<Dial>,
    /// What the face can do, and how much of each there is.
    pub expressions: Vec<(Arc<str>, f32)>,
    pub can_express: bool,
    /// The expression that is being made by posing.
    pub shaped: Option<Arc<str>>,
    /// Whether a drag for that takes hold of skin wherever it starts.
    pub pulls_skin: bool,
    /// Whether a pull at the skin was in hand last.
    pub has_tug: bool,
    pub sliders: Vec<OwnSlider>,
    /// Whether the creature has a file to keep sliders in.
    pub can_make_sliders: bool,
    /// The slider that the creature is reshaped for, or `Some(None)` for a new one.
    pub shaping: Option<Option<OwnSlider>>,
    /// The slider that gets another name.
    pub naming: Option<&'a str>,
    /// Tells the form for that apart from earlier ones, which are done.
    pub form: usize,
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
    /// Whether the limits of joints are being set, and not poses.
    pub sets_limits: bool,
    /// Whether it cannot bend forward and back, bend to the side, or twist.
    pub locked_ways: [bool; 3],
    /// How far it goes each way that it can, and the most that it could.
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
    /// Whether the search for commands is open, and what was picked there last.
    pub searches: bool,
    pub recent: &'a [String],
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
    /// Whether to change old strokes instead of making new ones.
    PickStrokes(bool),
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
    Quit,
    /// Takes out what is selected.
    Delete,
    Deselect,
    /// Makes the brush or the selected joint this much wider.
    Resize(f32),
    /// Opens the search for commands, or closes it.
    Search(bool),
    /// A command with this name was picked there.
    Ran(String),
    ShowBones(bool),
    /// How strongly the bones cover what is behind them.
    BoneStrength(f32),
    Mirror(bool),
    /// Makes a twin of what is selected.
    CopyAcross,
    /// Turns the selected muscles by a quarter.
    TurnMuscles,
    /// Swaps where the selected muscles start and where they end.
    FlipMuscles,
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
    /// Shows the limits of joints to change them, or puts them away.
    SetLimits(bool),
    /// Locks one of the ways a joint turns, or lets it go.
    LockWay(TurnGrip, bool),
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
    ExportMask(bool),
    ClearMask(usize),
    RemoveMask(usize),
    MaskBrush(MaskBrush),
    DrawRibs(bool),
    StretchSkin(bool),
    Piece(String),
    /// Makes a piece of the selected limb.
    KeepPiece,
    /// Copies the selected limb to those like the one that it is on.
    GiveToAlike,
    Muscles(MuscleKind),
    Feature(Feature),
    Pupil(Pupil),
    Ball(bool),
    Socket(bool),
    MouthColor([f32; 3]),
    EyeColors([[f32; 3]; 2]),
    Dial(usize, f32),
    /// What a solid limb is colored with.
    SolidColor([f32; 3]),
    WholeLimb,
    Slider(String, f32),
    Express(Arc<str>, f32),
    /// Starts to make an expression, by what the artist calls it.
    NewExpression(String),
    EditExpression(Arc<str>),
    RenameExpression(String, String),
    DeleteExpression(Arc<str>),
    FinishExpression,
    CancelExpression,
    PullSkin(bool),
    ResetSliders,
    ShuffleSliders,
    /// From now on, all that is reshaped goes into a new slider.
    NewSlider,
    /// The same to change one.
    EditSlider(String),
    /// Its name, and the title that it goes under.
    FinishSlider(String, String),
    CancelSlider,
    DeleteSlider(String),
    /// Asks for another name for a slider, takes that, or leaves it.
    NameSlider(String),
    LabelSlider(String, String),
    KeepName,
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
        context.set_cursor_icon(shape(desk.cursor));
        cross_out(ui, desk);
    }
    file_bar(&context, desk, actions);
    view_bar(&context, desk, actions);
    let ball_at = vec2(-GAP - side::room(&context), UNDER_FILE_BAR);
    ball::show(&context, desk, ball_at, actions);
    tool_bar(&context, desk, actions);
    tray(&context, desk);
    side::show(&context, desk, actions);
    if let Some(choices) = desk.choices {
        chooser(&context, desk, choices, actions);
    }
    if desk.asks_to_save {
        question(&context, desk, actions);
    }
    palette::show(&context, desk, actions);
    about::show(&context);
}

/// The pointer in egui's words.
fn shape(cursor: CursorIcon) -> egui::CursorIcon {
    match cursor {
        CursorIcon::Default => egui::CursorIcon::Default,
        CursorIcon::Copy => egui::CursorIcon::Copy,
        CursorIcon::Alias => egui::CursorIcon::Alias,
        CursorIcon::Crosshair => egui::CursorIcon::Crosshair,
        CursorIcon::Grab => egui::CursorIcon::Grab,
        CursorIcon::Grabbing => egui::CursorIcon::Grabbing,
        CursorIcon::Move => egui::CursorIcon::Move,
        CursorIcon::NotAllowed => egui::CursorIcon::NotAllowed,
        CursorIcon::PointingHand => egui::CursorIcon::PointingHand,
        CursorIcon::ResizeHorizontal => egui::CursorIcon::ResizeHorizontal,
        CursorIcon::ResizeVertical => egui::CursorIcon::ResizeVertical,
        CursorIcon::ResizeNwSe => egui::CursorIcon::ResizeNwSe,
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
    let faint = desk.faint.iter().map(|line| (line, 3.5, 1.5, BONE));
    let marks = desk.marks.iter().map(|mark| (mark, 5.0, 2.5, OUT));
    for (mark, edge, line, color) in faint.chain(marks) {
        for (width, color) in [(edge, PANEL), (line, color)] {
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
                    // A long one would push the rest under the next bar.
                    let name = egui::Label::new(RichText::new(desk.name).strong()).truncate();
                    ui.scope(|ui| {
                        ui.set_max_width(120.0);
                        ui.add(name);
                    });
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
pub fn command() -> &'static str {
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
                    let [keys, _] = commands::search_keys();
                    let find = format!("Find any tool or command ({})", keys.label());
                    press(true, "Find", find, Action::Search(true));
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
                });
            });
        });
}

/// The space that the file bar takes, with the gaps around it.
pub const UNDER_FILE_BAR: f32 = 68.0;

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

/// What the tool in hand does, at the bottom between the tools and the settings.
fn tray(context: &Context, desk: &Desk<'_>) {
    let id = Id::unique("tray");
    let size = || context.memory(|memory| memory.area_rect(id).map(|rect| rect.size()));
    let last_size = size();
    let window = context.content_rect();
    let abreast = tools_abreast(window.height()) as f32;
    let left = 2.0 * GAP + 18.0 + 66.0 * abreast;
    let right = side::room(context).max(110.0) + GAP;
    let room = window.width() - left - right;
    Area::new(id)
        .anchor(Align2::CENTER_BOTTOM, vec2(0.5 * (left - right), -GAP))
        .show(context, |ui| {
            // What the frames take.
            ui.set_max_width((room - 30.0).min(620.0));
            if let Some(message) = desk.message {
                ui.vertical_centered(|ui| {
                    panel().show(ui, |ui| ui.label(RichText::new(message).color(ALARM)));
                });
            }
            let frame = panel().inner_margin(Margin::symmetric(14, 8));
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 4.0;
                let card = desk.tool.card();
                let hint = match desk.tool {
                    Tool::Pose if desk.shaped.is_some() => {
                        "Drag the face to where this takes it. Press Done when it is there."
                    }
                    Tool::Pose if desk.sets_limits => limits::HINT,
                    Tool::Pose => pulls::hint(desk.pull),
                    Tool::Sculpt if desk.picks_strokes => {
                        "Click a stroke and drag it over the skin. Delete takes it out. Esc goes \
                         back to sculpting."
                    }
                    _ => card.hint,
                };
                ui.label(hint);
                let hint = "Drag beside the creature to turn it, or right-drag to turn around a \
                            spot. Scroll: zoom. Shift-drag: slide.";
                ui.label(RichText::new(hint).color(DIM).size(12.0));
            });
        });
    // It is placed by the size it had last, so after a change it has to be laid out again.
    if size() != last_size {
        context.request_discard("the tray changed its size");
    }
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
        ui.horizontal(|ui| {
            about::picture(ui, 64.0);
            ui.vertical(|ui| {
                ui.add_space(6.0);
                ui.label(RichText::new("FleshCarver").size(28.0).strong());
                ui.label(RichText::new("What are we making?").color(DIM));
            });
        });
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
        ui.horizontal(|ui| {
            if ui.button("About").clicked() {
                about::open(context);
            }
            if desk.can_go_back {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    if ui.button("Never mind").clicked() {
                        actions.push(Action::GoBack);
                    }
                });
            }
        });
    });
    let outside = shown.backdrop_response.clicked();
    if desk.can_go_back && outside && !about::is_open(context) {
        actions.push(Action::GoBack);
    }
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
