//! The hand on the table: what every press, drag and key does.

use std::{
    cell::Cell,
    f32::consts::TAU,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use flesh_mesh::{Print, Size};

use crate::settings::FLOPPY;
use crate::studio::{Trimmed, WHOLE, Webbed};
use crate::{
    Anatomy, Axis, Brushes, Deed, Dial, Face, Feature, Frame, Glide, Grip, Ground, HairWay,
    HungString, KnotKind, Light, Looks, Markers, MaskBrush, MuscleHold, OrbitCamera, Part, Pulled,
    Room, Strung, Studio, Tied, Tool, Turn, TurnGrip,
    commands::{self, Hold},
    desk::{self, Action, Desk, Limits, Look, Saved, Spin, Spindle, Sun},
    export::{self, Parcel, Settings, export},
    expressions,
    hand::{Bend, CursorIcon, Key, Modifiers, MouseButton, Pen, Point, Sheet},
    prefabs::{self, Picture, Prefab},
    prefs,
    recovery::{self, Answer, Keeper, Leftover, Work},
    shelf::{self, Creature},
    trip::Step,
    watch::Watch,
};
use flesh_creature::pieces;
use flesh_creature::{Clay, SaveError, Unit};
use flesh_kernel::{Brush, Follow, Form, JointId, Meeting, Sac, Vec3};

mod animate;
mod reload;
mod trips;

use animate::{Animate, keeps_stage};
use reload::Reload;
use trips::Travel;

/// How close to a joint counts as on it, in pixels of a window 900 high. The
/// markers are drawn at the same scale.
/// What to say when a brush meets a mask that is locked.
const LOCKED: &str = "This mask is locked. Turn Lock off in the Mask tool to change it.";
const HANDLE_REACH: f32 = 12.0;
/// How far a hand shakes in a click, in points.
const SHAKE: f64 = 4.0;
/// A drag that starts this close beside the creature still takes hold of its edge, in points.
const BESIDE: f64 = 7.0;
/// The second click has to come this soon to count with the first.
const DOUBLE: Duration = Duration::from_millis(500);

/// How far the view turns for a drag as long as the window is high, in radians.
const TURN: f32 = 4.0;
/// How much closer the view comes for a drag over the height of the window, and how much a
/// brush grows, both as powers of e.
const ZOOM: f32 = 3.0;
const KNOB: f32 = 4.0;
/// The same for the light. It goes about as fast as the hand on the globe that it moves on.
const LIGHT_TURN: f32 = 4.0;
/// How long the view takes to go somewhere by itself.
const GLIDE_SECONDS: f32 = 0.25;

/// How long it takes to play a movement, there and back.
const PLAY_SECONDS: f32 = 4.0;

/// Loose plates never swing for longer than this at once, in seconds.
const LONGEST_FRAME: f32 = 0.1;

const FAN_STAYS: &str = "Something else in the creature's file keeps this from changing.";

const NAME_NEEDED: &str = "It needs a name of its own that starts with a letter.";

const TURNING_STAYS: &str = "Something else in the creature's file sets how this turns.";

/// How many steps a drag may take to get to where the hand is.
const SETTLING: u32 = 2;

/// How many commands the search remembers.
const RECENT: usize = 6;
/// How long a message stays.
const MESSAGE_SECONDS: u64 = 6;
/// How long to wait before looking again whether new clay is done.
const CLAY_CHECK: Duration = Duration::from_millis(100);
/// The same for a move that is being worked out.
const TAKE_CHECK: Duration = Duration::from_millis(50);
/// The same for what is being measured for the brush.
const SURVEY_CHECK: Duration = Duration::from_millis(15);

/// What was picked outside the window: a file in one of the system's dialogs, or Quit.
#[derive(Debug)]
pub enum Picked {
    Open(PathBuf),
    SaveAs(PathBuf),
    Export {
        path: PathBuf,
        order: Parcel,
    },
    Print {
        path: PathBuf,
        print: Print,
    },
    /// Where a limb is kept as a piece.
    Piece(PathBuf),
    /// Where the creature is kept to start others from.
    Body(PathBuf),
    /// An export is done, or went wrong.
    Exported(String),
    /// Something may have written to the creature's file.
    Touched,
    /// The picture of a file is done.
    Drawn(PathBuf, Picture),
    /// From the Dock, or by logging out.
    #[cfg(target_os = "macos")]
    Quit,
}

/// What waits until a name that was being typed has been taken over.
#[derive(Clone, Debug)]
enum AfterTyping {
    Save,
    SaveAs,
    PutAway(Next),
}

/// What to do once nothing can be lost by putting the creature away.
#[derive(Clone, Debug)]
enum Next {
    New(Clay),
    From(String),
    Demo,
    Open(PathBuf),
    Quit,
}

/// Something that the app cannot do by itself. What comes of it goes to [`App::pick_up`].
pub enum Errand {
    /// Asks for a file.
    File {
        dialog: Box<rfd::AsyncFileDialog>,
        /// Whether it is for writing.
        saves: bool,
        picked: Box<dyn FnOnce(PathBuf) -> Picked + Send>,
    },
    /// Takes a while, so it is done on the side.
    Work(Box<dyn FnOnce() -> Picked + Send>),
    /// Looks every [`Watch::PAUSE`] until it is over, and brings [`Picked::Touched`] whenever
    /// the look says so.
    Watch(Watch),
}

/// The table with the creature on it. Whatever opens the window tells it what the hand does,
/// shows its [`Desk`], and draws its [`Frame`].
///
/// Without a file for the creature, it first asks which one to work on.
pub fn start(creature: Creature, camera: OrbitCamera, show_bones: bool) -> App {
    start_in(recovery::folder(), creature, camera, show_bones)
}

/// The same, with another folder for the copies that outlive a crash, or none at all.
pub fn start_in(
    folder: Option<PathBuf>,
    creature: Creature,
    camera: OrbitCamera,
    show_bones: bool,
) -> App {
    let is_asking = creature.is_sample;
    let camera = between_panels(camera);
    App {
        has_own_place: false,
        errands: Vec::new(),
        wants_drawing: Cell::new(true),
        is_covered: false,
        is_typing: false,
        leaves_field: false,
        unfolds: false,
        forms: 0,
        sheet: Sheet::default(),
        keeping: None,
        travel: Travel::default(),
        crashed: folder.as_deref().map_or(Vec::new(), recovery::leftovers),
        keeper: Keeper::start(folder),
        choices: is_asking.then(shelf::creatures),
        is_drawing: false,
        prefabs: if is_asking {
            prefabs::all(false)
        } else {
            Vec::new()
        },
        has_begun: !is_asking,
        tool: first_tool(creature.is_new && !creature.is_sample),
        studio: creature.studio,
        path: creature.path,
        is_new: creature.is_new,
        notices: creature.notices,
        home: camera,
        camera,
        looks: Looks::default(),
        spot: None,
        turn: None,
        gliding: None,
        ground: None,
        tall: None,
        shows_ground: prefs::shows_ground(),
        parked: None,
        aim: None,
        bone_strength: prefs::bone_strength(),
        show_bones,
        lit_bone: None,
        limb_follows: true,
        has_pen: false,
        touched: None,
        modifiers: Modifiers::default(),
        cursor: Point::default(),
        aside: [0.0; 2],
        pen: None,
        grabbed_at: Point::default(),
        rested: None,
        pressed_at: Point::default(),
        trail: Vec::new(),
        pressed: 1.0,
        holds: Vec::new(),
        knob: None,
        heading: None,
        is_dragged: false,
        tuned: None,
        drag: None,
        clicked: None,
        muscles_before: Vec::new(),
        splits: None,
        grip: None,
        limit: None,
        hovered: None,
        doomed: Vec::new(),
        hinted: Vec::new(),
        bulge_hint: None,
        held_knot: None,
        was_making: false,
        pointer: CursorIcon::Default,
        selected: None,
        is_whole: false,
        picks_strokes: false,
        stroke_under: None,
        is_repeat: false,
        tuning: None,
        playing: None,
        animate: Animate::default(),
        swung: None,
        wobbled: None,
        is_unsaved: false,
        is_unchecked: true,
        save_error: None,
        reload: Reload::default(),
        next: None,
        is_done: false,
        message: None,
        renamed: None,
        naming: None,
        after_typing: None,
        searches: false,
        print: Print::default(),
        asks_to_print: false,
        order: Parcel {
            in_layers: false,
            side: export::NORMAL,
        },
        asks_to_export: false,
        recent: Vec::new(),
        changed: false,
    }
}

/// Where to look at a creature from at first.
pub fn first_view(studio: &Studio, is_new: bool) -> OrbitCamera {
    let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
    if is_new {
        // Leave room to pull limbs into, and look straight on, so that they come out
        // upright and level.
        let is_ball = studio.handles().len() == 1;
        camera.zoom(if is_ball { -1.3 } else { -0.6 });
        (camera.yaw, camera.pitch) = (0.0, 0.0);
    }
    camera
}

/// The same view, drawn back and to the left so that the panels do not cover the creature.
fn between_panels(mut camera: OrbitCamera) -> OrbitCamera {
    camera.zoom(-0.25);
    camera.pan(-0.12, -0.02);
    camera
}

/// Takes that back.
fn without_panels(mut camera: OrbitCamera) -> OrbitCamera {
    camera.pan(0.12, 0.02);
    camera.zoom(0.25);
    camera
}

fn first_tool(is_new: bool) -> Tool {
    // There is nothing to pose yet.
    if is_new { Tool::Grow } else { Tool::default() }
}

/// What the handles around the selection belong to.
#[derive(Clone, Copy)]
enum GizmoOf {
    Plate,
    /// With its first joint.
    Limb(JointId),
    /// With its handle.
    Joint(usize),
}

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    /// Up to come closer, down to step back.
    Zoom,
    Joint,
    Muscle,
    Strap,
    /// Muscles that are being laid, moved, turned or sized.
    Muscles,
    Fat,
    /// Guts.
    Sac,
    /// A click that picks the limb for veins to grow on.
    VeinLimb,
    Shape,
    Fan,
    Eye,
    Jaw,
    /// Skin between limbs that is pulled further out.
    Web,
    /// A line for a web, or the web that comes out of it.
    Line,
    /// A jaw or an eyelid that is being posed.
    Face,
    /// Skin that is being pulled for an expression.
    Tug,
    Paint,
    Sculpt,
    /// A lock of hair.
    Lock,
    /// A stroke that was made before.
    Stroke,
    /// A line to slice something off with.
    Trim,
    Plate,
    /// Something that the select tool moves.
    Part,
    /// Several of them.
    Group,
    /// How far a joint turns, or which way.
    Limit,
    /// A row of copies.
    Row,
    /// A box around what to select.
    Box,
    /// The bare skin, where only a click means something.
    Bare,
    String,
    Orbit,
    Pan,
    /// The press did it all.
    Done,
}

/// The light on its way to another place. Nothing on the creature is in hand then.
struct Aim {
    /// Where the light and the pointer were.
    from: Light,
    start: Point,
    /// What to go back to if it was a mistake.
    before: Option<Light>,
    /// The middle of the creature.
    around: Vec3,
    /// Whether it ends with the key. Otherwise it takes a click.
    is_held: bool,
}

/// Something that can be taken off the creature.
enum Target {
    String(Arc<str>),
    /// The one under the cursor.
    Scar,
    /// A lock of hair, cut off this far along it.
    Lock([usize; 2], f32),
    Plate(Arc<str>),
    Eye(Arc<str>),
    /// The one that is being tuned.
    Mouth,
    /// The pull at the skin that was in hand last.
    Tug,
    /// The guts that were in hand last.
    Sac,
    /// A strung muscle.
    Strap(Arc<str>),
    /// Skin between limbs.
    Web(Arc<str>),
    Joint(usize),
    /// A whole limb, by its first joint.
    Limb(JointId),
    /// A corner of the selected plate.
    Corner(usize),
    /// A hole in the selected plate.
    Hole(usize),
}

/// A slider in hand. What it does is one step to undo when it is let go.
#[derive(Clone, Copy, PartialEq)]
enum Tuning {
    Joint,
    Stroke,
    Veins,
    Dial,
    /// What a mask looks like.
    Finish,
    /// How much of an expression there is.
    Expression,
    /// How strongly the bones show.
    Bones,
    Floor,
}

/// How often to look whether scales are ready to put on.
const LAYING: Duration = Duration::from_millis(60);

/// What the dials are for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tunes {
    Row,
    /// A limb that was split in two.
    Split,
    /// A strung muscle.
    Strap,
    Plate,
    String,
    /// How loose a limb is.
    Loose,
    /// A hand, fin or bunch of heads.
    Fan,
    Eye,
    Mouth,
    /// Scales and the like.
    Skin,
    /// The skin between two limbs.
    Web,
    /// How solid a limb is, and the muscle that all of a bone wears.
    Limb,
    /// The lock of hair in hand, or the next one.
    Lock,
    /// How far a pull on the skin reaches.
    Shape,
    Nothing,
}

pub struct App {
    /// Whether the Sculpt tool changes strokes that are there instead of making new ones.
    picks_strokes: bool,
    /// The stroke that a click would pick.
    stroke_under: Option<usize>,
    /// Whether the press was on the stroke that was picked already.
    is_repeat: bool,
    /// What the window has to do for it.
    errands: Vec<Errand>,
    /// Whether something looks different now.
    wants_drawing: Cell<bool>,
    /// Whether the panels lie beside the creature and not over it.
    has_own_place: bool,
    /// Whether the cursor is over a panel.
    is_covered: bool,
    /// Whether a field in the panels has the keyboard.
    is_typing: bool,
    /// Whether that field has to give it back.
    leaves_field: bool,
    /// Whether the settings have to be in sight.
    unfolds: bool,
    /// How many times the form for a slider was opened.
    forms: usize,
    sheet: Sheet,
    /// The joint whose limb is about to become a piece.
    keeping: Option<String>,
    /// Records what the hand does, while someone wants that.
    travel: Travel,
    /// What crashes left behind, until the artist has decided about it.
    crashed: Vec<Leftover>,
    /// Has a copy of unsaved work, in case of the next one.
    keeper: Keeper,
    studio: Studio,
    path: Option<PathBuf>,
    /// Whether that file does not exist yet.
    is_new: bool,
    notices: Vec<String>,
    /// The creatures to choose from, while choosing one.
    choices: Option<Vec<PathBuf>>,
    prefabs: Vec<Prefab>,
    /// Whether a picture of one of them is on its way.
    is_drawing: bool,
    /// Whether one has been chosen before.
    has_begun: bool,
    home: OrbitCamera,
    camera: OrbitCamera,
    /// The views to go back to.
    looks: Looks,
    /// Where the artist was before stepping back.
    spot: Option<OrbitCamera>,
    /// The turn of the view that is going on.
    turn: Option<Turn>,
    /// Where the view is going by itself, and since when.
    gliding: Option<(Glide, Instant)>,
    /// The grid on the floor, sized for the creature as it was when it was last still.
    ground: Option<Ground>,
    /// How tall it was then, at rest and as it is sculpted.
    tall: Option<f32>,
    shows_ground: bool,
    /// Where the light stays, or `None` while it goes along with the view.
    parked: Option<Light>,
    /// The light being moved.
    aim: Option<Aim>,
    tool: Tool,
    show_bones: bool,
    /// How strongly the bones cover what is behind them.
    bone_strength: f32,
    /// The ends of the bone under the pointer.
    lit_bone: Option<[Vec3; 2]>,
    limb_follows: bool,
    has_pen: bool,
    /// The joint that was taken hold of last, by name.
    touched: Option<String>,
    modifiers: Modifiers,
    cursor: Point,
    /// How far from the cursor a drag that just missed the creature took hold of it.
    aside: [f64; 2],
    /// What the pen does, if there is one on the tablet.
    pen: Option<Pen>,
    /// Where the cursor was when it last took hold of a joint.
    grabbed_at: Point,
    /// How the hand was at the last step of a drag, and for how many it has been like that.
    rested: Option<(Point, Modifiers, OrbitCamera, u32)>,
    /// Where the button went down.
    pressed_at: Point,
    /// Where the pointer went with a brush in hand and the brush did not go yet, from where
    /// the brush is.
    trail: Vec<(Point, f32)>,
    /// How hard the pen pressed at the last place that the pointer was.
    pressed: f32,
    /// Keys that are down and make a drag do something else.
    holds: Vec<Hold>,
    /// Where the pointer is while it sizes the brush, which stays where it is.
    knob: Option<Point>,
    /// The way it went last, in pixels.
    heading: Option<[f64; 2]>,
    /// Whether the pointer went far enough since then to be more than a click.
    is_dragged: bool,
    /// What the Select tool picked, if it is no joint, plate or strung muscle.
    tuned: Option<Tunes>,
    /// The button that started the drag, and what it does.
    drag: Option<(MouseButton, Drag)>,
    /// What was clicked last, where and when. A second click makes a corner sharp, or a
    /// hole in a plate.
    clicked: Option<(Option<Grip>, [f32; 2], Instant)>,
    /// The muscles that were selected before the press.
    muscles_before: Vec<Arc<str>>,
    /// The bone, by the joint it ends at, that a click would put a joint on.
    splits: Option<usize>,
    /// The part of the gizmo in hand, or the one a click would grab.
    grip: Option<Grip>,
    /// The mark on a joint's limits in hand, or the one a click would grab.
    limit: Option<TurnGrip>,
    /// The joint in hand, or the one a click would grab.
    hovered: Option<usize>,
    /// What a click would cut off.
    doomed: Vec<Vec3>,
    /// The dots of a muscle that is not selected, which a drag from here would move.
    hinted: Vec<Vec3>,
    /// The end of the bone under the pointer, if a limb's own muscle is on it.
    bulge_hint: Option<usize>,
    /// The dot of the selected muscle that a press takes hold of, or that is in hand.
    held_knot: Option<KnotKind>,
    /// Whether the key that makes things has been down since the press.
    was_making: bool,
    pointer: CursorIcon,
    /// The name of the joint that was last taken hold of.
    selected: Option<String>,
    /// Whether the whole limb of that joint is.
    is_whole: bool,
    tuning: Option<Tuning>,
    /// When it started playing, counted as if from rest.
    playing: Option<Instant>,
    animate: Animate,
    /// When loose plates last swung, while they do.
    swung: Option<Instant>,
    /// The same for loose flesh.
    wobbled: Option<Instant>,
    /// Whether anything was changed since the creature was last on disk.
    is_unsaved: bool,
    /// Whether that has to be worked out again.
    is_unchecked: bool,
    /// Why it could not be saved, until it can.
    save_error: Option<String>,
    reload: Reload,
    /// What waits for an answer about unsaved work.
    next: Option<Next>,
    /// Whether the window can close.
    is_done: bool,
    /// Something to tell the artist, and until when.
    message: Option<(String, Instant)>,
    /// A mask that gets another name once the stroke in hand is done.
    renamed: Option<Action>,
    /// The slider that gets another name.
    naming: Option<String>,
    after_typing: Option<AfterTyping>,
    /// Whether the search for commands is open.
    searches: bool,
    /// How the last creature was printed, and whether that is being asked.
    print: Print,
    asks_to_print: bool,
    /// The same for exports.
    order: Parcel,
    asks_to_export: bool,
    /// The names of the commands that were picked there, the last one first.
    recent: Vec<String>,
    /// Whether the creature differs from what the screen has.
    changed: bool,
}

impl App {
    fn redraw(&self) {
        self.wants_drawing.set(true);
    }

    fn say(&mut self, message: impl Into<String>) {
        let until = self.now() + Duration::from_secs(MESSAGE_SECONDS);
        self.message = Some((message.into(), until));
        self.redraw();
    }

    /// Whether the creature is in the middle of a movement.
    fn is_busy(&self) -> bool {
        self.drag.is_some()
            || self.tuning.is_some()
            || self.playing.is_some()
            || self.swung.is_some()
            || self.wobbled.is_some()
    }

    /// Works out whether there is anything to save, once the hand is still.
    fn check_unsaved(&mut self) {
        self.is_unchecked |= self.changed;
        if !self.is_unchecked || self.is_busy() {
            return;
        }
        self.is_unchecked = false;
        let draft = self.studio.unsaved();
        self.hear_edit(draft.as_ref());
        self.is_unsaved = draft.is_some();
        let path = self.path.as_ref();
        self.keeper.keep(draft.zip(path).map(|(draft, path)| Work {
            path: path.clone(),
            is_new: self.is_new,
            draft,
        }));
    }

    /// Goes on to this moment. Call it before drawing.
    pub fn go_on_to(&mut self, now: Instant) {
        let now = self.hear_image(now);
        self.follow_trail();
        if self
            .message
            .as_ref()
            .is_some_and(|(_, until)| *until <= now)
        {
            self.message = None;
        }
        if let Some(start) = self.playing.filter(|_| self.animate.is_on) {
            self.play_on(now.saturating_duration_since(start).as_secs_f32());
        } else if let Some(start) = self.playing {
            let seconds = now.saturating_duration_since(start).as_secs_f32();
            let phase = seconds / PLAY_SECONDS * TAU;
            self.studio.play(0.5 - 0.5 * phase.cos(), seconds);
            self.changed = true;
        }
        self.back_on_stage();
        self.tend_take();
        self.glide(now);
        self.swing(now);
        self.changed |= self.studio.change_hide();
        self.changed |= self.studio.tend_clay();
        self.check_unsaved();
        self.watch();
        self.reload();
        let rests = self.drag.is_some() && self.rests();
        match self.drag {
            Some(_) if rests => {}
            Some((_, Drag::Joint)) => self.pull(),
            Some((_, Drag::Muscle)) => self.pull_muscle(),
            Some((_, Drag::Strap)) => self.pull_strap(),
            Some((_, Drag::Muscles)) => self.pull_muscles(),
            Some((_, Drag::Fat)) => self.pull_fat(),
            Some((_, Drag::Sac)) => self.pull_sac(),
            Some((_, Drag::Shape)) => self.pull_shape(),
            Some((_, Drag::Fan)) => self.pull_fan(),
            Some((_, Drag::Eye)) => self.pull_eye(),
            Some((_, Drag::Jaw)) => self.pull_jaw(),
            Some((_, Drag::Web)) => self.pull_web(),
            Some((_, Drag::Line)) => self.pull_line(),
            Some((_, Drag::Face)) => self.pull_face(),
            Some((_, Drag::Tug)) => self.pull_tug(),
            Some((_, Drag::Part)) => self.pull_part(),
            Some((_, Drag::Group)) => self.pull_group(),
            Some((_, Drag::Limit)) => self.pull_limit(),
            Some((_, Drag::Row)) => self.pull_row(),
            Some((_, Drag::Sculpt)) => self.pull_lump(),
            Some((_, Drag::Stroke)) => self.pull_stroke(),
            Some(_) => {}
            None => self.point(),
        }
        self.wobble(now);
        self.press_flat();
        let is_pointing = !self.is_steering() && self.aim.is_none() && !self.is_over_panel();
        self.lit_bone = match self.drag {
            None if is_pointing => self.bone_under_cursor(),
            Some((_, Drag::Joint)) => self.bone_under_cursor(),
            _ => None,
        }
        .filter(|_| self.playing.is_none());
    }

    /// Where the brush is on the skin, if its ring shows.
    pub fn set_brush(&mut self, at: Option<Vec3>) {
        self.studio
            .sculpt_hover(at.filter(|_| self.tool == Tool::Sculpt));
    }

    /// Does what the artist asked for with the panels. `is_pressing` is whether a button of the
    /// mouse is still down.
    pub fn answer(&mut self, actions: Vec<Action>, answer: Option<Answer>, is_pressing: bool) {
        self.hear_answer(&actions, is_pressing);
        if let Some(answer) = answer {
            self.recover(answer);
        }
        for action in actions {
            self.act(action);
        }
        match self.after_typing.take() {
            Some(AfterTyping::Save) => self.act(Action::Save),
            Some(AfterTyping::SaveAs) => self.act(Action::SaveAs),
            Some(AfterTyping::PutAway(next)) => self.put_away(next),
            None => {}
        }
        if self.is_done {
            return;
        }
        if self.tuning.is_some() && !is_pressing {
            self.finish_tuning();
        }
    }

    /// What to draw, and whether nothing moves.
    pub fn frame(&mut self) -> (Frame, bool) {
        self.hear_thought();
        if let Some(why) = self.studio.take_astray() {
            self.say(format!("{why}, so this went on the plain creature."));
        }
        let selected = self.selected();
        let is_still = self.drag.is_none()
            && self.playing.is_none()
            && self.swung.is_none()
            && self.wobbled.is_none()
            && self.gliding.is_none()
            && self.turn.is_none()
            && self.aim.is_none()
            && self.tuning.is_none();
        // While a hand is on the creature, the squares on the ground keep their size.
        if self.changed && is_still {
            self.ground = None;
            self.tall = None;
        }
        if self.tall.is_none() {
            self.tall = Some(self.studio.sculpted_height());
        }
        if self.shows_ground && self.ground.is_none() {
            self.ground = Some(Ground::on(self.studio.standing_on(), self.studio.flesh()));
        }
        let shows_joints = self.show_bones || self.finds_hidden_bones();
        // Smooth edges cost four times as much. Skip them while things move, and
        // on dense displays where the pixels are too small to need it.
        let is_coarse = self.sheet.scale < 1.5;
        let frame = Frame {
            camera: self.camera,
            size: self.sheet.size,
            samples: if is_still && is_coarse { 2 } else { 1 },
            show_bones: self.show_bones,
            bone_strength: self.bone_strength,
            lit_bone: self.lit_bone,
            hot_handle: self.hovered.or(selected).filter(|_| shows_joints),
            // Marks and x-rays would get in the way of the show.
            tool: match self.playing {
                Some(_) => Tool::Scar,
                None => self.tool,
            },
            ground: self.ground.filter(|_| self.shows_ground),
            light: self.light(),
        };
        (frame, is_still)
    }

    /// The creature, if it is not what was drawn last.
    pub fn changed(&mut self) -> Option<&Studio> {
        let has_changed = std::mem::take(&mut self.changed);
        self.is_unchecked |= has_changed;
        has_changed.then_some(&self.studio)
    }

    /// When to draw again if nothing happens until then.
    pub fn next_change(&mut self, now: Instant) -> Option<Instant> {
        let is_moving = self.playing.is_some()
            || self.swung.is_some()
            || self.wobbled.is_some()
            || self.gliding.is_some();
        let message_ends = self.message.as_ref().map(|(_, until)| *until);
        let clay_comes = self.studio.is_remaking().then(|| now + CLAY_CHECK);
        let survey_comes = self.studio.tend_surveys().then(|| now + SURVEY_CHECK);
        let take_comes = self.studio.take_done().map(|_| now + TAKE_CHECK);
        let laid = self.studio.is_laying().then(|| now + LAYING);
        let moves = is_moving.then_some(now);
        moves
            .into_iter()
            .chain(message_ends)
            .chain(clay_comes)
            .chain(survey_comes)
            .chain(laid)
            .chain(take_comes)
            .min()
    }

    pub fn studio(&self) -> &Studio {
        &self.studio
    }

    /// Whether the search for commands is open. All keys are for its field then.
    pub fn searches(&self) -> bool {
        self.searches
    }

    pub fn set_sheet(&mut self, sheet: Sheet) {
        if sheet != self.sheet {
            self.hear(|| Step::Sheet(sheet));
        }
        self.sheet = sheet;
    }

    /// Tells it that the panels lie beside the creature, so that it goes in the middle.
    pub fn give_own_place(&mut self) {
        self.has_own_place = true;
        self.home = without_panels(self.home);
        self.camera = without_panels(self.camera);
    }

    /// Where to look at the creature from, for one that would see it if there were no panels.
    fn framed(&self, camera: OrbitCamera) -> OrbitCamera {
        if self.has_own_place {
            // The view fits the height, and a narrow one must not cut off the sides.
            let [width, height] = self.sheet.size.map(|side| side as f32);
            let distance = camera.distance * (height / width).max(1.0);
            OrbitCamera { distance, ..camera }
        } else {
            between_panels(camera)
        }
    }

    /// Whether a panel covers the creature where the cursor is, and whether a field in the
    /// panels has the keyboard. Say so before anything else that may have changed it.
    pub fn set_panels(&mut self, is_covered: bool, is_typing: bool) {
        if (self.is_covered, self.is_typing) != (is_covered, is_typing) {
            self.hear(|| Step::Panels {
                is_covered,
                is_typing,
            });
        }
        (self.is_covered, self.is_typing) = (is_covered, is_typing);
    }

    /// Whether something looks different since this was last asked.
    pub fn wants_drawing(&self) -> bool {
        self.wants_drawing.take()
    }

    /// Whether the field that has the keyboard has to give it back, since this was last asked.
    pub fn leaves_field(&mut self) -> bool {
        std::mem::take(&mut self.leaves_field)
    }

    /// Whether the settings have to be unfolded now.
    pub fn unfolds(&mut self) -> bool {
        std::mem::take(&mut self.unfolds)
    }

    pub fn errands(&mut self) -> Vec<Errand> {
        self.draw_next();
        std::mem::take(&mut self.errands)
    }

    /// Whether the window can close.
    pub fn is_done(&self) -> bool {
        self.is_done
    }

    /// Whether it is asking what to do with unsaved work.
    pub fn asks_to_save(&self) -> bool {
        self.next.is_some()
    }

    /// Whether it is asking which creature to keep, the one here or the one in the file.
    pub fn asks_which(&self) -> bool {
        self.reload.asks && self.next.is_none()
    }

    pub fn is_unsaved(&self) -> bool {
        self.is_unsaved
    }

    pub fn leftover(&self) -> Option<&Leftover> {
        self.crashed.first()
    }

    /// Lets what is loose swing while the body moves, and after that until they are still.
    fn swing(&mut self, now: Instant) {
        if self.studio.shows_take() {
            self.swung = None;
            return;
        }
        let is_posing = self.tool == Tool::Pose && matches!(self.drag, Some((_, Drag::Joint)));
        let is_moving = self.playing.is_some() || is_posing;
        if !is_moving && self.swung.is_none() {
            return;
        }
        if self.swung.is_none() {
            // Where everything was the last time does not matter anymore.
            self.studio.steady();
        }
        let since = self.swung.map_or(0.0, |then| (now - then).as_secs_f32());
        let swings = self.studio.sway(since.min(LONGEST_FRAME));
        self.changed |= swings;
        self.swung = (is_moving || swings).then_some(now);
    }

    /// Lets loose flesh hang and ripple while the body moves, and after that until it is still.
    fn wobble(&mut self, now: Instant) {
        if self.studio.shows_take() {
            self.wobbled = None;
            return;
        }
        let is_posing = self.tool == Tool::Pose && matches!(self.drag, Some((_, Drag::Joint)));
        let is_moving = self.playing.is_some() || is_posing || self.swung.is_some();
        if !is_moving && self.wobbled.is_none() {
            return;
        }
        if self.wobbled.is_none() {
            self.studio.pause_wobble();
        }
        let since = self.wobbled.map_or(0.0, |then| (now - then).as_secs_f32());
        let wobbles = self.studio.wobble(since.min(LONGEST_FRAME));
        self.changed |= wobbles;
        self.wobbled = (is_moving || wobbles).then_some(now);
    }

    /// Lets flesh go flat on the ground while the creature is posed or plays, and not while it
    /// is worked on.
    fn press_flat(&mut self) {
        let is_tuning = matches!(self.tuning, Some(Tuning::Floor));
        if self.tool == Tool::Pose || self.playing.is_some() || self.swung.is_some() || is_tuning {
            self.changed |= self.studio.press_flat();
        }
    }

    pub fn desk(&self) -> Desk<'_> {
        let [width, height] = self.sheet.size.map(|side| side as f32);
        let selected = self.selected();
        let pixels = |at: &Vec3| {
            let [x, y] = self.camera.locate(*at);
            [0.5 * width + x * height, (0.5 - y) * height]
        };
        let strings = match self.tool {
            Tool::String | Tool::Cut if self.playing.is_none() => self.studio.strings(&self.camera),
            _ => Vec::new(),
        };
        let strings = strings.iter().map(|string| desk::Line {
            points: string.points.iter().map(pixels).collect(),
            bunch: string.bunch.iter().map(pixels).collect(),
            bead: string.bead.as_ref().map(pixels),
            pull: string.pull,
        });
        let beats = match self.tool {
            Tool::String => self.studio.beats(),
            _ => Vec::new(),
        };
        let beats = beats.into_iter().map(|beat| desk::Heart {
            at: [
                0.5 * width + beat.at[0] * height,
                (0.5 - beat.at[1]) * height,
            ],
            size: HANDLE_REACH * (height / 900.0).max(1.0),
            full: beat.full,
            is_held: beat.is_held,
            is_spare: beat.is_spare,
        });
        let knots = match self.tool {
            Tool::Select | Tool::Muscle if self.playing.is_none() => {
                let reach = self.reach();
                let mut knots = self.studio.muscle_knots(&self.camera, reach);
                if self.tool == Tool::Muscle && self.makes() {
                    knots.extend(self.studio.spare_knots(&self.camera, reach));
                }
                knots
            }
            _ => Vec::new(),
        };
        // What a drag from a spare dot made takes over from it.
        let made = match self.held_knot {
            Some(KnotKind::Spare(gap)) => Some(KnotKind::Bulge(gap)),
            Some(KnotKind::SpareBend(gap)) => Some(KnotKind::Bend(gap)),
            _ => None,
        };
        let made = made.filter(|_| self.studio.has_strap_in_hand());
        let mut dots: Vec<_> = knots
            .iter()
            .map(|knot| desk::Dot {
                at: pixels(&knot.at),
                look: match knot.kind {
                    KnotKind::End(_) => Look::End,
                    KnotKind::Bulge(_) => Look::Bulge,
                    KnotKind::Spare(_) => Look::Between,
                    KnotKind::Bend(_) => Look::Bend,
                    KnotKind::SpareBend(_) => Look::BendMore,
                    KnotKind::Thick(_) => Look::Thick,
                    KnotKind::Wide => Look::Wide,
                },
                is_hot: [self.held_knot, made].contains(&Some(knot.kind)),
            })
            .collect();
        dots.extend(self.limb_bulges().into_iter().map(|(end, at)| {
            let is_held = self.studio.is_sliding_bulge() && self.muscled_end() == Some(end);
            desk::Dot {
                at: pixels(&at),
                look: Look::Bulge,
                is_hot: is_held || self.is_pointing_at(at),
            }
        }));
        dots.extend(self.hinted.iter().map(|at| desk::Dot {
            at: pixels(at),
            look: Look::End,
            is_hot: self.is_pointing_at(*at),
        }));
        let on_window = |[x, y]: [f32; 2]| [0.5 * width + x * height, (0.5 - y) * height];
        let is_working = self.playing.is_none();
        if is_working && matches!(self.tool, Tool::Select | Tool::Plate) {
            let reach = self.reach();
            let corners = self.studio.corner_dots(&self.camera, reach);
            dots.extend(corners.iter().map(|dot| desk::Dot {
                at: on_window(dot.at),
                look: match dot.grip {
                    _ if dot.is_doomed => Look::Doomed,
                    Grip::Between(_) => Look::Between,
                    _ if dot.is_sharp => Look::Point,
                    _ => Look::Bulge,
                },
                is_hot: self.grip == Some(dot.grip),
            }));
        }
        if is_working
            && self.drag.is_none()
            && let Some(limb) = self.limb_to_split()
        {
            let places = self.studio.joint_places(limb, &self.camera, self.reach());
            dots.extend(places.iter().map(|(end, at)| desk::Dot {
                at: pixels(at),
                look: Look::Between,
                is_hot: self.splits == Some(*end),
            }));
        }
        if is_working && self.tool == Tool::Fuse {
            let hot = self.meeting_under_cursor().map(|meeting| meeting.limbs);
            dots.extend(self.studio.meetings().iter().map(|meeting| desk::Dot {
                at: pixels(&meeting.at),
                look: match meeting.is_fused {
                    true => Look::Fused,
                    false => Look::Touching,
                },
                is_hot: hot.as_ref() == Some(&meeting.limbs),
            }));
        }
        if is_working
            && self.tool == Tool::Hair
            && !self.studio.is_pulling_lock()
            && !self.combs()
            && !self.studio.paints_hair()
        {
            let hot = self
                .touch()
                .and_then(|(at, reach)| self.studio.lock_dot_near(&self.camera, at, reach));
            let places = self.studio.lock_dots();
            dots.extend(places.iter().enumerate().map(|(i, at)| desk::Dot {
                at: pixels(at),
                look: if i == 0 { Look::End } else { Look::Bulge },
                is_hot: hot == Some(i),
            }));
        }
        if is_working && self.tool == Tool::Pose {
            dots.extend(
                self.studio
                    .tug_dots()
                    .iter()
                    .map(|(at, is_picked)| desk::Dot {
                        at: pixels(at),
                        look: Look::Bulge,
                        is_hot: *is_picked,
                    }),
            );
        }
        let shows_muscles = is_working && matches!(self.tool, Tool::Select | Tool::Muscle);
        let gizmo = (is_working && self.tool == Tool::Select)
            .then(|| {
                let joint = || Some(self.studio.joint_gizmo(self.selected()?, &self.camera));
                let limb = || self.studio.limb_gizmo(self.limb_in_hand()?, &self.camera);
                let group = self.studio.group_gizmo(&self.camera);
                group
                    .or_else(|| self.studio.gizmo(&self.camera))
                    .or_else(limb)
                    .or_else(joint)
            })
            .flatten()
            .or_else(|| {
                self.studio
                    .muscle_gizmo(&self.camera)
                    .filter(|_| shows_muscles)
            });
        if shows_muscles {
            let ends = self.studio.muscle_ends(&self.camera);
            dots.extend(ends.into_iter().map(|(grip, at)| desk::Dot {
                at: on_window(at),
                look: Look::End,
                is_hot: self.grip == Some(grip),
            }));
        }
        let gizmo = gizmo.map(|gizmo| desk::Handles {
            middle: on_window(gizmo.middle),
            arrows: gizmo
                .arrows
                .into_iter()
                .map(|(grip, line)| (grip, line.into_iter().map(on_window).collect()))
                .collect(),
            ring: gizmo.ring.map(|ring| ring * height),
            knob: on_window(gizmo.knob),
            aim: gizmo.aim.map(on_window),
            dots: gizmo
                .dots
                .into_iter()
                .map(|(grip, dot)| (grip, on_window(dot)))
                .collect(),
            hot: self.grip,
        });
        let mut marks = match self.tool {
            Tool::Select if is_working => self.studio.group_marks(),
            _ => Vec::new(),
        };
        if shows_muscles {
            marks.extend(self.studio.muscle_marks());
        }
        if is_working && self.tunes() == Tunes::Web {
            marks.extend(self.studio.web_marks());
        }
        if is_working && self.tool == Tool::Fat && self.studio.stuffs() {
            marks.extend(self.studio.sac_lines());
        }
        if self.tool == Tool::Web && self.studio.has_line() {
            marks.push(self.studio.web_line());
        }
        // Its lines would cover what is changing.
        let changes_stroke = self.is_over_panel()
            || self.tuning == Some(Tuning::Stroke)
            || matches!(self.drag, Some((_, Drag::Stroke)));
        if is_working && self.picks_strokes && !changes_stroke {
            marks.extend(self.studio.stroke_lines(None));
        }
        if is_working && self.tool == Tool::Hair && self.drag.is_none() {
            marks.extend(self.studio.lock_lines(None));
        }
        let mut others = Vec::new();
        if is_working && self.tool == Tool::Duplicate {
            let first = self.studio.finished();
            marks.extend(
                first
                    .into_iter()
                    .flat_map(|limb| self.studio.tree_lines(limb)),
            );
            let hot = self.limb_to_duplicate().into_iter();
            others.extend(hot.flat_map(|limb| self.studio.tree_lines(limb)));
        }
        if is_working && self.drag.is_none() {
            let segment = self.segment_under_cursor();
            others.extend(segment.map(|name| self.studio.segment_line(&name)));
        }
        let marks = marks.iter().map(|mark| mark.iter().map(pixels).collect());
        let faint = self
            .stroke_under
            .map(|stroke| self.studio.stroke_lines(Some(stroke)));
        let linked = matches!(self.tool, Tool::Select).then(|| self.studio.linked_lines());
        let faint = faint.into_iter().chain(linked).chain([others]).flatten();
        let faint = faint.map(|line| line.iter().map(pixels).collect());
        let corner = |at: Point| [at.x as f32, at.y as f32];
        // How wide the brush is on the skin under the pointer.
        let shift = self.modifiers.shift_key();
        let (brushes, paint) = (self.studio.brushes(), self.studio.mask_brush());
        let paints = self.paints();
        let (width, strength) = match self.tool {
            _ if paints => (self.studio.mask_width(), paint.strength),
            _ => (self.studio.sculpt_width(), brushes.strength().abs()),
        };
        let own = Deed::new(brushes.picked, brushes.strength() < 0.0);
        let own = match self.tool {
            _ if paints => Deed::new(Brush::Paint, false),
            _ => own,
        };
        // What is being done stays, whatever is held by now.
        let deed = self.studio.deed().unwrap_or(match self.tool {
            Tool::Sculpt if shift && !self.has_command() => Deed::new(Brush::Smooth, false),
            _ => Deed::new(own.brush, own.is_other != self.digs()),
        });
        let shown = match deed.brush {
            Brush::Paint => paint.strength,
            brush => brushes.shown(brush),
        };
        let look = deed.look();
        let has_ring = match self.tool {
            Tool::Sculpt => !self.picks_strokes && deed.brush != Brush::Trim,
            _ => paints,
        };
        let comb = || {
            let place = self.place(self.cursor);
            let (at, width) = if self.combs() {
                let at = self.studio.comb_place(&self.camera, place)?;
                (at, self.studio.comb_width())
            } else {
                let ray = self.camera.ray(place[0], place[1]);
                let at = self.studio.seen().raycast(self.camera.eye(), ray)?;
                (at, self.studio.hair_brush_width())
            };
            let edge = at + self.camera.axes()[0] * width;
            let [middle, edge] = [at, edge].map(|p| pixels(&p));
            Some(desk::Ring {
                echoes: Vec::new(),
                at,
                middle,
                radius: (edge[0] - middle[0]).hypot(edge[1] - middle[1]),
                // Empty, to see the hair in it.
                strength: 0.0,
                color: Deed::new(Brush::Hair, false).look().color,
                label: None,
            })
        };
        let ring = (is_working && has_ring && self.aim.is_none() && !self.is_over_panel())
            .then(|| {
                let [x, y] = self.place(self.cursor);
                let ray = self.camera.ray(x, y);
                let hit = self.studio.seen().raycast(self.camera.eye(), ray)?;
                let [right, _, _] = self.camera.axes();
                let edge = pixels(&(hit + right * width));
                let middle = pixels(&hit);
                let echoes = match self.tool {
                    Tool::Sculpt => self.studio.linked_places(hit),
                    _ => Vec::new(),
                };
                let echoes = echoes.iter().map(|(at, bigger)| {
                    let [middle, edge] = [*at, *at + right * width * *bigger].map(|p| pixels(&p));
                    let radius = (edge[0] - middle[0]).hypot(edge[1] - middle[1]);
                    (middle, radius)
                });
                Some(desk::Ring {
                    echoes: echoes.collect(),
                    at: hit,
                    middle,
                    radius: (edge[0] - middle[0]).hypot(edge[1] - middle[1]),
                    strength: shown,
                    color: look.color,
                    label: match (self.has_command(), shift) {
                        (false, _) => (deed != own).then(|| look.label.to_owned()),
                        (true, true) => Some(format!("{:.0}%", 100.0 * strength)),
                        (true, false) => Some(format!("{:.1} cm", 200.0 * width)),
                    },
                })
            })
            .flatten();
        let has_comb = self.combs() || self.paints_hair();
        let has_comb = is_working && has_comb && !self.is_over_panel();
        let ring = ring.or_else(|| has_comb.then(comb).flatten());
        Desk {
            camera: self.camera,
            turns: self.turn.and_then(|turn| turn.axis),
            spindle: self.spindle(pixels),
            can_look_back: !self.looks.is_empty(),
            whole: self.whole(),
            is_close: self.is_close(),
            can_step_in: self.spot.is_some(),
            shows_ground: self.shows_ground,
            floor: self.ground.map(|ground| ground.floor),
            floor_range: {
                let (center, radius) = self.studio.flesh().bounding_sphere();
                [center.y - 1.5 * radius, center.y + 1.5 * radius]
            },
            parked: self.parked,
            sun: self.sun(on_window),
            ring,
            marks: marks.collect(),
            faint: faint.collect(),
            picks_strokes: self.picks_strokes,
            has_lock: self.studio.has_lock(),
            hair_way: self.studio.hair_way(),
            hair_colors: self.studio.hair_colors(),
            has_hair: !self.studio.locks_of_hair().is_empty(),
            has_stroke: self.studio.has_stroke(),
            veins: self.studio.vein_look(),
            has_veins: self.studio.has_veins(),
            veined: self.studio.vein_limb(),
            can_join: self.studio.can_join(),
            cut: self
                .studio
                .cut_in_hand()
                .map(|ends| ends.each_ref().map(pixels)),
            trim: self.trim_line(),
            frame: matches!(self.drag, Some((_, Drag::Box)))
                .then(|| [self.grabbed_at, self.cursor].map(corner)),
            limits: self.limits_on(on_window),
            locks: match self.tool {
                Tool::Select | Tool::Pose | Tool::Stretch if self.show_bones => {
                    let picked = self.selected.as_ref();
                    let picked = picked.and_then(|name| self.studio.handle_named(name));
                    let apart = 3.0 * self.reach();
                    let wanted = [self.hovered, picked];
                    let locks = self.studio.locks_to_show(&self.camera, wanted, apart);
                    locks
                        .into_iter()
                        .map(|(at, stands_out)| (on_window(at), stands_out))
                        .collect()
                }
                _ => Vec::new(),
            },
            pins: if self.tool == Tool::Pose && self.show_bones {
                self.studio.pins().iter().map(pixels).collect()
            } else {
                Vec::new()
            },
            cracks: if self.tool == Tool::Pose && self.show_bones {
                self.studio.cracks().iter().map(pixels).collect()
            } else {
                Vec::new()
            },
            drawn: self.studio.drawn_line().iter().map(pixels).collect(),
            pull: self.studio.pull_kind(),
            is_pinned: self.pinnable().map(|handle| self.studio.is_pinned(handle)),
            is_broken: self
                .turned()
                .is_some_and(|joint| self.studio.is_broken(joint)),
            stop: self.turned().and_then(|joint| self.studio.stop(joint)),
            glides: self.glide_rim().iter().map(pixels).collect(),
            turning: self.turned().map(|joint| self.studio.turning_kind(joint)),
            sets_limits: self.tool == Tool::Pose && self.studio.sets_limits(),
            locked_ways: self
                .turned()
                .map_or([false; 3], |joint| self.studio.locked_ways(joint)),
            rooms: Room::ALL
                .into_iter()
                .filter_map(|room| Some((room, self.studio.room(self.turned()?, room)?)))
                .collect(),
            bend_follows: self
                .turned()
                .and_then(|joint| self.studio.bend_follows(joint)),
            can_share_turning: self
                .turned()
                .is_some_and(|joint| self.studio.can_share_turning(joint)),
            isolated: self.studio.isolated().map(<[_]>::len),
            can_isolate: self.studio.isolated().is_none()
                && (self.selected().is_some() || !self.studio.group_starts().is_empty()),
            is_group_locked: match self.tool {
                Tool::Select => self.studio.is_group_locked(),
                _ => None,
            },
            is_tied: match self.tool {
                Tool::Select => self.studio.is_tied(),
                _ => None,
            },
            bonds: match self.tool {
                Tool::Select | Tool::Pose | Tool::Stretch if self.show_bones => {
                    let bonds = self.studio.bonds().into_iter();
                    bonds.map(|ends| ends.each_ref().map(pixels)).collect()
                }
                _ => Vec::new(),
            },
            hearts: beats.collect(),
            dots,
            gizmo,
            draws_ribs: self.studio.draws_ribs(),
            has_line: self.studio.has_line(),
            skin_stretches: self.studio.skin_stretches(),
            rides: self.studio.rides(),
            sketch: self.studio.plate_edge().iter().map(pixels).collect(),
            strings: strings.collect(),
            tool: self.tool,
            depth: self.studio.depth(),
            has: Anatomy::ALL.map(|what| self.studio.has(what)),
            name: self.name(),
            saved: match &self.save_error {
                _ if !self.studio.can_save() => Saved::Never,
                Some(why) => Saved::Failed(why),
                None if self.is_unsaved => Saved::No,
                None if self.is_new => Saved::New,
                None => Saved::Yes,
            },
            asks_to_save: self.next.is_some(),
            asks_which: self.asks_which(),
            can_undo: self.studio.can_undo(),
            can_redo: self.studio.can_redo(),
            show_bones: self.show_bones,
            bone_strength: self.bone_strength,
            is_mirrored: self.studio.is_mirrored(),
            can_mirror: self.studio.can_mirror(),
            can_play: self.studio.can_play(),
            is_playing: self.playing.is_some(),
            is_posed: self.studio.is_posed(),
            has_gaze: self.studio.has_gaze(),
            can_animate: self.animate.has_line,
            timeline: self.timeline(),
            thickness: selected
                .filter(|_| self.sets_thickness() && self.limb_in_hand().is_none())
                .map(|h| self.studio.thickness(h)),
            export_group: (self.tool == Tool::Select)
                .then(|| self.studio.export_group(selected))
                .flatten(),
            all_segments: (self.tool == Tool::Sculpt && self.studio.has_segments())
                .then(|| self.studio.sculpts_all_segments()),
            export_groups: match self.tool {
                Tool::Select => self.studio.export_groups(),
                _ => Vec::new(),
            },
            is_secondary: selected
                .filter(|_| self.sets_thickness())
                .and_then(|handle| self.studio.is_secondary(handle)),
            solid_colors: selected
                .filter(|_| self.sets_thickness())
                .and_then(|handle| self.studio.solid(handle))
                .filter(|(solid, _)| *solid > 0.0)
                .map(|(_, form)| [form.color, form.tip_color].map(|color| color.to_array())),
            bone: selected.and_then(|handle| self.studio.bone_dials(handle)),
            tone: selected
                .filter(|_| !self.sets_thickness())
                .map(|h| self.studio.tone(h)),
            crease: selected.and_then(|h| self.studio.crease(h, self.limb_in_hand().is_some())),
            wring: self.turned().and_then(|joint| self.studio.wring(joint)),
            fat: self.studio.fat(),
            jiggle: self.studio.jiggle(),
            squish: self.studio.squish(),
            tight: self.studio.tight(),
            fattens_spot: self.studio.fattens_spot(),
            stuffs: self.studio.stuffs(),
            sac: self.studio.picked_sac().cloned(),
            shapes_spot: self.studio.shapes_spot(),
            can_copy: self
                .to_copy()
                .is_some_and(|name| self.studio.can_copy_across(&name)),
            starts_limb: self.limb_in_hand().is_some(),
            is_one_piece: self.limb_in_hand().is_some()
                && selected.is_some_and(|handle| self.studio.is_tucked(handle)),
            has_whole_limb: self.tool == Tool::Select
                && selected.is_some_and(|handle| self.studio.whole_limb(handle).is_some()),
            can_row: self.tool == Tool::Select && self.studio.can_row(selected),
            can_split: self.tool == Tool::Select
                && selected.is_some_and(|handle| self.studio.can_cleave(handle)),
            pulls_row: self.studio.pulls_row(),
            limb_follows: self.limb_follows,
            has_pen: self.has_pen,
            brush: self.studio.brush(),
            pieces: match self.tool {
                Tool::Fan => self.studio.piece_names().map(str::to_owned).collect(),
                _ => Vec::new(),
            },
            piece: self.studio.piece().map(str::to_owned),
            linked: self.studio.linked().len(),
            starts_over: self.studio.starts_over(),
            to_match: self
                .studio
                .finished()
                .filter(|_| self.tool == Tool::Duplicate)
                .map(|limb| self.studio.others_like(limb).len()),
            is_linked: self
                .limb_in_hand()
                .is_some_and(|limb| self.studio.linked().contains(&limb)),
            can_link: match self.studio.group_limbs() {
                limbs if self.tool != Tool::Select || limbs.len() < 2 => 0,
                limbs => {
                    let linked = self.studio.linked();
                    let is_done = limbs.iter().all(|limb| linked.contains(limb));
                    if is_done { 0 } else { limbs.len() }
                }
            },
            like: self
                .limb_in_hand()
                .map_or(0, |limb| self.studio.limbs_like(limb).len()),
            alike: selected.map_or(0, |handle| self.studio.alike(handle)),
            can_keep: selected.is_some_and(|handle| self.studio.can_keep(handle)),
            muscles: self.studio.muscle_kind(),
            feature: self.studio.feature(),
            pupil: self.studio.tuned_eye().map(|eye| eye.pupil),
            dressed: self.studio.dressed_limb(),
            hide_zone: self.studio.hide_zone(),
            is_hide_painted: self.studio.is_hide_painted(),
            hide_colors: self.studio.hide_colors(),
            mouth_colors: self.studio.mouth_colors(),
            ball: self.studio.tuned_eye().map(|eye| {
                (
                    eye.has_ball,
                    [eye.iris, eye.white].map(|color| color.to_array()),
                )
            }),
            brushes: self.brushes(),
            masks: self.studio.masks(),
            girth: self.studio.girth(),
            picked_mask: self.studio.picked_mask(),
            mask_brush: self.studio.mask_brush(),
            tunes: self.tunes(),
            dials: match self.tunes() {
                Tunes::Row => self.studio.row_dials(),
                Tunes::Split => self.studio.split_dials(),
                Tunes::Strap => self.studio.strap_dials(),
                Tunes::Plate => self.studio.dials(),
                Tunes::String => self.studio.string_dials(),
                Tunes::Loose => self
                    .limb()
                    .map(|limb| self.loose_dial(limb))
                    .into_iter()
                    .collect(),
                Tunes::Fan => self.studio.fan_dials(),
                Tunes::Eye => self.studio.eye_dials(),
                Tunes::Skin => self.studio.hide_dials(),
                Tunes::Mouth => self.studio.mouth_dials(),
                Tunes::Lock => self.studio.lock_dials(),
                Tunes::Web => self.studio.web_dials(),
                Tunes::Limb => {
                    let whole = self.limb_in_hand();
                    let whole = whole.map(|first| self.studio.whole_limb_dials(first));
                    let mut dials: Vec<_> = whole.into_iter().flatten().collect();
                    if let Some(joint) = selected {
                        dials.extend(self.studio.limb_dials(joint));
                    }
                    dials
                }
                Tunes::Shape => self.studio.shape_dials(),
                Tunes::Nothing => Vec::new(),
            },
            sliders: self.studio.sliders(),
            layer: self.studio.layer_in_hand(),
            why_not_on_layer: self.studio.why_not_on_layer(),
            expressions: self.studio.expressions(),
            can_express: self.studio.can_express(),
            shaped: self.studio.shaped().cloned(),
            pulls_skin: self.studio.pulls_skin(),
            has_tug: self.studio.picked_tug().is_some(),
            height: self
                .tall
                .filter(|_| self.studio.can_save())
                .map(|tall| f64::from(tall) * f64::from(self.studio.scale())),
            unit: self.studio.unit(),
            can_make_sliders: self.studio.can_save(),
            shaping: self
                .studio
                .is_shaping()
                .then(|| self.studio.shaped_slider()),
            naming: self.naming.as_deref(),
            records: self.travel.marks(),
            asks_why: self.travel.why(),
            form: self.forms,
            notices: &self.notices,
            message: match &self.message {
                Some((text, _)) => Some(text),
                None if self.studio.is_unveiling() => Some("Bringing your sculpting back..."),
                None if self.studio.is_catching_up() => {
                    Some("Redoing what you sculpted on top of that...")
                }
                None => None,
            },
            doomed: self.doomed.iter().map(pixels).collect(),
            cursor: self.pointer,
            searches: self.searches,
            print: self.asks_to_print.then_some(self.print),
            order: self.asks_to_export.then_some(self.order),
            recent: &self.recent,
            choices: self.choices.as_deref().filter(|_| self.crashed.is_empty()),
            prefabs: &self.prefabs,
            can_go_back: self.has_begun,
        }
    }

    fn name(&self) -> &str {
        let stem = self.path.as_ref().and_then(|path| path.file_stem());
        stem.map_or("Demo arm", |stem| stem.to_str().unwrap_or("?"))
    }

    /// What stands in the title bar: the program, what it was built from, and the file.
    pub fn title(&self) -> String {
        let build = match &self.travel.build {
            build if build.is_empty() => String::new(),
            build => format!(" ({build})"),
        };
        let file = match &self.path {
            Some(path) if self.studio.can_save() && !self.is_new => path
                .file_name()
                .map_or_else(|| "?".into(), |name| name.to_string_lossy()),
            _ => format!("{}, no file yet", self.name()).into(),
        };
        let version = env!("CARGO_PKG_VERSION");
        format!("Flesh Carver {version}{build} \u{b7} {file}")
    }

    pub fn act(&mut self, action: Action) {
        if self.animate.is_on && !keeps_stage(&action) {
            // It all works on the creature in its own pose.
            self.stop_playing();
        }
        self.do_action(action);
        self.back_on_stage();
    }

    fn do_action(&mut self, action: Action) {
        match action {
            Action::Animate(on) => self.set_animating(on),
            Action::PickMove(_)
            | Action::NewMove
            | Action::NameMove(_)
            | Action::DeleteMove
            | Action::LoopMove(_)
            | Action::MoveLength(_)
            | Action::GoToFrame(_)
            | Action::GoToKey { .. }
            | Action::SetKey
            | Action::Blink
            | Action::DeleteKey(_)
            | Action::SlideKey { .. } => self.act_on_move(action),
            Action::Pick(tool) => self.pick(tool),
            Action::Depth(depth) => self.go_down_to(depth),
            Action::Choose => {
                self.choices = Some(shelf::creatures());
                self.prefabs = prefabs::all(self.has_begun);
            }
            Action::GoBack => self.close_choices(),
            Action::StartFrom(name) => self.put_away(Next::From(name)),
            Action::KeepBody => self.ask_where_to_keep_body(),
            Action::New(clay) => self.put_away(Next::New(clay)),
            Action::Demo => self.put_away(Next::Demo),
            Action::Open(path) => self.put_away(Next::Open(path)),
            Action::Browse => self.browse(),
            Action::Save => self.save(),
            Action::SaveAs => self.ask_where_to_save(),
            Action::AskToExport { in_layers } => {
                self.order.in_layers = in_layers;
                self.asks_to_export = !self.is_kept_by_slider();
            }
            Action::SetExport(order) => self.order = order,
            Action::Export(does) => {
                self.asks_to_export = false;
                if does {
                    self.ask_where_to_export();
                }
            }
            Action::AskToPrint => self.asks_to_print = !self.is_kept_by_slider(),
            Action::SetPrint(print) => self.print = print,
            Action::Print(does) => {
                self.asks_to_print = false;
                if does {
                    self.ask_where_to_print();
                }
            }
            Action::Discard => self.go_on(),
            Action::KeepWorking => self.next = None,
            Action::TakeTheirs => self.take_theirs(),
            Action::KeepMine => self.keep_mine(),
            Action::DecideLater => self.decide_later(),
            Action::Quit => self.put_away(Next::Quit),
            Action::Delete => self.delete(),
            Action::Deselect => self.deselect(),
            Action::Resize(factor) => self.resize(factor),
            Action::Search(searches) => self.searches = searches,
            Action::Ran(label) => {
                self.searches = false;
                // Their settings show it.
                self.changed = true;
                self.recent.retain(|other| *other != label);
                self.recent.insert(0, label);
                self.recent.truncate(RECENT);
            }
            Action::Undo => self.undo(false),
            Action::Redo => self.undo(true),
            Action::ShowBones(show) => self.show_bones = show,
            Action::BoneStrength(strength) => {
                self.bone_strength = strength;
                self.tuning = Some(Tuning::Bones);
            }
            Action::Mirror(on) => self.set_mirror(on),
            Action::CopyAcross => self.copy_across(),
            Action::TurnMuscles => {
                self.stop_playing();
                self.changed |= self.studio.turn_muscles();
            }
            Action::FlipMuscles => {
                self.stop_playing();
                self.changed |= self.studio.flip_muscles();
            }
            Action::Row(pulls) => self.studio.pull_row(pulls),
            Action::Split => {
                self.stop_playing();
                if let Some(joint) = self.selected() {
                    match self.studio.cleave(joint) {
                        Ok(()) => {
                            self.selected = self.studio.split_joint().or(self.selected.take())
                        }
                        Err(why) => self.say(why),
                    }
                }
            }
            Action::Isolate => {
                let mut starts = self.studio.group_starts();
                if starts.is_empty() {
                    let joint = self.selected().map(|i| self.studio.handles()[i].joint);
                    starts.extend(self.limb_in_hand().or(joint));
                }
                if self.studio.isolate(&starts) {
                    self.reset_view();
                    self.changed = true;
                } else {
                    self.say("Pick limbs or joints with Select first, and then hide the rest.");
                }
            }
            Action::ShowAll => {
                self.studio.show_all();
                self.changed = true;
            }
            Action::Join => {
                if self.studio.join() {
                    self.changed = true;
                } else {
                    self.say("These two are too far apart to join.");
                }
            }
            Action::ResetView => self.reset_view(),
            Action::Face(face) => self.face(face),
            Action::Spin(spin) => self.spin(spin),
            Action::LookBack => self.look_back(),
            Action::Step => self.step(),
            Action::GoTo(at) => self.go_to(at),
            Action::ShowGround(shows) => self.show_ground(shows),
            Action::Floor(floor) => {
                self.studio.set_floor(floor);
                self.ground = None;
                self.tuning = Some(Tuning::Floor);
            }
            Action::FloorToFeet => {
                self.finish_tuning();
                self.studio.floor_to_feet();
                self.show_ground(true);
                self.changed = true;
            }
            Action::ParkLight(parks) => self.park_light(parks),
            Action::MoveLight => self.start_aim(),
            Action::Play => self.toggle_playing(),
            Action::Relax => {
                self.pause();
                self.studio.relax();
            }
            Action::LookAtMe => {
                self.pause();
                self.studio.look_at(self.camera.eye());
                self.changed = true;
            }
            Action::Thickness(thickness) => {
                if let Some(handle) = self.selected() {
                    self.studio.set_thickness(handle, thickness);
                    self.tuning = Some(Tuning::Joint);
                }
            }
            Action::Tone(tone) => {
                if let Some(handle) = self.selected() {
                    self.stop_playing();
                    if !self.studio.set_tone(handle, tone) {
                        self.say("Something else in the creature's file sets this tone.");
                    }
                    self.tuning = Some(Tuning::Joint);
                }
            }
            Action::Bone(dial) => {
                if let Some(handle) = self.selected() {
                    self.stop_playing();
                    if !self.studio.shape_bone(handle, dial) {
                        self.say("Something else in the creature's file sets this bone.");
                    }
                    self.tuning = Some(Tuning::Joint);
                }
            }
            Action::Crease(crease) => {
                if let Some(handle) = self.selected() {
                    self.stop_playing();
                    let is_whole = self.limb_in_hand().is_some();
                    if !self.studio.set_crease(handle, crease, is_whole) {
                        self.say("Something else in the creature's file sets these creases.");
                    }
                    self.tuning = Some(Tuning::Joint);
                }
            }
            Action::AllSegments(all) => self.studio.sculpt_all_segments(all),
            Action::ExportGroup(name) => {
                self.stop_playing();
                let selected = self.selected();
                if let Err(why) = self.studio.put_in_export_group(selected, &name) {
                    self.say(why);
                }
                self.changed = true;
            }
            Action::PickExportGroup(name) => {
                self.stop_playing();
                self.pick(Tool::Select);
                self.deselect();
                self.studio.pick_export_group(&name);
            }
            Action::Secondary(is_secondary) => {
                self.stop_playing();
                if let Some(joint) = self.selected()
                    && !self.studio.set_secondary(joint, is_secondary)
                {
                    self.say("Something else in the creature's file keeps this from changing.");
                }
                self.changed = true;
            }
            Action::Turning(kind) => {
                self.stop_playing();
                if let Some(joint) = self.turned()
                    && !self.studio.set_turning_kind(joint, kind)
                {
                    self.say(TURNING_STAYS);
                }
            }
            Action::SetLimits(sets_limits) => {
                if sets_limits && self.tool != Tool::Pose {
                    self.pick(Tool::Pose);
                }
                self.stop_playing();
                self.studio.set_sets_limits(sets_limits);
            }
            Action::StopHere | Action::GoFurther => {
                self.stop_playing();
                if let Some(joint) = self.turned() {
                    let changed = if action == Action::StopHere {
                        self.studio.stop_here(joint)
                    } else {
                        self.studio.go_further(joint)
                    };
                    if !changed {
                        self.say(TURNING_STAYS);
                    }
                    self.changed = true;
                }
            }
            Action::LockWay(way, locks) => {
                self.stop_playing();
                if let Some(joint) = self.turned()
                    && !self.studio.lock_way(joint, way, locks)
                {
                    self.say(TURNING_STAYS);
                }
            }
            Action::Room(room, angle) => {
                self.stop_playing();
                if let Some(joint) = self.turned() {
                    if !self.studio.set_room(joint, room, angle) {
                        self.say(TURNING_STAYS);
                    }
                    self.tuning = Some(Tuning::Joint);
                }
            }
            Action::Wring(wring) => {
                self.stop_playing();
                if let Some(joint) = self.turned() {
                    if !self.studio.set_wring(joint, wring) {
                        self.say(TURNING_STAYS);
                    }
                    self.tuning = Some(Tuning::Joint);
                }
            }
            Action::BendFollows(follows) => {
                self.stop_playing();
                if let Some(joint) = self.turned()
                    && !self.studio.set_bend_follows(joint, follows)
                {
                    self.say(TURNING_STAYS);
                }
            }
            Action::ShareTurning => {
                self.stop_playing();
                if let Some(joint) = self.turned()
                    && !self.studio.share_turning(joint)
                {
                    self.say(TURNING_STAYS);
                }
            }
            Action::Pull(pull) => self.studio.set_pull_kind(pull),
            Action::Pin(is_pinned) => {
                self.stop_playing();
                if let Some(handle) = self.pinnable() {
                    self.studio.set_pinned(handle, is_pinned);
                }
            }
            Action::Unpin => {
                self.stop_playing();
                self.studio.unpin();
            }
            Action::Heal => {
                self.stop_playing();
                if let Some(joint) = self.turned() {
                    self.studio.heal(joint);
                }
            }
            Action::LockGroup(locks) => {
                self.stop_playing();
                if !self.studio.lock_group(locks) {
                    self.say(TURNING_STAYS);
                }
            }
            Action::TieEnds(ties) => {
                self.stop_playing();
                if !self.studio.tie(ties) {
                    self.say("Something else in the creature's file ties these together.");
                }
                self.changed = true;
            }
            Action::Fat(fat) => {
                self.stop_playing();
                let has_changed = self.studio.set_fat(fat);
                self.check_fat(has_changed);
                self.tuning = Some(Tuning::Joint);
            }
            Action::Jiggle(jiggle) => {
                self.stop_playing();
                if !self.studio.set_jiggle(jiggle) {
                    self.say("Something else in the creature's file sets how loose this is.");
                }
                // To see what that does.
                self.studio.slap();
                let now = self.now();
                self.wobbled.get_or_insert(now);
                self.tuning = Some(Tuning::Joint);
            }
            Action::Squish(squish) => {
                self.stop_playing();
                if !self.studio.set_squish(squish) {
                    self.say("Something else in the creature's file sets how soft this is.");
                }
                self.tuning = Some(Tuning::Joint);
                self.changed = true;
            }
            Action::Tight(tight) => {
                self.stop_playing();
                if !self.studio.set_tight(tight) {
                    self.say("Something else in the creature's file sets how tight this is.");
                }
                self.tuning = Some(Tuning::Joint);
            }
            Action::LimbFollows(follows) => self.limb_follows = follows,
            Action::Taper(tapers) => {
                let mut brushes = self.studio.brushes();
                brushes.tapers = tapers;
                self.studio.set_brushes(brushes);
            }
            Action::Brush(width) => self.studio.set_brush(width),
            Action::Sculpt(brushes) if self.studio.has_stroke() => {
                let (brush, width) = (brushes.picked, brushes.width());
                self.studio.stroke_tune(brush, width, brushes.strength());
                self.tuning = Some(Tuning::Stroke);
                self.changed = true;
            }
            Action::Sculpt(brushes) => {
                self.studio.set_brushes(brushes);
                self.picks_strokes = false;
            }
            Action::PickStrokes(picks) => {
                self.studio.drop_stroke();
                self.picks_strokes = picks;
                self.changed = true;
            }
            Action::Hair(way) => {
                self.studio.set_hair_way(way);
                self.changed = true;
            }
            Action::MaskBrush(brush) => self.studio.set_mask_brush(brush),
            Action::GrowVeins | Action::OtherVeins => {
                if let Some(why) = self.studio.why_not_on_layer() {
                    self.say(format!(
                        "{why}. Pick another edit layer, or the plain creature."
                    ));
                    return;
                }
                self.stop_playing();
                self.studio.drop_stroke();
                let has_grown = match action {
                    Action::GrowVeins => self.studio.grow_veins(),
                    _ => self.studio.grow_other_veins(),
                };
                if !has_grown {
                    self.say("There is no skin here for veins to grow on.");
                }
                self.changed = true;
            }
            Action::Veins(look) => {
                // That would end the drag of a slider.
                if self.studio.has_stroke() {
                    self.studio.drop_stroke();
                }
                self.studio.tune_veins(look);
                self.tuning = Some(Tuning::Veins);
                self.changed = true;
            }
            Action::ClearVeins => {
                self.studio.drop_stroke();
                self.studio.clear_veins();
                self.changed = true;
            }
            Action::VeinsAllOver => self.studio.vein_everywhere(),
            Action::AddMask => self.studio.add_mask(),
            Action::PickSolid => self.studio.pick_solid(),
            Action::AddFat(name, kind) => {
                self.stop_playing();
                self.studio.add_fat(&name, kind);
                self.pick(Tool::Mask);
            }
            Action::FatKind(kind) => {
                self.tuning = Some(Tuning::Finish);
                self.studio.set_fat_kind(kind);
            }
            Action::PickMask(mask) => self.studio.pick_mask(mask),
            Action::RenameMask(..) | Action::RenameExpression(..) if self.drag.is_some() => {
                self.renamed = Some(action);
            }
            Action::RenameMask(mask, name) => {
                if !self.studio.rename_mask(mask, &name) {
                    self.say(match self.studio.is_hide_mask(mask) {
                        true => "Scales go by the name of this mask, so it has to stay.",
                        false => "A mask needs a name with at least one letter or number.",
                    });
                }
            }
            Action::ExportMask(exports) => {
                if let Some(mask) = self.studio.picked_mask() {
                    self.studio.export_mask(mask, exports);
                }
            }
            Action::MaskFinish(finish) => {
                if finish.is_some_and(|finish| finish.wears > 0) {
                    // There has to be something to wear down to.
                    self.studio.fill_inside();
                }
                self.tuning = Some(Tuning::Finish);
                self.studio.set_mask_finish(finish);
            }
            Action::MaskColor(color) => {
                self.tuning = Some(Tuning::Finish);
                let picked = self.studio.picked_mask();
                let finish = picked.and_then(|mask| self.studio.masks()[mask].finish);
                if let Some(finish) = finish {
                    let finish = finish.with_light(color.into());
                    self.studio.set_mask_finish(Some(finish));
                }
            }
            Action::MaskStrength(strength) => {
                self.tuning = Some(Tuning::Finish);
                if let Some(mask) = self.studio.picked_mask() {
                    self.studio.set_mask_strength(mask, strength);
                }
            }
            Action::HideMask(is_hidden) => {
                if let Some(mask) = self.studio.picked_mask() {
                    self.studio.hide_mask(mask, is_hidden);
                }
            }
            Action::LockMask(is_locked) => {
                if let Some(mask) = self.studio.picked_mask() {
                    self.studio.lock_mask(mask, is_locked);
                }
            }
            Action::AddInside => self.studio.add_inside(),
            Action::Inside(within) => {
                self.tuning = Some(Tuning::Finish);
                if let Some(mask) = self.studio.picked_mask() {
                    self.studio.set_inside(mask, within);
                }
            }
            Action::Cuts(cuts) => {
                let mut brushes = self.studio.brushes();
                brushes.cuts = cuts;
                self.studio.set_brushes(brushes);
            }
            Action::MoveMask(mask, is_up) => self.studio.move_mask(mask, is_up),
            Action::ClearMask(mask) => self.studio.clear_mask(mask),
            Action::RemoveMask(mask) => self.studio.remove_mask(mask),
            Action::ShapeSpot(only) => self.studio.shape_spot(only),
            Action::FattenSpot(only) => self.studio.fatten_spot(only),
            Action::Stuff(stuffs) => self.studio.stuff(stuffs),
            Action::SacFull(full) => self.tune_sac(|sac| sac.full = full),
            Action::SacSize(axis, size) => self.tune_sac(|sac| {
                if axis < 3 {
                    sac.size[axis] = size;
                }
            }),
            Action::DeleteSac => self.remove(Target::Sac),
            Action::DrawRibs(ribs) => self.studio.draw_ribs(ribs),
            Action::StretchSkin(stretches) => {
                self.studio.stretch_skin(stretches);
                self.studio.finish_dial();
            }
            Action::Ride(rides) => {
                self.studio.ride(rides);
                self.studio.finish_dial();
            }
            Action::Muscles(kind) => self.studio.set_muscle_kind(kind),
            Action::Piece(name) => {
                // It comes from the grid of prefabs, wherever the work was before.
                if self.choices.is_some() {
                    self.close_choices();
                    self.pick(Tool::Fan);
                }
                self.studio.set_feature(None);
                self.studio.set_piece(&name);
            }
            Action::GiveToAlike => {
                self.stop_playing();
                if let Some(handle) = self.selected()
                    && self.studio.give_to_alike(handle).is_none()
                {
                    self.say("Something else in the creature's file keeps this from being copied.");
                }
            }
            Action::KeepPiece => self.ask_where_to_keep(),
            Action::Feature(feature) => self.studio.set_feature(Some(feature)),
            Action::Pupil(pupil) => self.studio.set_pupil(pupil),
            Action::HideLook(look) => self.studio.wear_look(look),
            Action::HideZone(zone) => self.studio.set_hide_zone(zone),
            Action::PaintHide(is_painted) => self.studio.paint_hide(is_painted),
            Action::HideColors(colors) => {
                self.tuning = Some(Tuning::Dial);
                self.studio.set_hide_colors(colors);
            }
            Action::Undress => {
                if !self.studio.undress() {
                    self.say("This comes from another creature.");
                }
            }
            Action::Ball(has_ball) => self.studio.set_ball(has_ball),
            Action::MouthColors(colors) => {
                self.tuning = Some(Tuning::Dial);
                self.studio.set_mouth_colors(colors.map(Vec3::from));
            }
            Action::HairColors(colors) => {
                self.tuning = Some(Tuning::Dial);
                self.studio.set_hair_colors(colors);
            }
            Action::StyleAllHair => self.studio.style_all(),
            Action::EyeColors(colors) => {
                self.tuning = Some(Tuning::Dial);
                self.studio.set_eye_colors(colors);
            }
            Action::SolidColors(colors) => {
                self.tuning = Some(Tuning::Dial);
                if let Some(handle) = self.selected()
                    && let Some((solid, form)) = self.studio.solid(handle)
                {
                    let [color, tip_color] = colors.map(Vec3::from);
                    // A second color that was just picked should show.
                    let fade = match form.fade == 0.0 && tip_color != form.tip_color {
                        true => 1.0,
                        false => form.fade,
                    };
                    let form = Form {
                        color,
                        tip_color,
                        fade,
                        ..form
                    };
                    self.studio.set_solid(handle, solid, form);
                }
            }
            Action::WholeLimb => {
                self.is_whole = true;
                self.studio.open_solid(None);
                self.changed = true;
            }
            Action::ItsPoints => {
                self.is_whole = false;
                self.studio.open_solid(self.selected());
                self.changed = true;
            }
            Action::Link { all } => {
                let group = self.studio.group_limbs();
                if group.len() > 1 {
                    self.studio.link(&group);
                } else if let Some(limb) = self.limb_in_hand() {
                    let limbs = if all {
                        self.studio.limbs_like(limb)
                    } else {
                        vec![limb]
                    };
                    self.studio.link(&limbs);
                }
            }
            Action::ReleaseLink => self.studio.release_link(),
            Action::StartOver(starts_over) => self.studio.set_starts_over(starts_over),
            Action::DuplicateToAll => {
                if let Some(first) = self.studio.finished() {
                    let others = self.studio.others_like(first);
                    self.duplicate(&others);
                }
            }
            Action::Dial(index, value) => {
                self.tuning = Some(Tuning::Dial);
                match self.tunes() {
                    Tunes::Row => self.studio.set_row_dial(index, value),
                    Tunes::Split => self.studio.set_split_dial(index, value),
                    Tunes::Strap => self.studio.set_strap_dial(index, value),
                    Tunes::Plate => self.studio.set_dial(index, value),
                    Tunes::String => self.studio.set_string_dial(index, value),
                    Tunes::Loose => self.loosen(value),
                    Tunes::Fan => self.studio.set_fan_dial(index, value),
                    Tunes::Eye => self.studio.set_eye_dial(index, value),
                    Tunes::Skin => self.studio.set_hide_dial(index, value),
                    Tunes::Mouth => self.studio.set_mouth_dial(index, value),
                    Tunes::Lock => self.studio.set_lock_dial(index, value),
                    Tunes::Web => {
                        if !self.studio.set_web_dial(index, value) {
                            self.say("This skin comes from another creature.");
                        }
                    }
                    Tunes::Limb => {
                        self.stop_playing();
                        let whole = self.limb_in_hand();
                        // Those of the whole limb come first.
                        let index = match whole {
                            Some(first) if index < WHOLE => {
                                if !self.studio.set_whole_limb_dial(first, index, value) {
                                    self.say("The creature's file sets how big this limb is.");
                                }
                                self.changed = true;
                                return;
                            }
                            Some(_) => index - WHOLE,
                            None => index,
                        };
                        if let Some(joint) = self.selected()
                            && let Err(why) = self.studio.set_limb_dial(joint, index, value)
                        {
                            self.say(why);
                        }
                    }
                    Tunes::Shape => self.studio.set_shape_reach(value),
                    Tunes::Nothing => {}
                }
            }
            Action::Slider(name, value) => {
                self.stop_playing();
                self.studio.set_slider(&name, value);
                self.tuning = Some(Tuning::Joint);
            }
            Action::Express(name, share) => {
                self.pause();
                self.studio.express(&name, share);
                self.tuning = Some(Tuning::Expression);
            }
            Action::NewExpression(text) => {
                self.stop_playing();
                self.pick(Tool::Pose);
                self.select(None);
                let name = expressions::name_from(&text);
                if !name.is_some_and(|name| self.studio.new_expression(&name)) {
                    self.say(NAME_NEEDED);
                }
            }
            Action::EditExpression(name) => {
                self.stop_playing();
                self.pick(Tool::Pose);
                self.select(None);
                self.studio.edit_expression(&name);
            }
            Action::RenameExpression(old, text) => {
                let name = expressions::name_from(&text);
                if !name.is_some_and(|name| self.studio.rename_expression(&old, &name)) {
                    self.say(NAME_NEEDED);
                }
            }
            Action::DeleteExpression(name) => {
                self.stop_playing();
                if !self.studio.delete_expression(&name) {
                    self.say("This expression comes from another creature.");
                }
            }
            Action::FinishExpression => self.studio.finish_expression(),
            Action::CancelExpression => self.studio.cancel_expression(),
            Action::PullSkin(pulls) => self.studio.set_pulls_skin(pulls),
            Action::ResetSliders => {
                self.stop_playing();
                self.studio.reset_sliders();
            }
            Action::ShuffleSliders => {
                self.stop_playing();
                self.studio.shuffle_sliders();
            }
            Action::Height(text) => {
                let height = self.tall.unwrap_or(1.0) * self.studio.scale();
                let unit = self.studio.unit();
                let unit = unit.unwrap_or(Unit::fitting(height.into()));
                self.stop_playing();
                match unit.parse(&text) {
                    Some(height) if self.studio.set_height(height) => {}
                    _ => self.say("That is no size. Try 80 m, 12 mm or 6 ft 2 in."),
                }
            }
            Action::Unit(unit) => {
                self.stop_playing();
                self.studio.set_unit(unit);
            }
            Action::NewSlider => self.start_slider(None),
            Action::EditSlider(name) => self.start_slider(Some(&name)),
            Action::FinishSlider(label, group) => self.finish_slider(&label, &group),
            Action::CancelSlider => {
                self.stop_playing();
                self.studio.cancel_slider();
                self.message = None;
            }
            Action::DeleteSlider(name) => {
                self.stop_playing();
                self.studio.delete_slider(&name);
            }
            Action::NewLayer => {
                self.stop_playing();
                if self.studio.add_layer() {
                    self.say("Everything you do now goes on this edit layer.");
                }
            }
            Action::PickLayer(name) => {
                self.studio.pick_layer(name.as_deref());
                self.message = None;
            }
            Action::SetLayer(name, state) => {
                self.stop_playing();
                self.studio.set_layer(&name, state);
            }
            Action::CopyLayer(name) => {
                self.stop_playing();
                self.studio.copy_layer(&name);
            }
            Action::MergeLayer(name) => {
                self.stop_playing();
                if let Err(why) = self.studio.merge_layer(&name) {
                    self.say(why);
                }
            }
            Action::TurnLayer(name, is_layer) => {
                self.stop_playing();
                self.studio.turn_layer(&name, is_layer);
            }
            Action::NameSlider(name) => {
                self.forms += 1;
                self.naming = Some(name);
            }
            Action::LabelSlider(label, group) => {
                if let Some(name) = self.naming.take() {
                    self.stop_playing();
                    self.studio.label_slider(&name, &label, &group);
                }
            }
            Action::KeepName => self.naming = None,
            Action::Record(true) => self.record(),
            Action::Record(false) => self.stop_recording(),
            Action::Mark => self.mark(),
            Action::SayWhy(text) => self.say_why(&text),
        }
        self.changed = true;
    }

    fn pick(&mut self, tool: Tool) {
        self.studio.pull_row(false);
        self.studio.set_sets_limits(false);
        self.studio.drop_stroke();
        self.studio.set_hair_way(HairWay::Pull);
        // It only makes something new while a key is held.
        self.picks_strokes = tool == Tool::Vein;
        self.studio.show_veins(tool == Tool::Vein);
        if tool != Tool::Pose {
            self.studio.finish_expression();
        }
        self.animate.is_on &= tool == Tool::Pose;
        self.tool = tool;
        let depth = tool.nearest(self.studio.depth());
        self.studio.set_depth(depth);
        self.studio.drop_line();
        self.studio.show_masks(tool == Tool::Mask);
        self.message = None;
        if tool == Tool::Fan
            && let Some(problem) = self.studio.find_pieces().first()
        {
            self.say(format!("A piece cannot be used. {problem}"));
        }
        self.stop_playing();
        self.studio.rest_beats();
        self.changed = true;
    }

    /// Goes down into the body, or back out. A tool that does nothing there is put away.
    fn go_down_to(&mut self, depth: Anatomy) {
        if depth == self.studio.depth() {
            return;
        }
        self.stop_playing();
        if !self.tool.works_at(depth) {
            let tool = if depth == Anatomy::Rig {
                Tool::Pose
            } else {
                Tool::Sculpt
            };
            self.pick(tool);
        }
        self.studio.drop_line();
        self.studio.set_depth(depth);
        self.changed = true;
    }

    fn start_slider(&mut self, slider: Option<&str>) {
        self.stop_playing();
        self.naming = None;
        if self.studio.start_slider(slider) {
            self.forms += 1;
            self.unfolds = true;
            self.say("Everything you reshape now goes into the slider, until you press Done.");
        }
    }

    fn finish_slider(&mut self, label: &str, group: &str) {
        self.stop_playing();
        match self.studio.finish_slider(label, group) {
            Ok(left_out) => {
                // What is left in the panel is the new slider.
                self.pick_part(None);
                self.message = None;
                if !left_out.is_empty() {
                    let left_out = left_out.join(", ");
                    self.say(format!(
                        "A slider can't change this, so it stays: {left_out}"
                    ));
                }
            }
            Err(why) => self.say(why),
        }
    }

    /// Whether a slider has to be finished before anything can happen to the whole creature.
    /// Tells the artist if so.
    fn is_kept_by_slider(&mut self) -> bool {
        let is_shaping = self.studio.is_shaping();
        if is_shaping {
            self.unfolds = true;
            self.say("Finish the slider first. Press Done or Cancel on the right.");
        }
        is_shaping
    }

    fn set_mirror(&mut self, on: bool) {
        if !self.studio.can_mirror() {
            return self.say("The demo arm has only one side. Start a new creature to mirror.");
        }
        self.stop_playing();
        self.studio.set_mirror(on);
        self.say(if on {
            "Mirror is on. New parts and changes go on both sides."
        } else {
            "Mirror is off. Each side is on its own."
        });
    }

    fn finish_tuning(&mut self) {
        match self.tuning.take() {
            Some(Tuning::Joint) => self.studio.drop_joint(),
            Some(Tuning::Veins) => self.studio.veins_release(),
            Some(Tuning::Stroke) => self.studio.stroke_release(),
            Some(Tuning::Finish) => self.studio.finish_release(),
            Some(Tuning::Expression) => self.studio.face_release(),
            Some(Tuning::Floor) => self.studio.release_floor(),
            Some(Tuning::Bones) if self.travel.is_replay => {}
            Some(Tuning::Bones) => prefs::set_bone_strength(self.bone_strength),
            Some(Tuning::Dial) => match self.tunes() {
                Tunes::Row => self.studio.finish_row_dial(),
                Tunes::Split => self.studio.finish_split_dial(),
                Tunes::Strap => self.studio.finish_strap_dial(),
                Tunes::Plate => self.studio.finish_dial(),
                Tunes::String => self.studio.finish_string_dial(),
                Tunes::Fan => {
                    if !self.studio.fan_release() {
                        self.say(FAN_STAYS);
                    }
                }
                Tunes::Eye => self.studio.eye_release(),
                Tunes::Skin => self.studio.hide_release(),
                Tunes::Mouth => self.studio.jaw_release(),
                Tunes::Lock => {
                    self.studio.lock_release();
                }
                Tunes::Web => self.studio.web_release(),
                Tunes::Limb => {
                    self.studio.limb_release();
                    self.studio.release_muscle();
                    self.studio.drop_joint();
                }
                Tunes::Loose | Tunes::Shape | Tunes::Nothing => {}
            },
            None => return,
        }
        self.changed = true;
        self.redraw();
    }

    /// Takes the keyboard from the field that has it. The panels hand over what was typed when
    /// they are drawn next, and then the rest follows.
    fn finish_typing(&mut self, then: AfterTyping) {
        self.leave_field();
        self.after_typing = Some(then);
        self.redraw();
    }

    fn leave_field(&mut self) {
        self.leaves_field = true;
    }

    /// Goes on to something else, but first asks about work that would be lost.
    fn put_away(&mut self, next: Next) {
        if self.is_typing {
            return self.finish_typing(AfterTyping::PutAway(next));
        }
        if self.is_kept_by_slider() {
            return;
        }
        self.let_go();
        self.finish_tuning();
        self.next = Some(next);
        if !self.studio.is_unsaved() {
            self.go_on();
        }
    }

    /// Does what was waiting, whether the creature is saved or not.
    fn go_on(&mut self) {
        match self.next.take() {
            // The creature comes in the next step.
            Some(next) if self.waits_for_trip(&next) => {}
            Some(Next::New(clay)) => self.show(Creature::start(clay)),
            Some(Next::From(name)) => {
                let path = prefabs::body(&name).ok_or(format!("there is no body called {name}"));
                self.show(
                    path.map_err(Into::into)
                        .and_then(|path| Creature::start_from(&path)),
                );
            }
            Some(Next::Demo) => self.show(Ok(Creature::demo())),
            Some(Next::Open(path)) => self.show(Creature::open(&path, &[])),
            Some(Next::Quit) => {
                self.end_trip();
                self.keeper.finish();
                self.is_done = true;
            }
            None => {}
        }
    }

    /// Does what the artist wants with the first thing that a crash left behind.
    fn recover(&mut self, answer: Answer) {
        if self.crashed.is_empty() {
            return;
        }
        match answer {
            Answer::BringBack => {
                let leftover = self.crashed.remove(0);
                match Creature::restore(leftover.work.clone()) {
                    Ok(creature) => {
                        self.show(Ok(creature));
                        self.keeper.take_over(leftover);
                        // Letting go of the others means they are offered the next time.
                        let others = std::mem::take(&mut self.crashed);
                        self.say(if others.is_empty() {
                            "It's back. Press Save to keep it."
                        } else {
                            "It's back. Press Save to keep it. There is more from other \
                             windows, and you are asked about that at the next start."
                        });
                    }
                    Err(error) => {
                        self.say(format!("It could not be brought back: {error}"));
                    }
                }
            }
            Answer::ThrowAway => self.crashed.remove(0).throw_away(),
            Answer::Later => self.crashed.clear(),
        }
        self.redraw();
    }

    /// Puts another creature on the table, whatever is on it.
    fn show(&mut self, creature: Result<Creature, Box<dyn std::error::Error>>) {
        let creature = match creature {
            Ok(creature) => creature,
            Err(error) => return self.say(error.to_string()),
        };
        self.stop_playing();
        self.animate.forget();
        self.studio = creature.studio;
        self.path = creature.path;
        self.is_new = creature.is_new;
        let starts_empty = creature.is_new && !creature.is_sample;
        self.notices = creature.notices;
        self.home = self.framed(first_view(&self.studio, starts_empty));
        self.camera = self.home;
        self.looks.clear();
        self.spot = None;
        self.turn = None;
        self.gliding = None;
        self.ground = None;
        self.tall = None;
        self.parked = None;
        self.aim = None;
        self.tool = first_tool(starts_empty);
        self.close_choices();
        self.has_begun = true;
        self.hovered = None;
        self.selected = None;
        self.naming = None;
        self.save_error = None;
        // Even the same file may have changed.
        self.reload = Reload::default();
        self.message = None;
        self.changed = true;
        self.redraw();
        self.hear_shown();
    }

    fn dialog(&self) -> rfd::AsyncFileDialog {
        self.bare_dialog().add_filter("Creatures", &["flesh"])
    }

    /// A dialog that starts where the creature is.
    fn bare_dialog(&self) -> rfd::AsyncFileDialog {
        let folder = self.path.as_ref().and_then(|path| path.parent());
        let folder = folder.map_or_else(shelf::shelf, |folder| folder.to_owned());
        let mut dialog = rfd::AsyncFileDialog::new();
        if folder.is_dir() {
            dialog = dialog.set_directory(folder);
        }
        dialog
    }

    /// Asks for a file without holding up the window.
    fn ask_for_file(
        &mut self,
        dialog: rfd::AsyncFileDialog,
        saves: bool,
        picked: impl FnOnce(PathBuf) -> Picked + Send + 'static,
    ) {
        self.errands.push(Errand::File {
            dialog: Box::new(dialog),
            saves,
            picked: Box::new(picked),
        });
    }

    fn browse(&mut self) {
        self.ask_for_file(self.dialog(), false, Picked::Open);
    }

    /// Saves the creature where it is. A new one first needs a name.
    fn save(&mut self) {
        if self.is_kept_by_slider() {
            return;
        }
        if !self.studio.can_save() || self.is_new {
            return self.ask_where_to_save();
        }
        let saved = self.studio.save();
        self.finish_saving(saved);
    }

    fn ask_where_to_save(&mut self) {
        if !self.studio.can_save() {
            return self
                .say("The demo arm cannot be saved. Start a new creature to keep your work.");
        }
        if self.is_kept_by_slider() {
            return;
        }
        let name = if self.is_new {
            // The dialog cannot start in a folder that is not there.
            if let Some(folder) = self.path.as_ref().and_then(|path| path.parent()) {
                let _ = std::fs::create_dir_all(folder);
            }
            format!("{}.flesh", self.name())
        } else {
            format!("{} copy.flesh", self.name())
        };
        self.ask_for_file(self.dialog().set_file_name(name), true, Picked::SaveAs);
    }

    fn save_as(&mut self, picked: PathBuf) {
        let path = shelf::with_ending(&picked);
        if path != picked && path.exists() {
            // The dialog only asked about the name without the ending.
            let name = shelf::name(&path);
            return self.say(format!("There already is a {name}. Pick another name."));
        }
        let saved = self.studio.save_as(&path);
        if saved.is_ok() {
            self.path = Some(path);
        }
        self.finish_saving(saved);
    }

    fn ask_where_to_keep(&mut self) {
        let joint = self
            .selected()
            .map(|handle| self.studio.handles()[handle].joint);
        self.keeping = joint.map(|joint| self.studio.armature().name(joint).to_owned());
        let dialog = self.bare_dialog().add_filter("Pieces", &["flesh"]);
        // Where the app looks for them.
        let dialog = match pieces::own_folder() {
            Some(folder) if std::fs::create_dir_all(&folder).is_ok() => {
                dialog.set_directory(folder)
            }
            _ => dialog,
        };
        let name = dialog.set_file_name("my_piece.flesh");
        self.ask_for_file(name, true, Picked::Piece);
    }

    /// Writes the limb that was selected as a piece, and has it ready to drag out.
    fn keep_piece(&mut self, picked: &Path) {
        let path = shelf::with_ending(picked);
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        if path != picked && path.exists() {
            return self.say(format!("There already is a {name}. Pick another name."));
        }
        let joint = self.keeping.take();
        let joint = joint.and_then(|joint| self.studio.handle_named(&joint));
        let text = joint.and_then(|joint| self.studio.as_piece(joint, &name));
        // One that cannot be used is better not written.
        let is_good = |text: &String| pieces::read(&name, text).is_ok();
        let Some(text) = text.filter(is_good) else {
            return self.say("This limb cannot be a piece. Nothing was saved.");
        };
        if let Err(error) = std::fs::write(&path, text) {
            return self.say(format!("Nothing was saved: {error}"));
        }
        self.studio.find_pieces();
        let is_found = self.studio.piece_names().any(|piece| piece == name);
        if is_found {
            self.studio.set_piece(&name);
        }
        self.say(match is_found {
            true => format!("{name} is in the Pieces tool now, for every creature."),
            false => format!("{name} is saved, but the app only finds pieces in their folder."),
        });
    }

    /// Has the next picture drawn that is not there yet. One at a time, and only while
    /// somebody looks at them, so that the graphics card stays free.
    fn draw_next(&mut self) {
        let is_soon = |prefab: &&Prefab| matches!(prefab.picture, Picture::Soon);
        let next = self.prefabs.iter().find(is_soon);
        if let Some(path) = next.and_then(|prefab| prefab.path.clone())
            && !self.is_drawing
        {
            self.is_drawing = true;
            self.errands.push(Errand::Work(Box::new(move || {
                let picture = prefabs::draw(&path);
                Picked::Drawn(path, picture)
            })));
        }
    }

    fn close_choices(&mut self) {
        self.choices = None;
        self.prefabs = Vec::new();
    }

    fn ask_where_to_keep_body(&mut self) {
        let dialog = self.bare_dialog().add_filter("Creatures", &["flesh"]);
        // Where the app looks for them.
        let folder = prefabs::own_bodies();
        let dialog = match std::fs::create_dir_all(&folder) {
            Ok(()) => dialog.set_directory(folder),
            Err(_) => dialog,
        };
        let name = dialog.set_file_name(format!("{}.flesh", self.name()));
        self.ask_for_file(name, true, Picked::Body);
    }

    /// Writes the creature as one to start others from. It stays the one that is worked on,
    /// saved or not.
    fn keep_body(&mut self, picked: &Path) {
        let path = shelf::with_ending(picked);
        let name = shelf::name(&path);
        if path != picked && path.exists() {
            return self.say(format!("There already is a {name}. Pick another name."));
        }
        let Some([text, _]) = self.studio.contents() else {
            return self.say("This creature cannot be kept. Nothing was saved.");
        };
        if let Err(error) = std::fs::write(&path, text) {
            return self.say(format!("Nothing was saved: {error}"));
        }
        self.say(match path.parent() == Some(&prefabs::own_bodies()) {
            true => format!("You can start from {name} now, under Prefabs."),
            false => format!("{name} is saved, but the app only finds prefabs in their folder."),
        });
    }

    fn ask_where_to_export(&mut self) {
        let order = self.order;
        if self.is_kept_by_slider() {
            return;
        }
        let dialog = self
            .bare_dialog()
            .add_filter("FBX, with bones", &["fbx"])
            .add_filter("OBJ, only the quads", &["obj"])
            .set_file_name(format!("{}.fbx", self.name()));
        self.ask_for_file(dialog, true, move |path| Picked::Export { path, order });
    }

    fn ask_where_to_print(&mut self) {
        let dialog = self
            .bare_dialog()
            .add_filter("STL, for any slicer", &["stl"])
            .set_file_name(format!("{}.stl", self.name()));
        let print = self.print;
        self.ask_for_file(dialog, true, move |path| Picked::Print { path, print });
    }

    /// Writes the creature as a solid, the way it stands there.
    fn print(&mut self, mut path: PathBuf, print: Print) {
        if path.extension().is_none() {
            path.set_extension("stl");
        }
        self.say("Casting it in one piece...");
        self.studio.finish_clay();
        let flesh = self.studio.standing_flesh();
        self.errands.push(Errand::Work(Box::new(move || {
            let told = export::print(&flesh, &print, &path);
            let told = told.unwrap_or_else(|error| format!("Nothing was exported: {error}"));
            Picked::Exported(told)
        })));
    }

    /// Writes the creature for other tools. That takes a minute or more, so it happens on
    /// the side.
    fn export(&mut self, mut path: PathBuf, order: Parcel) {
        if path.extension().is_none() {
            path.set_extension("fbx");
        }
        self.say("Turning flesh into quads...");
        let (name, armature) = (self.name().to_owned(), self.studio.shown_armature().clone());
        let original = self.studio.original();
        let size = Size {
            scale: self.studio.scale(),
            unit: None,
        };
        self.studio.finish_clay();
        let flesh = self.studio.resting_flesh();
        let moves = self.studio.moves().to_vec();
        let floor = self.studio.standing_on();
        let scars = self.studio.strokes().to_vec();
        let masks = self.studio.masks().to_vec();
        self.errands.push(Errand::Work(Box::new(move || {
            let settings = Settings {
                in_layers: order.in_layers,
                side: order.side,
                size,
                ..Settings::default()
            };
            let told = export(
                &name,
                &armature,
                original.as_ref(),
                &flesh,
                &moves,
                Some(&floor),
                &scars,
                &masks,
                &path,
                &settings,
            );
            let told = told.map_or_else(
                |error| format!("Nothing was exported: {error}"),
                |exported| exported.told,
            );
            Picked::Exported(told)
        })));
    }

    fn finish_saving(&mut self, saved: Result<(), SaveError>) {
        self.is_unchecked = true;
        match saved {
            Ok(()) => {
                self.is_new = false;
                self.save_error = None;
                self.message = None;
                if let Some(older) = self.studio.take_merged() {
                    let older = older.file_name().unwrap_or_default().to_string_lossy();
                    self.say(format!(
                        "Everything is in one file now. {older} is not needed any more."
                    ));
                }
                self.go_on();
            }
            Err(error) => {
                eprintln!("{error}");
                let why = match error {
                    SaveError::ChangedOnDisk(_) => {
                        self.check_file();
                        format!("{error}. Save as keeps yours under another name.")
                    }
                    SaveError::Write(..) => error.to_string(),
                };
                self.next = None;
                self.say(why.clone());
                self.save_error = Some(why);
            }
        }
    }

    fn selected(&self) -> Option<usize> {
        let handle = self.studio.handle_named(self.selected.as_ref()?)?;
        match self.tool {
            Tool::Select | Tool::Stretch | Tool::Grow => Some(handle),
            Tool::Pose | Tool::Muscle => self.studio.folding(handle),
            Tool::Shape
            | Tool::Fan
            | Tool::Web
            | Tool::Fat
            | Tool::Skin
            | Tool::Plate
            | Tool::String
            | Tool::Scar
            | Tool::Cut
            | Tool::Sculpt
            | Tool::Vein
            | Tool::Mask
            | Tool::Hair
            | Tool::Fuse
            | Tool::Duplicate => None,
        }
    }

    /// What the Select tool holds.
    fn to_copy(&self) -> Option<String> {
        if self.tool != Tool::Select {
            return None;
        }
        let part = self.studio.selected_part().map(|part| part.to_string());
        part.or_else(|| Some(self.studio.handle_name(self.selected()?).to_owned()))
    }

    fn copy_across(&mut self) {
        self.stop_playing();
        let Some(name) = self.to_copy() else {
            return;
        };
        match self.studio.copy_across(&name) {
            // The copy gave it another name.
            Some(name) if self.selected.is_some() => self.selected = Some(name),
            Some(_) => {}
            None => self.say("Something else in the creature's file keeps this from being copied."),
        }
    }

    /// A joint of the limb that was touched last.
    fn limb(&self) -> Option<usize> {
        self.studio.handle_named(self.selected.as_ref()?)
    }

    /// The joint that a pin goes on: the one that was taken hold of, and not the one that
    /// bent, which is what the other settings are for.
    fn pinnable(&self) -> Option<usize> {
        self.selected.as_ref()?;
        self.studio.handle_named(self.touched.as_ref()?)
    }

    /// The joint whose limits can be set.
    fn turned(&self) -> Option<usize> {
        match self.tool {
            Tool::Pose => self.studio.turning_handle(self.limb()?),
            Tool::Select | Tool::Stretch => self.limb().filter(|joint| self.studio.turns(*joint)),
            _ => None,
        }
    }

    /// The dial for the limits of the joint in hand.
    fn limits_on(&self, on_window: impl Fn([f32; 2]) -> [f32; 2]) -> Option<Limits> {
        if self.tool != Tool::Pose || self.playing.is_some() {
            return None;
        }
        let turned = self.turned()?;
        let dial = self.studio.turn_dial(turned, &self.camera)?;
        let hovered = self.limit.filter(|_| self.drag.is_none());
        let ghosts = hovered.map_or_else(Vec::new, |grip| {
            self.studio.ghosts(turned, &self.camera, grip)
        });
        let line = |line: Vec<[f32; 2]>| line.into_iter().map(&on_window).collect();
        let grips = dial.grips.into_iter();
        Some(Limits {
            middle: on_window(dial.middle),
            is_cone: dial.is_cone,
            edge: line(dial.edge),
            needle: on_window(dial.needle),
            ring: line(dial.ring),
            twist: line(dial.twist),
            bends: dial
                .bends
                .into_iter()
                .map(|(grip, way)| (grip, line(way)))
                .collect(),
            stuck: dial.stuck.into_iter().map(&on_window).collect(),
            grips: grips.map(|(grip, at)| (grip, on_window(at))).collect(),
            hot: self.limit,
            ghosts: ghosts
                .into_iter()
                .map(|bone| bone.map(&on_window))
                .collect(),
        })
    }

    /// How far the limb in hand glides, on the skin.
    fn glide_rim(&self) -> Vec<Vec3> {
        let turned = self
            .turned()
            .filter(|_| self.tool == Tool::Pose && self.playing.is_none());
        turned.map_or_else(Vec::new, |joint| self.studio.glide_rim(joint))
    }

    fn limit_under_cursor(&self) -> Option<TurnGrip> {
        if self.tool != Tool::Pose {
            return None;
        }
        let (at, reach) = self.touch()?;
        self.studio
            .turn_grip_near(self.turned()?, &self.camera, at, reach)
    }

    fn loose_dial(&self, limb: usize) -> Dial {
        Dial {
            label: FLOPPY.to_owned(),
            value: self.studio.loose(limb),
            range: [0.0, 1.0],
        }
    }

    fn loosen(&mut self, loose: f32) {
        self.stop_playing();
        if let Some(limb) = self.limb()
            && !self.studio.set_loose(limb, loose)
        {
            self.say("Something else in the creature's file sets how loose this is.");
        }
        self.tuning = Some(Tuning::Joint);
    }

    /// What the dials are for.
    fn tunes(&self) -> Tunes {
        match self.tool {
            Tool::Select if self.studio.tunes_row() => Tunes::Row,
            Tool::Select
                if let Some(joint) = &self.selected
                    && self.studio.tunes_split(joint) =>
            {
                Tunes::Split
            }
            Tool::Select if self.studio.picked().is_some() => Tunes::Plate,
            Tool::Select if self.studio.has_picked_strap() => Tunes::Strap,
            Tool::Select
                if self.tuned == Some(Tunes::Web) && self.studio.picked_web_name().is_none() =>
            {
                Tunes::Nothing
            }
            Tool::Select if let Some(tuned) = self.tuned => tuned,
            _ if self.sets_thickness() && self.selected.is_some() => Tunes::Limb,
            Tool::Plate => Tunes::Plate,
            Tool::String => Tunes::String,
            Tool::Pose => Tunes::Loose,
            Tool::Shape => Tunes::Shape,
            Tool::Hair => Tunes::Lock,
            Tool::Web
                if self.tuned == Some(Tunes::Web) && self.studio.picked_web_name().is_some() =>
            {
                Tunes::Web
            }
            Tool::Muscle => Tunes::Strap,
            Tool::Skin => Tunes::Skin,
            Tool::Fan => match self.studio.feature() {
                Some(Feature::Eye) => Tunes::Eye,
                Some(Feature::Mouth) => Tunes::Mouth,
                None => Tunes::Fan,
            },
            _ => Tunes::Nothing,
        }
    }

    /// Whether the brush for masks is in hand.
    fn paints(&self) -> bool {
        self.tool == Tool::Mask || self.tool == Tool::Skin && self.studio.is_hide_painted()
    }

    /// Whether the tool in hand sets how thick the selected joint is, and not its tone.
    fn sets_thickness(&self) -> bool {
        matches!(self.tool, Tool::Select | Tool::Stretch | Tool::Grow)
    }

    fn select(&mut self, handle: Option<usize>) {
        self.tuned = None;
        self.is_whole = false;
        self.selected = handle.map(|handle| self.studio.handle_name(handle).to_owned());
    }

    /// A point of the window, in window heights right and up from its middle.
    fn place(&self, at: Point) -> [f32; 2] {
        let [width, height] = self.sheet.size.map(f64::from);
        let x = (at.x - 0.5 * width) / height;
        let y = (0.5 * height - at.y) / height;
        [x as f32, y as f32]
    }

    /// The ray under a point of the window.
    fn ray(&self, at: Point) -> Vec3 {
        let [x, y] = self.place(Point::new(at.x + self.aside[0], at.y + self.aside[1]));
        self.camera.ray(x, y)
    }

    /// Whether the cursor is over a panel.
    fn is_over_panel(&self) -> bool {
        self.choices.is_some() || self.next.is_some() || !self.crashed.is_empty() || self.is_covered
    }

    /// Whether a drag from here turns or slides the view, whatever is under it.
    fn is_steering(&self) -> bool {
        self.modifiers.shift_key() || self.modifiers.alt_key()
    }

    /// Where the cursor is and how far around it counts, in window heights.
    fn touch(&self) -> Option<([f32; 2], f32)> {
        Some((self.place(self.cursor), self.reach()))
    }

    /// How far around a mark still counts as on it, in window heights.
    fn reach(&self) -> f32 {
        let height = self.sheet.size[1] as f32;
        HANDLE_REACH * (height / 900.0).max(1.0) / height
    }

    /// The joint whose marker is under the cursor.
    fn marker_under_cursor(&self) -> Option<usize> {
        let is_there = self.show_bones || self.finds_hidden_bones();
        let (at, reach) = self.touch().filter(|_| is_there)?;
        let selected = self.selected().filter(|_| self.tool == Tool::Select);
        if self.show_bones {
            self.studio
                .handle_near_on(selected, &self.camera, at, reach)
        } else {
            self.studio
                .handle_in_sight_near(selected, &self.camera, at, reach)
        }
    }

    /// The handle of what is selected that is here, and whose it is. Both what lights up and
    /// what a press takes hold of come from this.
    fn gizmo_under(&self, at: [f32; 2], reach: f32) -> Option<(GizmoOf, Grip)> {
        let camera = &self.camera;
        let plate = self.studio.grip_near(camera, at, reach);
        if let Some(grip) = plate {
            return Some((GizmoOf::Plate, grip));
        }
        if let Some(limb) = self.limb_in_hand() {
            let grip = self.studio.limb_grip_near(limb, camera, at, reach);
            grip.map(|grip| (GizmoOf::Limb(limb), grip))
        } else {
            self.selected().and_then(|joint| {
                let grip = self.studio.joint_grip_near(joint, camera, at, reach);
                grip.map(|grip| (GizmoOf::Joint(joint), grip))
            })
        }
    }

    /// Whether bones that are hidden still light up under the pointer, and can be grabbed.
    /// Other tools work on the flesh, where a joint that nobody sees would be in the way.
    fn finds_hidden_bones(&self) -> bool {
        matches!(self.tool, Tool::Select | Tool::Pose | Tool::Stretch)
    }

    /// The bone to light up: the one that ends at the joint under the pointer, or else the
    /// one that the pointer is on.
    fn bone_under_cursor(&self) -> Option<[Vec3; 2]> {
        if !self.finds_hidden_bones() || self.grip.is_some() || self.limit.is_some() {
            return None;
        }
        if let Some(bone) = self.hovered.and_then(|handle| self.studio.bone_to(handle)) {
            return Some(bone);
        }
        let (at, reach) = self.touch()?;
        self.studio.bone_near(&self.camera, at, reach).or_else(|| {
            let ray = self.ray(self.cursor);
            let eye = self.camera.eye();
            // A click there would pick up something else.
            let is_covered =
                self.plate_under_cursor().is_some() || self.studio.strap_under(eye, ray).is_some();
            (!is_covered).then(|| self.studio.bone_ends_under(eye, ray))?
        })
    }

    /// The segment of a divided bone that a drag here would make longer or shorter.
    fn segment_under_cursor(&self) -> Option<Arc<str>> {
        // Without its key, Grow moves what is there too.
        let moves = self.tool == Tool::Stretch || self.tool == Tool::Grow && !self.makes();
        if !moves || self.marker_under_cursor().is_some() {
            return None;
        }
        self.studio
            .segment_under(self.camera.eye(), self.ray(self.cursor))
    }

    /// The joint that the tool would take hold of here. Any flesh will do.
    fn joint_under_cursor(&self) -> Option<usize> {
        // A segment of a bone is what it looks like, and not a joint next to it.
        if self.segment_under_cursor().is_some() {
            return None;
        }
        match self.tool {
            Tool::Shape
            | Tool::Fan
            | Tool::Web
            | Tool::Fat
            | Tool::Skin
            | Tool::Scar
            | Tool::Sculpt
            | Tool::Vein
            | Tool::Mask
            | Tool::Hair
            | Tool::Plate
            | Tool::Fuse
            | Tool::Duplicate => None,
            // New limbs come out of the flesh itself, and muscles go on it.
            Tool::Grow | Tool::Muscle => self.marker_under_cursor(),
            // What is solid has no flesh to pull at, so any place on it will do.
            Tool::Select => self.marker_under_cursor().or_else(|| {
                let ray = self.ray(self.cursor);
                self.studio.solid_under(self.camera.eye(), ray)
            }),
            Tool::Pose if self.studio.shaped().is_some() && self.studio.pulls_skin() => None,
            Tool::Pose | Tool::Stretch | Tool::String | Tool::Cut => {
                self.marker_under_cursor().or_else(|| {
                    let ray = self.ray(self.cursor);
                    if self.tool == Tool::Pose
                        && (self.studio.is_on_tug(&self.camera, ray)
                            || self.studio.face_under(&self.camera, ray).is_some())
                    {
                        return None;
                    }
                    let eye = self.camera.eye();
                    let swing = (self.tool == Tool::Pose)
                        .then(|| self.studio.handle_to_swing(eye, ray))
                        .flatten();
                    let is_cutting = self.tool == Tool::Cut;
                    swing.or_else(|| self.studio.handle_under(eye, ray, is_cutting))
                })
            }
        }
    }

    /// The string that a cut here would take off. A joint's marker comes first.
    fn string_under_cursor(&self) -> Option<HungString> {
        if self.tool != Tool::Cut || self.marker_under_cursor().is_some() {
            return None;
        }
        let (at, reach) = self.touch()?;
        self.studio.string_near(&self.camera, at, 0.6 * reach)
    }

    /// The scar that a cut here would wipe off. A joint's marker comes first.
    fn lock_under_cursor(&self) -> Option<([usize; 2], f32)> {
        if self.tool != Tool::Cut || self.marker_under_cursor().is_some() {
            return None;
        }
        let (at, reach) = self.touch()?;
        self.studio.lock_near(&self.camera, at, reach)
    }

    fn scar_under_cursor(&self) -> Option<Vec<Vec3>> {
        if self.tool != Tool::Cut || self.marker_under_cursor().is_some() {
            return None;
        }
        let ray = self.ray(self.cursor);
        let scar = self.studio.scar_at(self.camera.eye(), ray);
        (!scar.is_empty()).then_some(scar)
    }

    /// The plate that a cut here would take out. A scar in it comes first.
    fn plate_under_cursor(&self) -> Option<Arc<str>> {
        let at = self.place(self.cursor);
        self.studio.plate_near(&self.camera, at)
    }

    /// The strung muscle that a cut here would take off. A scar on it comes first.
    fn strap_under_cursor(&self) -> Option<Arc<str>> {
        if self.tool != Tool::Cut || self.marker_under_cursor().is_some() {
            return None;
        }
        self.studio
            .strap_under(self.camera.eye(), self.ray(self.cursor))
    }

    /// The skin between limbs that is under the cursor. A joint's marker comes first.
    fn web_under_cursor(&self) -> Option<Arc<str>> {
        if self.marker_under_cursor().is_some() {
            return None;
        }
        self.studio
            .web_under(self.camera.eye(), self.ray(self.cursor))
    }

    /// Whether the pointer is on a dot, and nothing is in hand.
    fn is_pointing_at(&self, dot: Vec3) -> bool {
        self.drag.is_none()
            && self
                .touch()
                .is_some_and(|(at, reach)| self.studio.is_near_dot(&[dot], &self.camera, at, reach))
    }

    /// The joint that was selected, where [`selected`](Self::selected) goes for the one that
    /// folds before it.
    fn muscled_end(&self) -> Option<usize> {
        self.studio.handle_named(self.selected.as_ref()?)
    }

    /// The bones whose own muscle can slide along them with the tool in hand, by their ends,
    /// and where it is thickest: the one that is selected and the one under the pointer.
    fn limb_bulges(&self) -> Vec<(usize, Vec3)> {
        let is_on = self.tool == Tool::Muscle && !self.makes() && self.playing.is_none();
        if !(is_on || self.studio.is_sliding_bulge()) || !self.studio.muscles().is_empty() {
            return Vec::new();
        }
        let selected = self.muscled_end();
        let hint = self.bulge_hint.filter(|hint| selected != Some(*hint));
        let ends = selected.into_iter().chain(hint);
        ends.filter_map(|end| Some((end, self.studio.bulge_place(end)?)))
            .collect()
    }

    /// The one of them whose dot is here.
    fn limb_bulge_near(&self, at: [f32; 2], reach: f32) -> Option<usize> {
        let bulges = self.limb_bulges().into_iter();
        let near = bulges.filter_map(|(end, place)| {
            let [x, y] = self.camera.locate(place);
            let away = (x - at[0]).hypot(y - at[1]);
            (away < reach).then_some((end, away))
        });
        near.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(end, _)| end)
    }

    fn find_bulge_hint(&mut self) {
        let ray = self.ray(self.cursor);
        self.bulge_hint = self.studio.limb_muscle_under(self.camera.eye(), ray);
    }

    /// What of the selected muscles a press here takes hold of, or lights up before it.
    fn muscle_hold(&self, at: [f32; 2], reach: f32) -> Option<MuscleHold> {
        let makes = self.tool == Tool::Muscle && self.makes();
        self.studio.muscle_hold(&self.camera, at, reach, makes)
    }

    fn take_muscle(&mut self, hold: MuscleHold, at: [f32; 2], reach: f32) -> Option<Drag> {
        self.muscles_before = self.studio.muscles().to_vec();
        self.select(None);
        let (is_held, drag) = match hold {
            MuscleHold::Knot(kind) => {
                self.held_knot = Some(kind);
                let is_held = self.studio.knot_press(kind, &self.camera, at, reach);
                (is_held, Drag::Strap)
            }
            MuscleHold::Grip(grip) => {
                self.grip = Some(grip);
                let is_held = self.studio.muscle_grip_press(&self.camera, at, grip);
                (is_held, Drag::Muscles)
            }
        };
        Some(if is_held { drag } else { Drag::Done })
    }

    /// The place where two limbs meet that a click here would melt or part.
    fn meeting_under_cursor(&self) -> Option<Meeting> {
        if self.tool != Tool::Fuse {
            return None;
        }
        let (at, reach) = self.touch()?;
        self.studio.meeting_near(&self.camera, at, reach)
    }

    /// The limbs that a click here is about: the one to take as done, or with Shift the one
    /// that is to be made like it, and with the mirror on the one across from that.
    fn limb_to_duplicate(&self) -> Vec<JointId> {
        let is_elsewhere = self.is_over_panel() || self.aim.is_some() || self.drag.is_some();
        if self.tool != Tool::Duplicate || is_elsewhere || self.modifiers.alt_key() {
            return Vec::new();
        }
        let under = self
            .studio
            .limb_under(&self.camera, self.place(self.cursor));
        match under {
            Some(limb) if self.modifiers.shift_key() => self.studio.to_make_like_it(limb),
            limb => limb.into_iter().collect(),
        }
    }

    /// Makes limbs like the one that is done.
    fn duplicate(&mut self, onto: &[JointId]) {
        self.stop_playing();
        match self.studio.duplicate_more(onto) {
            Some(1) => self.say("Done. Undo takes it back."),
            Some(count) => self.say(format!("Done on {count} limbs. Undo takes it back.")),
            None => self.say("These two can't be made alike."),
        }
        self.changed = true;
    }

    /// Works out what a drag from here would do, to show it.
    fn point(&mut self) {
        self.hovered = None;
        self.grip = None;
        self.limit = None;
        self.splits = None;
        self.stroke_under = None;
        self.doomed.clear();
        self.hinted.clear();
        self.bulge_hint = None;
        self.held_knot = None;
        self.pointer = CursorIcon::Grab;
        // To a brush, Shift and Alt mean something else.
        let has_brush = (self.tool == Tool::Sculpt || self.paints()) && !self.picks_strokes;
        let has_brush =
            has_brush || self.combs() || self.paints_hair() || self.tool == Tool::Duplicate;
        let is_steering = self.is_steering() && !has_brush;
        let is_elsewhere = self.is_over_panel() || self.aim.is_some();
        if is_steering || self.playing.is_some() || is_elsewhere {
            return;
        }
        // A trim can start anywhere.
        if self.trims() || self.tool == Tool::Vein && self.makes() {
            self.pointer = CursorIcon::Crosshair;
            return;
        }
        if self.picks_strokes {
            let ray = self.ray(self.cursor);
            let under = self.studio.strokes_under(&self.camera, ray);
            self.stroke_under = under.first().copied();
            if self.stroke_under.is_some() {
                self.pointer = CursorIcon::Move;
            }
            return;
        }
        if let Some(string) = self.string_under_cursor() {
            let twin = string.name.and_then(|name| self.studio.other_string(&name));
            let twin = twin.and_then(|twin| {
                let mut strings = self.studio.strings(&self.camera).into_iter();
                strings.find(|string| string.name.as_ref() == Some(&twin))
            });
            let twin = twin.and_then(|string| string.bead);
            self.doomed = string.bead.into_iter().chain(twin).collect();
            self.pointer = CursorIcon::Crosshair;
            return;
        }
        if matches!(self.tool, Tool::Plate | Tool::String) && self.makes() {
            self.pointer = match self.is_on_skin() {
                true => CursorIcon::Copy,
                false => CursorIcon::Crosshair,
            };
            return;
        }
        if self.tool == Tool::String
            && let Some((at, reach)) = self.touch()
        {
            if self.studio.beat_near(at, reach).is_some() {
                self.pointer = CursorIcon::PointingHand;
                return;
            }
            if self.studio.is_on_bead(&self.camera, at, reach) {
                self.pointer = CursorIcon::ResizeHorizontal;
                return;
            }
            if self.marker_under_cursor().is_none()
                && let Some(plate) = self.plate_under_cursor()
            {
                self.pointer = if self.studio.can_teach(&plate) {
                    CursorIcon::Move
                } else {
                    CursorIcon::PointingHand
                };
                return;
            }
        }
        if self.tool == Tool::Duplicate {
            if !self.limb_to_duplicate().is_empty() {
                self.pointer = match self.modifiers.shift_key() {
                    true => CursorIcon::Copy,
                    false => CursorIcon::PointingHand,
                };
            }
            return;
        }
        if self.tool == Tool::Fuse {
            if self.meeting_under_cursor().is_some() {
                self.pointer = CursorIcon::PointingHand;
            }
            return;
        }
        if let Some((lock, along)) = self.lock_under_cursor() {
            let ends = self.studio.lock_lines(Some(lock)).into_iter();
            // Only what is past the cut.
            self.doomed = ends
                .flat_map(|line| line.into_iter().skip((along * 15.0) as usize))
                .collect();
            self.pointer = CursorIcon::Crosshair;
            return;
        }
        if self.tool == Tool::Hair
            && let Some((at, reach)) = self.touch()
        {
            self.pointer = CursorIcon::Crosshair;
            if self.combs() || self.paints_hair() {
                return;
            }
            if self.studio.lock_dot_near(&self.camera, at, reach).is_some() {
                self.pointer = CursorIcon::Move;
            } else if self.studio.lock_near(&self.camera, at, reach).is_some() {
                self.pointer = CursorIcon::PointingHand;
            }
            return;
        }
        if self.tool == Tool::Web {
            let is_on_line = self.is_on_line();
            self.pointer = if self.makes() && self.is_on_skin() {
                CursorIcon::Copy
            } else if !self.makes() && (is_on_line || self.web_under_cursor().is_some()) {
                CursorIcon::Move
            } else {
                CursorIcon::Default
            };
            return;
        }
        if let Some(scar) = self.scar_under_cursor() {
            self.doomed = scar;
            self.pointer = CursorIcon::Crosshair;
            return;
        }
        if self.tool == Tool::Cut
            && self.marker_under_cursor().is_none()
            && let Some(plate) = self.plate_under_cursor()
        {
            self.doomed = self.studio.plate_outline(&plate);
            self.pointer = CursorIcon::Crosshair;
            return;
        }
        if let Some(strap) = self.strap_under_cursor() {
            let twin = self.studio.other_strap(&strap);
            let both = [Some(strap), twin].into_iter().flatten();
            self.doomed = both
                .flat_map(|strap| self.studio.strap_line(&strap))
                .collect();
            self.pointer = CursorIcon::Crosshair;
            return;
        }
        if self.tool == Tool::Cut
            && let Some(web) = self.web_under_cursor()
        {
            self.doomed = self.studio.web_edge(&web);
            self.pointer = CursorIcon::Crosshair;
            return;
        }
        self.limit = self.limit_under_cursor();
        if self.limit.is_some() {
            self.pointer = CursorIcon::Move;
            return;
        }
        if matches!(self.tool, Tool::Muscle | Tool::Select)
            && let Some((at, reach)) = self.touch()
            && let Some(hold) = self.muscle_hold(at, reach)
        {
            match hold {
                MuscleHold::Knot(kind) => self.held_knot = Some(kind),
                MuscleHold::Grip(grip) => self.grip = Some(grip),
            }
            self.pointer = match hold {
                MuscleHold::Knot(KnotKind::Spare(_)) => CursorIcon::Copy,
                MuscleHold::Knot(KnotKind::Thick(_)) => CursorIcon::ResizeNwSe,
                MuscleHold::Knot(KnotKind::Wide) => CursorIcon::ResizeHorizontal,
                MuscleHold::Grip(grip) => pointer_on(grip),
                MuscleHold::Knot(_) => CursorIcon::Move,
            };
            return;
        }
        if self.tool == Tool::Muscle && self.makes() {
            self.pointer = match self.is_on_skin() {
                true => CursorIcon::Copy,
                false => CursorIcon::Crosshair,
            };
            return;
        }
        if self.tool == Tool::Muscle
            && let Some((at, reach)) = self.touch()
        {
            self.find_bulge_hint();
            if let Some(name) = self.studio.hinted_muscle(&self.camera, at, reach) {
                self.hinted = self.studio.dots_of(&name);
                if self
                    .studio
                    .is_near_dot(&self.hinted, &self.camera, at, reach)
                {
                    self.pointer = CursorIcon::Move;
                    return;
                }
            }
            if self.limb_bulge_near(at, reach).is_some() {
                self.pointer = CursorIcon::Move;
                return;
            }
            if self.studio.is_on_muscle(&self.camera, at) {
                self.pointer = CursorIcon::Move;
                return;
            }
        }
        self.splits = self.split_under_cursor();
        if self.splits.is_some() {
            self.pointer = CursorIcon::Copy;
            return;
        }
        if let Some((at, reach)) = self.touch() {
            self.grip = match self.tool {
                Tool::Select if !self.studio.group().is_empty() => {
                    self.studio.group_grip_near(&self.camera, at, reach)
                }
                Tool::Select => self.gizmo_under(at, reach).map(|(_, grip)| grip),
                Tool::Plate => self.studio.corner_near(&self.camera, at, reach),
                _ => None,
            };
            if let Some(grip) = self.grip {
                self.pointer = pointer_on(grip);
                return;
            }
        }
        if self.tool == Tool::Select && self.plate_under_cursor().is_some() {
            self.pointer = CursorIcon::Move;
            return;
        }
        if self.tool == Tool::Plate && self.plate_under_cursor().is_some() {
            self.pointer = CursorIcon::ResizeVertical;
            return;
        }
        self.hovered = self.joint_under_cursor();
        if let (Tool::Cut, Some(handle)) = (self.tool, self.hovered) {
            self.doomed = self.studio.beyond(handle);
        }
        let ray = self.ray(self.cursor);
        if self.tool == Tool::Select {
            let eye = self.camera.eye();
            let is_on_part = || {
                self.studio.strap_under(eye, ray).is_some()
                    || self.studio.eye_under(eye, ray).is_some()
                    || self.studio.web_under(eye, ray).is_some()
            };
            if self.hovered.is_some() || is_on_part() {
                self.pointer = CursorIcon::Move;
            }
            return;
        }
        let is_on_flesh = || self.studio.seen().raycast(self.camera.eye(), ray).is_some();
        if self.hovered.is_some() || is_on_flesh() {
            let is_on_muscle = self.tool == Tool::Muscle
                && (self.studio.has_muscle_under(self.camera.eye(), ray)
                    || self.touch().is_some_and(|(at, reach)| {
                        self.studio.is_on_strap(&self.camera, at, reach, false)
                    }));
            self.pointer = match self.tool {
                Tool::Muscle if !is_on_muscle => CursorIcon::Default,
                Tool::Pose | Tool::Stretch | Tool::Shape | Tool::Muscle | Tool::Fat => {
                    CursorIcon::Move
                }
                Tool::Fan if self.studio.feature() == Some(Feature::Mouth) => {
                    match self.studio.mouth_under(self.camera.eye(), ray) {
                        Some(true) => CursorIcon::Move,
                        Some(false) => CursorIcon::Copy,
                        None => CursorIcon::NotAllowed,
                    }
                }
                Tool::Fan if self.studio.feature() == Some(Feature::Eye) => {
                    match self.studio.eye_under(self.camera.eye(), ray) {
                        Some(_) if self.studio.is_on_edge(self.camera.eye(), ray) => {
                            CursorIcon::Grab
                        }
                        Some(_) => CursorIcon::Move,
                        None => CursorIcon::Copy,
                    }
                }
                Tool::Fan if self.studio.nose_under(self.camera.eye(), ray).is_some() => {
                    CursorIcon::Move
                }
                Tool::Fan if self.studio.is_on_fan(self.camera.eye(), ray) => CursorIcon::Move,
                Tool::Skin if !self.paints() => CursorIcon::PointingHand,
                Tool::Grow if self.makes() => CursorIcon::Copy,
                Tool::Grow if self.hovered.is_some() => CursorIcon::Move,
                Tool::Grow | Tool::String | Tool::Plate => CursorIcon::Default,
                Tool::Fan => CursorIcon::Copy,
                Tool::Select
                | Tool::Web
                | Tool::Skin
                | Tool::Scar
                | Tool::Sculpt
                | Tool::Vein
                | Tool::Mask
                | Tool::Hair
                | Tool::Cut
                | Tool::Fuse
                | Tool::Duplicate => CursorIcon::Crosshair,
            };
        }
    }

    /// A joint of the limb that shows places for more joints.
    fn limb_to_split(&self) -> Option<usize> {
        let shows = match self.tool {
            Tool::Select => !self.is_whole,
            tool => tool == Tool::Stretch,
        };
        self.selected().filter(|_| shows)
    }

    fn split_under_cursor(&self) -> Option<usize> {
        let limb = self.limb_to_split()?;
        let (at, reach) = self.touch()?;
        // A joint that is there already comes first, and so do the arrows.
        let is_on_gizmo = self.tool == Tool::Select
            && match self.limb_in_hand() {
                Some(limb) => self.studio.limb_grip_near(limb, &self.camera, at, reach),
                None => self.studio.joint_grip_near(limb, &self.camera, at, reach),
            }
            .is_some();
        if is_on_gizmo || self.marker_under_cursor().is_some() {
            return None;
        }
        self.studio.joint_place_near(limb, &self.camera, at, reach)
    }

    /// Puts a new joint in the bone under the cursor, and takes hold of it.
    fn press_split(&mut self) -> Option<Drag> {
        let end = self.split_under_cursor()?;
        let Some(new) = self.studio.split(end) else {
            self.say("This limb cannot get another joint. Its bones are curved, or it comes from another creature.");
            return Some(Drag::Done);
        };
        self.changed = true;
        let ray = self.ray(self.cursor);
        self.studio.grab(new, &self.camera, ray, Tool::Stretch);
        self.select(Some(new));
        self.hovered = Some(new);
        self.grabbed_at = self.cursor;
        Some(Drag::Joint)
    }

    /// Makes a corner a point, or smooth again, if this is the second click on it.
    fn double_click(&mut self) -> bool {
        let now = self.now();
        let before = self.clicked.take();
        let Some((at, reach)) = self.touch() else {
            return false;
        };
        let grip = self.studio.corner_near(&self.camera, at, reach);
        // The gizmo's arrows and ring lie over the plate too.
        let is_on_plate = grip.is_none()
            && self.tool == Tool::Select
            && self.studio.grip_near(&self.camera, at, reach).is_none()
            && self.plate_under_cursor().is_some();
        if !is_on_plate && !matches!(grip, Some(Grip::Corner(_))) {
            return false;
        }
        let is_second = before.is_some_and(|(last, place, when)| {
            let away = (place[0] - at[0]).hypot(place[1] - at[1]);
            last == grip && away < reach && now - when < DOUBLE
        });
        if !is_second {
            self.clicked = Some((grip, at, now));
            return false;
        }
        self.changed = true;
        if let Some(Grip::Corner(index)) = grip {
            return self.studio.sharpen_corner(index);
        }
        let is_punched = self.studio.punch_hole(&self.camera, at);
        if !is_punched {
            self.say("There is no room for a hole here.");
        }
        is_punched
    }

    /// Uses the tool on what is under the cursor. Returns `None` if there is nothing.
    fn press(&mut self) -> Option<Drag> {
        if self.playing.is_some() && self.animate.is_on {
            // It can be turned around while it goes on.
            return None;
        }
        // What swings on its own is hard to work on.
        self.pause();
        if self.swung.take().is_some() || self.studio.shows_take() {
            self.studio.steady();
            self.changed = true;
        }
        if self.tool != Tool::Pose {
            self.wobbled = None;
            self.changed |= self.studio.lay_flat();
        }
        if let Some(drag) = self.press_split() {
            return Some(drag);
        }
        self.was_making = false;
        let picks = self.tool == Tool::Select || self.tool == Tool::Plate && !self.makes();
        if picks && self.double_click() {
            return Some(Drag::Done);
        }
        // Picking and posing have nothing to do with layers.
        if !matches!(self.tool, Tool::Select | Tool::Pose)
            && let Some(why) = self.studio.why_not_on_layer()
            && self.is_on_skin()
        {
            self.say(format!(
                "{why}. Pick another edit layer, or the plain creature."
            ));
            return Some(Drag::Done);
        }
        let (eye, ray) = (self.camera.eye(), self.ray(self.cursor));
        match self.tool {
            Tool::Select => {
                let (at, reach) = self.touch()?;
                self.grabbed_at = self.cursor;
                if self.modifiers.control_key() || self.modifiers.super_key() {
                    return Some(Drag::Box);
                }
                if self.studio.pulls_row() && self.is_on_skin() {
                    let limb = self.selected();
                    let is_on_limb = limb.is_some() && self.joint_under_cursor() == limb;
                    if self.studio.row_press(limb, is_on_limb, &self.camera, at) {
                        self.select(None);
                        return Some(Drag::Row);
                    }
                }
                if !self.studio.group().is_empty() {
                    let marked = Some(reach);
                    if self.studio.group_grip_press(&self.camera, at, reach) {
                        self.grip = self.studio.group_grip_in_hand();
                        return Some(Drag::Group);
                    }
                    if self.studio.group_press(&self.camera, at, marked) {
                        return Some(Drag::Group);
                    }
                    // Turning the view keeps them.
                    self.studio.part_at(&self.camera, at, marked)?;
                    self.studio.ungroup();
                }
                // What is lit is what gets grabbed, whatever part is behind it. So this goes in
                // the same order as `hover`.
                if let Some(hold) = self.muscle_hold(at, reach) {
                    return self.take_muscle(hold, at, reach);
                }
                // All arms look alike this way, and none takes hold of something in its guard.
                #[expect(clippy::collapsible_match)]
                match self.gizmo_under(at, reach).map(|(of, _)| of) {
                    Some(GizmoOf::Plate) => {
                        if self.studio.select_press(&self.camera, at, reach) {
                            self.grip = self.studio.grip_in_hand();
                            self.select(None);
                            return Some(Drag::Part);
                        }
                    }
                    Some(GizmoOf::Limb(limb)) => {
                        if self.studio.limb_grip_press(limb, &self.camera, at, reach) {
                            self.grip = self.studio.limb_grip_in_hand();
                            return Some(Drag::Part);
                        }
                    }
                    Some(GizmoOf::Joint(joint)) => {
                        if self.studio.joint_grip_press(joint, &self.camera, at, reach) {
                            self.grip = self.studio.joint_grip_in_hand();
                            return Some(Drag::Part);
                        }
                    }
                    None => {}
                }
                if self.studio.eye_under(eye, ray).is_some()
                    && self.studio.eye_press(&self.camera, ray)
                {
                    self.studio.deselect();
                    self.select(None);
                    self.tuned = Some(Tunes::Eye);
                    return Some(Drag::Eye);
                }
                if self.studio.select_press(&self.camera, at, reach) {
                    self.grip = self.studio.grip_in_hand();
                    self.select(None);
                    return Some(Drag::Part);
                }
                let handle = self.joint_under_cursor();
                if let Some(handle) = handle {
                    self.studio.deselect();
                    // A claw or a horn goes as one piece, wherever the artist takes hold of it.
                    if self.studio.is_tucked(handle)
                        && let Some(first) = self.studio.solid_limb(handle)
                        && self.studio.solid_move_press(first, &self.camera, at)
                    {
                        self.select(Some(handle));
                        self.is_whole = true;
                        return Some(Drag::Part);
                    }
                    if self.studio.limb_press(handle, &self.camera, at) {
                        self.select(Some(handle));
                        return Some(Drag::Part);
                    }
                    self.studio.grab(handle, &self.camera, ray, Tool::Stretch);
                    self.select(Some(handle));
                    self.hovered = Some(handle);
                    return Some(Drag::Joint);
                }
                self.studio.deselect_plate();
                if self.studio.muscles_press(&self.camera, at) {
                    self.select(None);
                    return Some(Drag::Muscles);
                }
                self.studio
                    .web_press(&self.camera, ray)
                    .then_some(Drag::Web)
            }
            Tool::Pose | Tool::Stretch | Tool::Grow => {
                if let Some(limit) = self.limit_under_cursor()
                    && let (Some(joint), Some((at, reach))) = (self.turned(), self.touch())
                    && self.studio.turn_press(joint, &self.camera, at, reach)
                {
                    self.limit = Some(limit);
                    self.grabbed_at = self.cursor;
                    return Some(Drag::Limit);
                }
                if self.segment_under_cursor().is_some()
                    && let Some((at, _)) = self.touch()
                    && self.studio.segment_press(&self.camera, ray, at)
                {
                    self.grabbed_at = self.cursor;
                    return Some(Drag::Part);
                }
                self.was_making = self.tool == Tool::Grow && self.makes();
                // Without the key, Grow moves what is there, like Stretch.
                let tool = match self.tool {
                    Tool::Grow if !self.was_making => Tool::Stretch,
                    tool => tool,
                };
                let handle = self.joint_under_cursor();
                if handle.is_none()
                    && self.tool == Tool::Pose
                    && self.studio.tug_press(&self.camera, ray)
                {
                    self.select(None);
                    self.grabbed_at = self.cursor;
                    return Some(Drag::Tug);
                }
                if let Some(handle) = handle {
                    if self.tool == Tool::Pose && self.studio.is_stuck(handle) {
                        self.say("Everything from here to the middle of the body is locked.");
                    }
                    // Its root moves all of it and its tip makes it longer or points it, so that
                    // neither can leave the other behind.
                    if tool == Tool::Stretch
                        && self.studio.is_tucked(handle)
                        && let (Some(first), Some((at, _))) =
                            (self.studio.solid_limb(handle), self.touch())
                        && self
                            .studio
                            .solid_stretch_press(first, handle, &self.camera, at)
                    {
                        self.select(Some(handle));
                        self.touched.clone_from(&self.selected);
                        self.grabbed_at = self.cursor;
                        return Some(Drag::Part);
                    }
                    let swings = self.tool == Tool::Pose
                        && self.marker_under_cursor().is_none()
                        && self.studio.grab_to_swing(&self.camera, ray);
                    if !swings {
                        self.studio.grab(handle, &self.camera, ray, tool);
                    }
                } else if self.tool == Tool::Pose && self.studio.face_press(&self.camera, ray) {
                    self.select(None);
                    self.grabbed_at = self.cursor;
                    return Some(Drag::Face);
                } else if self.tool == Tool::Grow && !self.was_making {
                    return self.is_on_skin().then_some(Drag::Bare);
                } else if !self.was_making || !self.studio.grab_flesh(&self.camera, ray) {
                    return None;
                }
                self.select(handle);
                self.touched.clone_from(&self.selected);
                self.hovered = handle;
                self.grabbed_at = self.cursor;
                Some(Drag::Joint)
            }
            Tool::Muscle if self.makes() => {
                self.was_making = true;
                self.grabbed_at = self.cursor;
                if let Some((at, reach)) = self.touch()
                    && let Some(hold) = self.muscle_hold(at, reach)
                {
                    return self.take_muscle(hold, at, reach);
                }
                if !self.is_on_skin() {
                    return Some(Drag::Box);
                }
                if self.studio.lay_press(&self.camera, self.place(self.cursor)) {
                    return Some(Drag::Muscles);
                }
                if self.studio.press_muscle(&self.camera, ray) {
                    self.select(self.studio.muscle_end());
                    return Some(Drag::Muscle);
                }
                self.say(
                    "Swell only works on limbs with straight bones, like the ones you pull out \
                     with Grow. Try Single.",
                );
                Some(Drag::Done)
            }
            Tool::Muscle => {
                self.was_making = false;
                self.grabbed_at = self.cursor;
                let (at, reach) = self.touch()?;
                self.muscles_before = self.studio.muscles().to_vec();
                let mut hold = self.muscle_hold(at, reach);
                if hold.is_none()
                    && let Some(name) = self.studio.hinted_muscle(&self.camera, at, reach)
                    && self.studio.pick_by_dot(&name, &self.camera, at, reach)
                {
                    hold = self.muscle_hold(at, reach);
                }
                if let Some(hold) = hold {
                    return self.take_muscle(hold, at, reach);
                }
                self.find_bulge_hint();
                if let Some(end) = self.limb_bulge_near(at, reach)
                    && self.studio.bulge_press(end, &self.camera, at)
                {
                    self.select(Some(end));
                    return Some(Drag::Muscle);
                }
                if self.studio.muscles_press(&self.camera, at) {
                    self.select(None);
                    return Some(Drag::Muscles);
                }
                // A miss beside a selected muscle must not swell the limb.
                if !self.studio.muscles().is_empty() {
                    return self.is_on_skin().then_some(Drag::Bare);
                }
                if self.studio.has_muscle_under(eye, ray)
                    && self.studio.press_muscle(&self.camera, ray)
                {
                    self.select(self.studio.muscle_end());
                    return Some(Drag::Muscle);
                }
                self.is_on_skin().then_some(Drag::Bare)
            }
            Tool::Shape => {
                self.studio.seen().raycast(eye, ray)?;
                let chosen = self.selected.as_ref();
                let chosen = chosen.and_then(|joint| self.studio.handle_named(joint));
                if self.studio.press_shape(&self.camera, ray, chosen) {
                    return Some(Drag::Shape);
                }
                if self.studio.shapes_spot() {
                    self.say("The skin here can't be pulled like this. Try All around, or Sculpt.");
                }
                Some(Drag::Done)
            }
            Tool::Fan if self.studio.feature() == Some(Feature::Mouth) => {
                // Beside the creature it turns the view.
                self.studio.seen().raycast(eye, ray)?;
                self.grabbed_at = self.cursor;
                if !self.studio.jaw_press(&self.camera, ray) {
                    self.say("A mouth goes on the end of a limb that is thick enough for one.");
                    return Some(Drag::Done);
                }
                Some(Drag::Jaw)
            }
            Tool::Fan if self.studio.feature() == Some(Feature::Eye) => {
                self.grabbed_at = self.cursor;
                let has_hold = self.studio.eye_press(&self.camera, ray);
                has_hold.then_some(Drag::Eye)
            }
            Tool::Fan if let Some(nose) = self.studio.nose_under(eye, ray) => {
                self.studio.grab(nose, &self.camera, ray, Tool::Stretch);
                self.grabbed_at = self.cursor;
                Some(Drag::Joint)
            }
            Tool::Fan if self.studio.lacks_file() => {
                self.studio.seen().raycast(eye, ray)?;
                self.say("This arm is only a sample. Start a new creature for that piece.");
                Some(Drag::Done)
            }
            Tool::Fan => {
                let (at, _) = self.touch()?;
                self.grabbed_at = self.cursor;
                self.studio.fan_press(&self.camera, at).then_some(Drag::Fan)
            }
            Tool::Web => {
                let (at, reach) = self.touch()?;
                self.grabbed_at = self.cursor;
                if self.makes() {
                    return self
                        .studio
                        .line_press(&self.camera, at)
                        .then_some(Drag::Line);
                }
                if self.studio.line_grab(&self.camera, at, reach) {
                    return Some(Drag::Line);
                }
                if self.studio.web_press(&self.camera, ray) {
                    return Some(Drag::Web);
                }
                self.is_on_skin().then_some(Drag::Bare)
            }
            Tool::Skin if self.paints() => {
                let wipes = self.digs();
                if self.studio.hide_press(&self.camera, ray, wipes) {
                    return Some(Drag::Sculpt);
                }
                self.studio.seen().raycast(eye, ray)?;
                self.say(match self.studio.is_mask_locked() {
                    true => LOCKED,
                    false => "Plates, eyes and teeth wear no scales.",
                });
                Some(Drag::Done)
            }
            Tool::Skin => {
                self.studio.seen().raycast(eye, ray)?;
                self.studio.dress_press(eye, ray);
                self.changed = true;
                Some(Drag::Done)
            }
            Tool::Fat if self.studio.stuffs() => {
                self.stop_playing();
                self.changed = true;
                self.studio
                    .sac_press(&self.camera, ray)
                    .then_some(Drag::Sac)
            }
            Tool::Fat => self
                .studio
                .press_fat(&self.camera, ray)
                .then_some(Drag::Fat),
            Tool::Plate => {
                let at = self.place(self.cursor);
                if self.makes() {
                    let has_hold = self.studio.plate_draw(&self.camera, at);
                    self.changed |= has_hold;
                    return has_hold.then_some(Drag::Plate);
                }
                let reach = self.reach();
                if self.studio.corner_press(&self.camera, at, reach) {
                    self.grip = self.studio.grip_in_hand();
                    return Some(Drag::Part);
                }
                self.changed = true;
                if self.studio.plate_press(&self.camera, at) {
                    return Some(Drag::Plate);
                }
                self.is_on_skin().then_some(Drag::Bare)
            }
            Tool::String => {
                let (at, reach) = self.touch()?;
                let has_hold = match self.makes() {
                    true => self.studio.string_pull(&self.camera, at, reach),
                    false => self.studio.string_press(&self.camera, at, reach),
                };
                has_hold.then_some(Drag::String)
            }
            Tool::Scar => {
                let is_fresh = self.digs();
                if self.studio.wound_press(&self.camera, ray, is_fresh) {
                    return Some(Drag::Sculpt);
                }
                // A plate, which takes gouges.
                self.studio.press(eye, ray).then_some(Drag::Paint)
            }
            Tool::Vein if self.has_command() => self
                .studio
                .vein_press(&self.camera, ray)
                .then_some(Drag::Sculpt),
            Tool::Sculpt | Tool::Vein if self.picks_strokes => {
                self.changed = true;
                self.grabbed_at = self.cursor;
                // The one in hand can be dragged from where another one is closer.
                self.is_repeat = self.studio.stroke_press(&self.camera, ray);
                if !self.is_repeat {
                    let has_hold = self.studio.pick_stroke(&self.camera, ray);
                    if !has_hold && self.tool == Tool::Vein {
                        self.studio.flesh().raycast(eye, ray)?;
                        return Some(Drag::VeinLimb);
                    }
                    if !has_hold {
                        return None;
                    }
                    self.studio.stroke_press(&self.camera, ray);
                }
                Some(Drag::Stroke)
            }
            Tool::Sculpt if self.trims() => {
                self.grabbed_at = self.cursor;
                Some(Drag::Trim)
            }
            Tool::Sculpt => {
                let [smooths, digs] = [self.modifiers.shift_key(), self.digs()];
                self.pressed = self.firmness();
                self.studio.set_press(self.pressed);
                if self.studio.sculpt_press(&self.camera, ray, smooths, digs) {
                    return Some(Drag::Sculpt);
                }
                // The flesh is there, so what is in the way is bone.
                self.studio.seen().raycast(eye, ray)?;
                self.say("Plates are too hard to fold, and eyes and teeth take no clay.");
                Some(Drag::Done)
            }
            Tool::Vein => None,
            Tool::Mask => {
                let wipes = self.digs();
                if self.studio.mask_press(&self.camera, ray, wipes) {
                    return Some(Drag::Sculpt);
                }
                self.studio.seen().raycast(eye, ray)?;
                self.say(if self.studio.is_mask_inside() {
                    "This one is inside. Turn Cut open on in the Sculpt tool to dig down to it."
                } else if self.studio.is_mask_locked() {
                    LOCKED
                } else {
                    "Eyes and teeth take no paint."
                });
                Some(Drag::Done)
            }
            Tool::Hair => {
                let (at, reach) = self.touch()?;
                self.grabbed_at = self.cursor;
                if self.styles_hair() {
                    let is_down = self.studio.style_press(&self.camera, at);
                    return is_down.then_some(Drag::Lock);
                }
                if self.combs() {
                    let is_down = self.studio.comb_press(&self.camera, at);
                    return is_down.then_some(Drag::Lock);
                }
                if self.paints_hair() {
                    let takes_off = self.digs();
                    let is_down = self.studio.hair_press(&self.camera, at, takes_off);
                    return is_down.then_some(Drag::Lock);
                }
                if self.studio.lock_press(&self.camera, at, reach) {
                    return Some(Drag::Lock);
                }
                // One that sticks out past the body can be picked too.
                if self.studio.lock_near(&self.camera, at, reach).is_some() {
                    return Some(Drag::Lock);
                }
                self.studio.seen().raycast(eye, ray)?;
                self.say("Hair does not grow on eyes and teeth.");
                Some(Drag::Done)
            }
            Tool::Duplicate => {
                let limb = self.limb_to_duplicate().first().copied()?;
                self.studio.set_finished(Some(limb));
                self.changed = true;
                Some(Drag::Done)
            }
            Tool::Fuse => {
                let meeting = self.meeting_under_cursor()?;
                if !self.studio.toggle_fuse(&meeting) {
                    self.say("These two are fused in another creature.");
                }
                self.changed = true;
                Some(Drag::Done)
            }
            Tool::Cut => {
                let target = if let Some(name) = self.string_under_cursor().and_then(|s| s.name) {
                    Target::String(name)
                } else if let Some((lock, along)) = self.lock_under_cursor() {
                    Target::Lock(lock, along)
                } else if self.scar_under_cursor().is_some() {
                    Target::Scar
                } else if let Some(eye) = self.studio.eye_under(eye, ray) {
                    Target::Eye(eye)
                } else if self.marker_under_cursor().is_none()
                    && let Some(plate) = self.plate_under_cursor()
                {
                    Target::Plate(plate)
                } else if let Some(strap) = self.strap_under_cursor() {
                    Target::Strap(strap)
                } else if let Some(web) = self.web_under_cursor() {
                    Target::Web(web)
                } else {
                    Target::Joint(self.joint_under_cursor()?)
                };
                self.remove(target);
                Some(Drag::Done)
            }
        }
    }

    /// Takes something off the creature.
    fn remove(&mut self, target: Target) {
        let (removed, why_not) = match target {
            Target::String(name) => (
                self.studio.string_delete(&name),
                "This string comes from another creature.",
            ),
            Target::Scar => {
                let ray = self.ray(self.cursor);
                (self.studio.erase(self.camera.eye(), ray), "")
            }
            Target::Lock(lock, along) => {
                self.studio.lock_cut(lock, along);
                (true, "")
            }
            Target::Sac => (
                self.studio.delete_sac(),
                "This comes from another creature.",
            ),
            Target::Tug => (
                self.studio.delete_tug(),
                "This comes from another creature.",
            ),
            Target::Eye(name) => (
                self.studio.eye_delete(&name),
                "This eye comes from another creature.",
            ),
            Target::Mouth => (
                self.studio.mouth_delete(),
                "This mouth comes from another creature.",
            ),
            Target::Plate(name) => (
                self.studio.plate_delete(&name),
                "This plate comes from another creature.",
            ),
            Target::Strap(name) => (
                self.studio.strap_delete(&name),
                "This muscle comes from another creature.",
            ),
            Target::Web(name) => (
                self.studio.web_delete(&name),
                "This skin comes from another creature.",
            ),
            Target::Joint(handle) => (
                self.studio.delete(handle),
                "This part has to stay. The body starts there, or it comes from another \
                 creature.",
            ),
            Target::Limb(first) => (
                self.studio.delete_from(first),
                "This limb comes from another creature.",
            ),
            Target::Corner(index) => (
                self.studio.remove_corner(index),
                "It needs at least this many corners.",
            ),
            Target::Hole(hole) => (self.studio.close_hole(hole), ""),
        };
        if !removed && !why_not.is_empty() {
            self.say(why_not);
        }
        self.doomed.clear();
        self.hovered = None;
        self.changed = true;
    }

    /// What the Delete key takes off, whatever tool is in hand: what the pointer is on,
    /// or else what was picked last. Bare skin is no reason to lose a limb.
    fn target_of_delete(&self) -> Option<Target> {
        if self.tool == Tool::Pose && self.studio.picked_tug().is_some() {
            return Some(Target::Tug);
        }
        if self.tool == Tool::Fat && self.studio.stuffs() && self.studio.picked_sac().is_some() {
            return Some(Target::Sac);
        }
        let shows_joints = self.tool.markers() != Markers::None;
        if !self.is_over_panel() {
            if let Some((at, reach)) = self.touch()
                && matches!(self.tool, Tool::Select | Tool::Plate)
                && let Some(Grip::Corner(index)) = self.studio.corner_near(&self.camera, at, reach)
            {
                return Some(Target::Corner(index));
            }
            if let Some((at, _)) = self.touch()
                && self.tool == Tool::Select
                && let Some(hole) = self.studio.hole_near(&self.camera, at)
            {
                return Some(Target::Hole(hole));
            }
            if shows_joints && let Some(handle) = self.marker_under_cursor() {
                return Some(Target::Joint(handle));
            }
            if matches!(self.tool, Tool::String | Tool::Cut)
                && let Some((at, reach)) = self.touch()
                && let Some(string) = self.studio.string_near(&self.camera, at, 0.6 * reach)
                && let Some(name) = string.name
            {
                return Some(Target::String(name));
            }
            // All of it, where Cut only takes the end.
            if let Some((at, reach)) = self.touch()
                && let Some((lock, _)) = self.studio.lock_near(&self.camera, at, reach)
            {
                return Some(Target::Lock(lock, 0.0));
            }
            let ray = self.ray(self.cursor);
            if !self.studio.scar_at(self.camera.eye(), ray).is_empty() {
                return Some(Target::Scar);
            }
            if let Some(eye) = self.studio.eye_under(self.camera.eye(), ray) {
                return Some(Target::Eye(eye));
            }
            if let Some(plate) = self.plate_under_cursor() {
                return Some(Target::Plate(plate));
            }
            if let Some(strap) = self.studio.strap_under(self.camera.eye(), ray) {
                return Some(Target::Strap(strap));
            }
            if let Some(limb) = self.limb_in_hand().filter(|_| self.is_whole)
                && let Some(handle) = self.studio.handle_under(self.camera.eye(), ray, false)
                && self.studio.whole_limb(handle) == Some(limb)
            {
                return Some(Target::Limb(limb));
            }
            if let Some(web) = self.web_under_cursor() {
                return Some(Target::Web(web));
            }
        }
        if let Some(limb) = self.limb_in_hand().filter(|_| self.is_whole) {
            return Some(Target::Limb(limb));
        }
        match self.tool {
            Tool::Plate | Tool::String => self.studio.picked().cloned().map(Target::Plate),
            Tool::Select if self.studio.picked().is_some() => {
                self.studio.picked().cloned().map(Target::Plate)
            }
            Tool::Select | Tool::Muscle if let Some(strap) = self.studio.picked_strap_name() => {
                Some(Target::Strap(strap))
            }
            Tool::Select if self.tuned == Some(Tunes::Mouth) => Some(Target::Mouth),
            Tool::Select | Tool::Web if self.tuned == Some(Tunes::Web) => {
                self.studio.picked_web_name().map(Target::Web)
            }
            Tool::Select if self.tuned == Some(Tunes::Eye) => {
                let eye = self.studio.tuned_eye()?;
                Some(Target::Eye(eye.name.clone()))
            }
            _ => self.selected().map(Target::Joint),
        }
    }

    fn delete(&mut self) {
        if let Some(timeline) = self.timeline() {
            // Nobody means to cut off a limb there.
            return self.delete_key(timeline.frame.round() as u32);
        }
        self.stop_playing();
        if self.picks_strokes {
            if !self.studio.stroke_delete() {
                self.say("Click a stroke first, then delete it.");
            }
            self.stroke_under = None;
            self.changed = true;
            return;
        }
        if self.tool == Tool::Hair && self.studio.lock_delete() {
            self.changed = true;
            return;
        }
        if self.tool == Tool::Select && !self.studio.group().is_empty() {
            if !self.studio.delete_group() {
                self.say(
                    "Some of it has to stay. The body starts there, or it comes from another \
                     creature.",
                );
            }
            self.changed = true;
            return;
        }
        if matches!(self.tool, Tool::Select | Tool::Muscle) && self.studio.muscles().len() > 1 {
            if !self.studio.delete_muscles() {
                self.say("Some of these muscles come from another creature.");
            }
            self.changed = true;
            return;
        }
        match self.target_of_delete() {
            None => self.say(
                "Point at a joint, plate, eye, muscle, string, scar or lock of hair to delete it.",
            ),
            // The limb closes up. Cut takes off all that is beyond too.
            Some(Target::Joint(handle)) => {
                if self.studio.dissolve(handle) {
                    self.hovered = None;
                    self.changed = true;
                } else {
                    self.say(
                        "This joint has to stay. The body starts there, or it comes from another \
                         creature.",
                    );
                }
            }
            Some(target) => self.remove(target),
        }
    }

    /// Selects what a click on bare flesh means, or nothing beside the creature.
    fn pick_flesh(&mut self) {
        self.changed = true;
        let before = self.tuned;
        self.studio.deselect();
        self.select(None);
        let (eye, ray) = (self.camera.eye(), self.ray(self.cursor));
        if self.studio.web_under(eye, ray).is_some() {
            // The whole hand or fin first, and with another click this skin alone.
            let is_again = matches!(before, Some(Tunes::Fan | Tunes::Web));
            if !is_again && self.studio.pick_fan(eye, ray) {
                self.tuned = Some(Tunes::Fan);
            } else if self.studio.pick_web(eye, ray) {
                self.tuned = Some(Tunes::Web);
            }
        } else if self.studio.pick_mouth(eye, ray) {
            self.tuned = Some(Tunes::Mouth);
        } else {
            self.select(self.studio.handle_under(eye, ray, false));
            self.is_whole = true;
        }
    }

    /// Selects the web under a click of the Web tool. The line stays only for one that hits it.
    fn pick_line_or_web(&mut self) {
        if self.is_on_line() {
            return;
        }
        self.changed = true;
        self.studio.drop_line();
        self.studio.deselect();
        self.select(None);
        let (eye, ray) = (self.camera.eye(), self.ray(self.cursor));
        if self.studio.pick_web(eye, ray) {
            self.tuned = Some(Tunes::Web);
        }
    }

    /// The first joint of the limb that is selected as a whole, and not only one joint.
    fn limb_in_hand(&self) -> Option<JointId> {
        let joint = self.selected().filter(|_| self.tool == Tool::Select)?;
        let first = self.studio.whole_limb(joint)?;
        (self.is_whole
            || self.studio.is_tucked(joint)
            || first == self.studio.handles()[joint].joint)
            .then_some(first)
    }

    /// Selects the muscle under a click on a joint, or else the joint.
    fn pick_muscle(&mut self) {
        let ray = self.ray(self.cursor);
        let under = self.studio.strap_under(self.camera.eye(), ray);
        self.select(None);
        match under {
            Some(name) => self.studio.pick_muscles(&name),
            None => {
                self.studio.deselect();
                self.select(self.marker_under_cursor());
            }
        }
    }

    /// Whether a drag makes something new, and not only picks up and changes what is there.
    fn makes(&self) -> bool {
        self.modifiers.control_key() || self.modifiers.super_key()
    }

    /// Whether what is in hand jumps to whatever is under the pointer. The key that makes
    /// things does that when it goes down during a drag.
    fn leaps(&mut self) -> bool {
        self.was_making &= self.makes();
        self.makes() && !self.was_making
    }

    /// Whether what is in hand should stay where it is.
    fn is_still(&self) -> bool {
        !self.is_dragged || self.cursor == self.grabbed_at
    }

    /// Selects one part alone, or nothing.
    fn pick_part(&mut self, part: Option<Part>) {
        self.studio.deselect();
        self.select(None);
        match part {
            Some(Part::Plate(name)) => self.studio.pick_plate(name),
            Some(Part::Joint(name)) => {
                self.selected = Some(name.to_string());
                self.is_whole = false;
            }
            Some(Part::Limb(name)) => {
                self.select(self.studio.limb_handle(&name));
                self.is_whole = true;
            }
            None => {}
        }
        self.changed = true;
    }

    /// Makes the limb under the cursor like the one that is done. Returns false if there is
    /// none, or with another tool in hand.
    fn press_duplicate(&mut self) -> bool {
        let limbs = self.limb_to_duplicate();
        if limbs.is_empty() {
            let at = self.place(self.cursor);
            let is_on_limb =
                self.tool == Tool::Duplicate && self.studio.limb_under(&self.camera, at).is_some();
            if is_on_limb {
                self.say(match self.studio.finished() {
                    None => "Click the limb that is done first, without Shift.",
                    Some(_) => "This is the limb that is done. Shift-click another one.",
                });
            }
            return is_on_limb;
        }
        self.duplicate(&limbs);
        true
    }

    /// Adds what is under the cursor to what is selected, or takes it out. Returns false
    /// if nothing is there, or with another tool in hand.
    fn add_part(&mut self) -> bool {
        if matches!(self.tool, Tool::Select | Tool::Muscle)
            && (self.tool == Tool::Muscle || self.plate_under_cursor().is_none())
            && self.marker_under_cursor().is_none()
        {
            let ray = self.ray(self.cursor);
            if let Some(name) = self.studio.strap_under(self.camera.eye(), ray) {
                self.stop_playing();
                self.select(None);
                self.studio.toggle_muscles(&name);
                self.changed = true;
                return true;
            }
        }
        if self.tool != Tool::Select {
            return false;
        }
        let Some((at, reach)) = self.touch() else {
            return false;
        };
        let marked = Some(reach);
        let part = self.studio.part_at(&self.camera, at, marked);
        let Some(part) = part.or_else(|| self.studio.whole_limb_at(&self.camera, at)) else {
            return false;
        };
        self.stop_playing();
        let whole = self.limb_in_hand().filter(|_| self.is_whole);
        let last = match (self.studio.picked(), whole, &self.selected) {
            (Some(plate), ..) => Some(Part::Plate(plate.clone())),
            (None, Some(limb), _) => Some(Part::Limb(self.studio.armature().name(limb).into())),
            (None, None, Some(joint)) => Some(Part::Joint(joint.as_str().into())),
            (None, None, None) => None,
        };
        let alone = self.studio.toggle_part(part, last);
        self.settle_group(alone);
        true
    }

    fn select_box(&mut self) {
        let corners = [self.grabbed_at, self.cursor].map(|at| self.place(at));
        if self.tool == Tool::Muscle {
            self.studio.box_muscles(&self.camera, corners);
            self.select(None);
            self.changed = true;
            return;
        }
        let alone = self
            .studio
            .select_box(&self.camera, corners, self.show_bones);
        self.settle_group(alone);
    }

    /// Lets go of what was selected alone, now that there may be several.
    fn settle_group(&mut self, alone: Option<Part>) {
        if self.studio.group().is_empty() {
            self.pick_part(alone);
        } else {
            self.studio.deselect_alone();
            self.select(None);
        }
        self.changed = true;
    }

    /// Whether the limb beyond a joint comes along. A key switches that around.
    fn follow(&self) -> Follow {
        let is_switched = self.modifiers.control_key() || self.modifiers.super_key();
        if self.limb_follows != is_switched {
            Follow::Limb
        } else {
            Follow::Nothing
        }
    }

    /// Brings all selected parts along with the cursor.
    fn pull_row(&mut self) {
        if self.is_still() {
            return;
        }
        if let Some((at, _)) = self.touch() {
            self.studio.row_drag(&self.camera, at);
            self.changed = true;
        }
    }

    fn pull_group(&mut self) {
        if self.is_still() {
            return;
        }
        if let Some((at, _)) = self.touch() {
            self.studio.group_drag(&self.camera, at, self.follow());
            self.changed = true;
        }
    }

    /// Brings what the select tool holds to the cursor.
    fn pull_part(&mut self) {
        if self.is_still() {
            return;
        }
        if let Some((at, _)) = self.touch() {
            if !self.studio.segment_drag(at)
                && !self.studio.joint_grip_drag(at, self.follow())
                && !self.studio.limb_drag(&self.camera, at)
            {
                self.studio.select_drag(&self.camera, at);
            }
            self.changed = true;
        }
    }

    /// Brings the mark on a joint's limits to the cursor.
    fn pull_limit(&mut self) {
        if self.cursor == self.grabbed_at {
            return;
        }
        if let Some((at, _)) = self.touch() {
            if !self.studio.turn_drag(&self.camera, at) {
                self.say(TURNING_STAYS);
            }
            self.changed = true;
        }
    }

    /// Whether a drag has already brought everything to where the hand still is. Otherwise a
    /// hand that holds still would have the whole creature worked out again for every image.
    fn rests(&mut self) -> bool {
        let hand = (self.cursor, self.modifiers, self.camera);
        let steps = match self.rested {
            Some((at, held, from, steps)) if (at, held, from) == hand => steps + 1,
            _ => 0,
        };
        self.rested = Some((hand.0, hand.1, hand.2, steps));
        steps >= SETTLING
    }

    /// Brings the joint in hand to the cursor.
    fn pull(&mut self) {
        if self.is_still() {
            return;
        }
        // The key that makes a limb is still down.
        let follow = match self.was_making {
            true if self.limb_follows => Follow::Limb,
            true => Follow::Nothing,
            false => self.follow(),
        };
        let ray = self.ray(self.cursor);
        self.studio.pull(self.camera.eye(), ray, follow);
        self.hovered = self.studio.held();
        self.changed = true;
    }

    /// Brings the lump that is being moved to the cursor, if there is one.
    fn pull_lump(&mut self) {
        if self.studio.is_moving_lump() && self.cursor != self.grabbed_at {
            let ray = self.ray(self.cursor);
            self.studio.sculpt_drag(self.camera.eye(), ray);
            self.grabbed_at = self.cursor;
            self.changed = true;
        }
    }

    fn pull_stroke(&mut self) {
        if self.is_dragged && self.cursor != self.grabbed_at {
            let ray = self.ray(self.cursor);
            self.studio.stroke_drag(&self.camera, ray);
            self.grabbed_at = self.cursor;
            self.changed = true;
        }
    }

    fn pull_muscle(&mut self) {
        if self.is_still() {
            return;
        }
        if self.studio.is_sliding_bulge() {
            self.studio.bulge_drag(self.place(self.cursor));
            self.changed = true;
            return;
        }
        let ray = self.ray(self.cursor);
        self.studio.pull_muscle(self.camera.eye(), ray);
        self.changed = true;
    }

    fn pull_strap(&mut self) {
        if self.is_still() {
            return;
        }
        if let Some((at, _)) = self.touch() {
            let leaps = self.leaps();
            self.studio.strap_drag(&self.camera, at, leaps);
            self.changed = true;
        }
    }

    fn pull_muscles(&mut self) {
        if self.is_still() {
            return;
        }
        if let Some((at, _)) = self.touch() {
            let leaps = self.leaps();
            self.studio.muscles_drag(&self.camera, at, leaps);
            self.changed = true;
        }
    }

    fn tune_sac(&mut self, tune: impl FnOnce(&mut Sac)) {
        self.stop_playing();
        let Some(mut sac) = self.studio.picked_sac().cloned() else {
            return;
        };
        tune(&mut sac);
        if !self.studio.set_sac(sac) {
            self.say("Something else in the creature's file sets this.");
        }
        self.tuning = Some(Tuning::Joint);
    }

    fn pull_sac(&mut self) {
        if !self.is_dragged {
            return;
        }
        let ray = self.ray(self.cursor);
        if !self.studio.sac_drag(self.camera.eye(), ray) {
            self.say("Something else in the creature's file sets where this is.");
        }
        self.changed = true;
    }

    fn pull_fat(&mut self) {
        if !self.is_dragged {
            return;
        }
        let ray = self.ray(self.cursor);
        let has_changed = self.studio.pull_fat(self.camera.eye(), ray);
        self.check_fat(has_changed);
        self.changed = true;
    }

    fn pull_shape(&mut self) {
        if !self.is_dragged {
            return;
        }
        let ray = self.ray(self.cursor);
        if !self.studio.pull_shape(self.camera.eye(), ray) {
            self.say("Something else in the creature's file sets the shape here.");
        }
        self.changed = true;
    }

    fn pull_eye(&mut self) {
        if !self.is_still() {
            let ray = self.ray(self.cursor);
            self.studio.eye_drag(self.camera.eye(), ray);
            self.changed = true;
        }
    }

    fn pull_face(&mut self) {
        if !self.is_still() {
            let ray = self.ray(self.cursor);
            self.studio.face_drag(self.camera.eye(), ray);
            self.changed = true;
        }
    }

    fn pull_tug(&mut self) {
        if !self.is_still() {
            let ray = self.ray(self.cursor);
            self.studio.tug_drag(self.camera.eye(), ray);
            self.changed = true;
        }
    }

    fn is_on_line(&self) -> bool {
        self.touch().is_some_and(|(at, reach)| {
            let near = self.studio.line_near(&self.camera, at, reach);
            near.is_some()
        })
    }

    /// Brings the web that comes out of a line to the pointer.
    fn pull_line(&mut self) {
        if self.is_still() || self.studio.is_drawing_line() {
            return;
        }
        self.studio
            .web_line_drag(&self.camera, self.place(self.cursor));
        self.changed = true;
    }

    fn pull_web(&mut self) {
        if !self.is_still() {
            let ray = self.ray(self.cursor);
            self.studio.web_drag(self.camera.eye(), ray);
            self.changed = true;
        }
    }

    fn pull_jaw(&mut self) {
        if !self.is_still() {
            let ray = self.ray(self.cursor);
            self.studio.jaw_drag(self.camera.eye(), ray);
            self.changed = true;
        }
    }

    fn pull_fan(&mut self) {
        if self.is_still() {
            return;
        }
        if let Some((at, _)) = self.touch() {
            self.studio.fan_drag(&self.camera, at);
            self.changed = true;
        }
    }

    fn check_fat(&mut self, has_changed: bool) {
        if !has_changed {
            self.say("Something else in the creature's file sets how plump this is.");
        }
    }

    pub fn moved(&mut self, to: Point) {
        self.hear_move(to);
        if self.has_knob() {
            return self.turn_knob(to);
        }
        let mut from = std::mem::replace(&mut self.cursor, to);
        if self.aim.is_some() {
            return self.pull_light();
        }
        let Some((_, drag)) = self.drag else {
            return;
        };
        if !self.is_dragged {
            let shake = SHAKE * self.sheet.scale;
            let away = (to.x - self.pressed_at.x).hypot(to.y - self.pressed_at.y);
            self.is_dragged = away > shake;
            // Brushes work at once. The rest may still be a click.
            if !matches!(drag, Drag::Paint | Drag::Sculpt) {
                if !self.is_dragged {
                    return;
                }
                from = self.pressed_at;
            }
        }
        let height = f64::from(self.sheet.size[1]);
        let (dx, dy) = (to.x - from.x, to.y - from.y);
        let turn = [(dx / height) as f32, (dy / height) as f32];
        match drag {
            Drag::Orbit => {
                // All the way from the press, so that going back undoes it exactly.
                let by = [to.x - self.pressed_at.x, to.y - self.pressed_at.y];
                let scale = self.sheet.scale;
                self.steer(by.map(|way| (way / scale) as f32));
            }
            Drag::Pan => self.camera.pan(turn[0], turn[1]),
            Drag::Zoom => self.zoom(-ZOOM * turn[1]),
            // Drawing moves what is in hand, so a fast mouse costs nothing extra.
            Drag::Joint
            | Drag::Muscle
            | Drag::Strap
            | Drag::Muscles
            | Drag::Fat
            | Drag::Sac
            | Drag::VeinLimb
            | Drag::Shape
            | Drag::Fan
            | Drag::Eye
            | Drag::Jaw
            | Drag::Web
            | Drag::Face
            | Drag::Tug
            | Drag::Part
            | Drag::Limit
            | Drag::Group
            | Drag::Row
            | Drag::Box
            | Drag::Bare
            | Drag::Stroke
            | Drag::Trim
            | Drag::Done => {}
            Drag::Sculpt if self.studio.is_moving_lump() => {}
            Drag::Line if !self.studio.is_drawing_line() => {}
            Drag::Paint | Drag::Sculpt | Drag::Plate | Drag::String | Drag::Lock | Drag::Line => {
                if self.trail.is_empty() {
                    self.trail.push((from, self.pressed));
                }
                // One that has just left does not press like a mouse all of a sudden.
                if self.pen.is_some() {
                    self.pressed = self.firmness();
                }
                self.trail.push((to, self.pressed));
            }
        }
    }

    /// Takes the brush along all that the pointer did since the last time. It waits for the
    /// next image, because a mouse can move far more often than there are images, and none of
    /// its moves may hold those up.
    fn follow_trail(&mut self) {
        let trail = std::mem::take(&mut self.trail);
        let Some((_, drag)) = self.drag else {
            return;
        };
        let height = f64::from(self.sheet.size[1]);
        let mut spots = Vec::new();
        for ends in trail.windows(2) {
            let ((from, soft), (to, hard)) = (ends[0], ends[1]);
            let long = (to.x - from.x).hypot(to.y - from.y);
            if long == 0.0 {
                continue;
            }
            // A fast hand skips pixels. Fill in the path it took.
            let steps = (long / height * 250.0).ceil().max(1.0);
            let bend = Bend::new(self.heading, from, to);
            spots.extend((1..=steps as usize).map(|i| {
                let t = i as f64 / steps;
                (bend.at(t), soft + (hard - soft) * t as f32)
            }));
            self.heading = Some(bend.heading());
        }
        let Some((last, _)) = spots.last().copied() else {
            return;
        };
        match drag {
            Drag::Paint => {
                for (at, _) in spots {
                    self.studio.drag(self.camera.eye(), self.ray(at));
                }
            }
            Drag::Sculpt => {
                let rays = spots.into_iter().map(|(at, press)| (self.ray(at), press));
                let rays: Vec<_> = rays.collect();
                self.studio.sculpt_along(self.camera.eye(), &rays);
            }
            Drag::String => {
                for (at, _) in spots {
                    // Only a new string needs all of the path.
                    if self.studio.is_pulling_string() || at == last {
                        let place = self.place(at);
                        self.studio.string_drag(&self.camera, place);
                    }
                }
            }
            Drag::Lock => {
                for (at, _) in spots {
                    // Only a new one needs all of the path.
                    if self.studio.is_pulling_lock() || at == last {
                        let place = self.place(at);
                        self.studio.lock_drag(&self.camera, place);
                    }
                }
            }
            Drag::Line => {
                for (at, _) in spots {
                    let place = self.place(at);
                    self.studio.web_line_drag(&self.camera, place);
                }
            }
            Drag::Plate => {
                for (at, _) in spots {
                    // Only drawing needs all of the path. Pushing goes straight there.
                    if self.studio.is_drawing_plate() || at == last {
                        let place = self.place(at);
                        self.studio.plate_drag(&self.camera, place);
                    }
                }
            }
            _ => return,
        }
        self.changed = true;
    }

    pub fn button(&mut self, button: MouseButton, is_down: bool) {
        self.hear(|| Step::Button(button, is_down));
        self.rested = None;
        self.follow_trail();
        if let Some(aim) = &self.aim {
            if is_down && !aim.is_held {
                self.finish_aim();
            }
            return;
        }
        match (is_down, self.drag) {
            (true, None) if !self.is_over_panel() => {
                self.pressed_at = self.cursor;
                self.is_dragged = false;
                self.heading = None;
                // Whoever works on the creature is done typing.
                self.leave_field();
                let drag = match button {
                    MouseButton::Left if !self.holds.is_empty() => self.held_drag(),
                    MouseButton::Left
                        if self.modifiers.shift_key()
                            && (self.add_part() || self.press_duplicate()) =>
                    {
                        Drag::Done
                    }
                    // Beside the creature these turn and slide the view as ever.
                    MouseButton::Left
                        if (self.tool == Tool::Sculpt
                            || (self.tool == Tool::Scar || self.paints())
                                && self.modifiers.alt_key())
                            && (self.is_on_skin() || self.trims()) =>
                    {
                        self.press().unwrap_or(Drag::Orbit)
                    }
                    MouseButton::Left if self.paints_hair() && self.is_on_skin() => {
                        self.press().unwrap_or(Drag::Orbit)
                    }
                    MouseButton::Left if self.combs() && !self.modifiers.alt_key() => {
                        self.press().unwrap_or(match self.modifiers.shift_key() {
                            true => Drag::Pan,
                            false => Drag::Orbit,
                        })
                    }
                    _ if self.modifiers.shift_key() => Drag::Pan,
                    MouseButton::Left if self.modifiers.alt_key() => Drag::Orbit,
                    MouseButton::Left => {
                        let drag = self.press().or_else(|| self.press_edge());
                        drag.unwrap_or(Drag::Orbit)
                    }
                    MouseButton::Right => Drag::Orbit,
                    MouseButton::Middle => Drag::Pan,
                };
                if drag == Drag::Orbit {
                    self.start_turn();
                }
                if matches!(drag, Drag::Orbit | Drag::Pan | Drag::Zoom) {
                    self.gliding = None;
                    self.pointer = CursorIcon::Grabbing;
                    self.hovered = None;
                    self.doomed.clear();
                }
                self.drag = Some((button, drag));
            }
            (false, Some((held, _))) if held == button => self.let_go(),
            _ => {}
        }
    }

    /// What a drag does with the keys that are down. A pen has no wheel and no other buttons,
    /// so this has to do for all of the view.
    fn held_drag(&self) -> Drag {
        let has = |hold| self.holds.contains(&hold);
        match [has(Hold::Slide), has(Hold::Zoom)] {
            [true, true] => Drag::Orbit,
            [true, false] => Drag::Pan,
            [false, true] => Drag::Zoom,
            // Its own key turns the knob with or without a press.
            [false, false] => Drag::Done,
        }
    }

    /// Whether moving the pointer changes the brush. A stroke that has begun goes on.
    fn has_knob(&self) -> bool {
        let is_free = matches!(self.drag, None | Some((_, Drag::Done)));
        let has_brush = matches!(
            self.tool,
            Tool::Sculpt | Tool::Scar | Tool::Mask | Tool::Hair
        );
        self.holds.contains(&Hold::Tune) && is_free && has_brush
    }

    /// Sideways for the size of the brush, up and down for its strength.
    fn turn_knob(&mut self, to: Point) {
        let from = self.knob.replace(to).unwrap_or(to);
        let height = f64::from(self.sheet.size[1]);
        let [wider, stronger] = [to.x - from.x, from.y - to.y].map(|way| (way / height) as f32);
        if wider != 0.0 {
            self.resize((KNOB * wider).exp());
        }
        if stronger != 0.0 {
            self.strengthen(0.5 * KNOB * stronger);
        }
        self.redraw();
    }

    /// Presses on the edge of the creature if the cursor only just missed it. Nobody hits an
    /// outline to the pixel, and the view should not turn for that.
    fn press_edge(&mut self) -> Option<Drag> {
        if !matches!(self.tool, Tool::Shape | Tool::Pose | Tool::Fat) || self.is_on_skin() {
            return None;
        }
        let flesh = self.studio.seen();
        let (eye, ray) = (self.camera.eye(), self.ray(self.cursor));
        let near = flesh.closest_on_ray(eye, ray);
        let away = |p: Vec3| flesh.distance(p).value;
        let far = away(near);
        let step = (0.1 * far).max(1e-4);
        let out = Vec3::from_array(
            [Vec3::X, Vec3::Y, Vec3::Z]
                .map(|way| away(near + way * step) - away(near - way * step)),
        );
        let edge = near - out.normalize_or_zero() * far;
        let [from, to] = [near, edge].map(|p| self.camera.locate(p));
        let height = f64::from(self.sheet.size[1]);
        let [x, y] = [to[0] - from[0], from[1] - to[1]].map(|by| f64::from(by) * height);
        let (long, scale) = (x.hypot(y), self.sheet.scale);
        if long > BESIDE * scale {
            return None;
        }
        // A bit further in, or it would slip off again.
        let further = 1.0 + 2.0 * scale / long.max(0.1);
        self.aside = [x * further, y * further];
        let drag = if self.is_on_skin() {
            self.press()
        } else {
            None
        };
        if drag.is_none() {
            self.aside = [0.0; 2];
        }
        drag
    }

    fn is_on_skin(&self) -> bool {
        let ray = self.ray(self.cursor);
        let flesh = self.studio.seen();
        flesh.raycast(self.camera.eye(), ray).is_some()
    }

    /// Whether a drag gives hair its look.
    fn styles_hair(&self) -> bool {
        let is_held = self.modifiers.shift_key() && !self.has_command();
        self.tool == Tool::Hair && self.studio.styles_hair() && !is_held
    }

    /// Whether a drag combs hair, or goes over it with a brush as wide. Shift does that for as
    /// long as it is held.
    fn combs(&self) -> bool {
        let is_held = self.modifiers.shift_key() && !self.has_command();
        self.tool == Tool::Hair && (self.studio.combs() || self.studio.styles_hair() || is_held)
    }

    /// Whether a drag grows hair, or takes it off while Alt is held.
    fn paints_hair(&self) -> bool {
        self.tool == Tool::Hair && self.studio.paints_hair() && !self.combs()
    }

    /// Finishes the drag that is going on, if any.
    fn let_go(&mut self) {
        self.finish_drag();
        self.aside = [0.0; 2];
        if let Some(rename) = self.renamed.take() {
            self.act(rename);
        }
    }

    fn finish_drag(&mut self) {
        // Turning the view keeps what is selected. A click on nothing does not.
        if matches!(self.drag, Some((MouseButton::Left, Drag::Orbit))) && !self.is_dragged {
            if self.tool == Tool::Select {
                self.pick_flesh();
            } else if !self.is_on_skin() {
                self.pick_part(None);
            }
        }
        self.turn = None;
        match self.drag.take() {
            Some((_, Drag::Joint)) => {
                self.pull();
                // The end of a new limb is what to work on next.
                // After a pose it is the joint that bent, to set its tone.
                if let Some(held) = self.studio.most_bent().or(self.studio.held()) {
                    self.select(Some(held));
                } else if !self.is_dragged && self.selected.is_none() {
                    let ray = self.ray(self.cursor);
                    self.select(self.studio.handle_under(self.camera.eye(), ray, false));
                }
                self.studio.drop_joint()
            }
            Some((_, Drag::Sac)) => {
                self.pull_sac();
                self.studio.sac_release();
                self.changed = true;
            }
            Some((_, Drag::Fat)) => {
                self.pull_fat();
                self.studio.release_fat()
            }
            Some((_, Drag::Shape)) => {
                self.pull_shape();
                self.studio.release_shape()
            }
            Some((_, Drag::Eye)) => {
                self.pull_eye();
                self.studio.eye_release();
            }
            Some((_, Drag::Face)) => {
                self.pull_face();
                self.studio.face_release();
            }
            Some((_, Drag::Tug)) => {
                self.pull_tug();
                self.studio.tug_release();
            }
            Some((_, Drag::Web)) => {
                self.pull_web();
                self.studio.web_release();
                if self.is_dragged {
                    self.studio.deselect();
                    self.select(None);
                    self.tuned = Some(Tunes::Web);
                } else if self.tool == Tool::Web {
                    self.pick_line_or_web();
                } else {
                    self.pick_flesh();
                }
            }
            Some((_, Drag::Line)) => {
                self.pull_line();
                match self.studio.web_line_release() {
                    Webbed::Line => {
                        self.studio.deselect();
                        self.select(None);
                        self.say("Now drag the line, and the web comes out of it.");
                    }
                    Webbed::Web => {
                        self.studio.deselect();
                        self.select(None);
                        self.tuned = Some(Tunes::Web);
                    }
                    Webbed::TooShort if !self.is_dragged => self.pick_line_or_web(),
                    Webbed::TooShort if self.studio.has_line() => {
                        self.say("Drag the line farther to pull a web out of it.");
                    }
                    Webbed::TooShort => self.say("Draw a longer line on the skin."),
                    Webbed::Refused => {
                        self.say("There is no way to hang a web here. Try another line.");
                    }
                }
            }
            Some((_, Drag::Jaw)) => {
                self.pull_jaw();
                self.studio.jaw_release();
            }
            Some((_, Drag::Fan)) => {
                self.pull_fan();
                if !self.studio.fan_release() {
                    self.say("Drag it out of the body, and let go when it is big enough.");
                }
            }
            Some((_, Drag::Muscle)) => {
                self.pull_muscle();
                self.studio.release_muscle()
            }
            Some((_, Drag::Strap)) => {
                self.pull_strap();
                let strung = self.studio.strap_release();
                if strung == Strung::Fine && !self.is_dragged {
                    let before = std::mem::take(&mut self.muscles_before);
                    self.studio.click_muscle(&before);
                } else if strung == Strung::TooShort && !self.is_dragged {
                    self.pick_muscle();
                } else if strung == Strung::TooShort {
                    self.say("Drag it to another place on the body to string a muscle.");
                }
            }
            Some((_, Drag::Muscles)) => {
                self.pull_muscles();
                let laid = self.studio.muscles_release();
                if laid == Strung::TooShort && !self.is_dragged {
                    self.pick_muscle();
                } else if laid == Strung::TooShort {
                    self.say("Drag farther over the body to lay these muscles.");
                }
            }
            Some((_, Drag::Lock)) => {
                let pulled = self.studio.hair_click(&self.camera);
                if pulled == Pulled::Full {
                    self.say("That is all the hair a creature can have. Use fewer, thicker locks.");
                } else if self.studio.hair_way() != HairWay::Pull || self.modifiers.shift_key() {
                    // Only a click with a bare hand picks a lock.
                } else if !self.is_dragged {
                    if let Some((at, reach)) = self.touch() {
                        self.studio.pick_lock(&self.camera, at, reach);
                    }
                } else if pulled == Pulled::TooShort {
                    self.say("Drag farther to pull a lock of hair out of the skin.");
                }
                self.changed = true;
            }
            Some((_, Drag::Paint)) => self.studio.release(),
            Some((_, Drag::VeinLimb)) => {
                if !self.is_dragged {
                    let ray = self.ray(self.cursor);
                    self.studio.vein_limb_press(self.camera.eye(), ray);
                }
            }
            Some((_, Drag::Stroke)) => {
                self.pull_stroke();
                self.studio.stroke_release();
                if self.is_repeat && !self.is_dragged {
                    let ray = self.ray(self.cursor);
                    self.studio.pick_stroke(&self.camera, ray);
                }
                self.changed = true;
            }
            Some((_, Drag::Trim)) => {
                let ends = [self.grabbed_at, self.cursor].map(|at| self.ray(at));
                let is_cut = self.is_dragged
                    && self.studio.trim(&self.camera, ends, self.digs()) == Trimmed::Fine;
                if !is_cut {
                    self.say("Drag a line right across what you want to cut off.");
                }
                self.changed = true;
            }
            Some((_, Drag::Sculpt)) => {
                self.pull_lump();
                self.studio.sculpt_release();
                // The scales themselves show where the paint is.
                self.studio.show_masks(self.tool == Tool::Mask);
            }
            Some((_, Drag::Part)) => {
                self.pull_part();
                if !self.studio.segment_release()
                    && !self.studio.joint_grip_release()
                    && !self.studio.limb_release()
                {
                    self.studio.select_release();
                }
            }
            Some((_, Drag::Limit)) => {
                self.pull_limit();
                self.studio.turn_release();
            }
            Some((_, Drag::Group)) => {
                self.pull_group();
                if let Some(part) = self.studio.group_release() {
                    self.pick_part(Some(part));
                }
            }
            Some((_, Drag::Row)) => {
                self.pull_row();
                self.studio.row_release();
            }
            Some((_, Drag::Box)) => self.select_box(),
            Some((_, Drag::Bare)) if self.tool == Tool::Web => {
                if self.is_dragged {
                    let key = desk::command();
                    self.say(format!("Hold {key} to draw a line for a web here."));
                } else {
                    self.pick_line_or_web();
                }
            }
            Some((_, Drag::Bare)) if self.is_dragged => {
                let key = desk::command();
                self.say(match self.tool {
                    Tool::Grow => format!("Hold {key} and drag to pull a new limb out here."),
                    Tool::Plate if self.studio.draws_ribs() => {
                        format!("Hold {key} and draw to make a rib here.")
                    }
                    Tool::Plate => format!("Hold {key} and draw to make a plate here."),
                    _ => format!("Hold {key} and drag to make a muscle here."),
                });
            }
            Some((_, Drag::Bare)) if self.tool == Tool::Grow => {
                let ray = self.ray(self.cursor);
                let under = self.studio.handle_under(self.camera.eye(), ray, false);
                self.select(under);
            }
            Some((_, Drag::Bare)) if self.tool == Tool::Plate => {}
            Some((_, Drag::Bare)) => self.pick_muscle(),
            Some((_, Drag::Plate)) => self.studio.plate_release(),
            Some((_, Drag::String)) => self.tie_string(),
            _ => return,
        }
        self.changed = true;
    }

    /// Lets go of a string, and says why if it does not hold.
    fn tie_string(&mut self) {
        let Some((at, reach)) = self.touch() else {
            return;
        };
        match self.studio.string_release(&self.camera, at, reach) {
            Tied::Fine => {}
            Tied::Held => {
                self.say("Held at its fullest. Drag a plate where it belongs, then press Play.");
            }
            Tied::NeedsKey => {
                let key = desk::command();
                self.say(format!(
                    "Hold {key} and drag to pull a new string from here."
                ));
            }
            Tied::Unheard => self.say("Drag it across the plates that should move with it."),
            Tied::NoPlate => {
                self.say("Strings pull plates. Drop it on one, or draw one with Plate first.");
            }
            Tied::Tangled => {
                self.say("Those two are tied already, or would chase each other in circles.");
            }
        }
    }

    fn toggle_playing(&mut self) {
        if self.animate.is_on {
            self.toggle_move();
        } else if self.playing.is_some() {
            self.stop_playing();
        } else if self.studio.can_play() {
            self.message = None;
            self.studio.finish_expression();
            self.playing = Some(self.now());
        } else {
            self.say("Move a limb with Pose first, then watch it go.");
        }
    }

    fn stop_playing(&mut self) {
        if self.playing.take().is_some() || self.studio.is_on_stage() {
            self.studio.stop_playing();
            self.changed = true;
        }
    }

    fn undo(&mut self, redo: bool) {
        self.stop_playing();
        // The line is what was done last, though nothing on the creature.
        if !redo && self.studio.has_line() {
            return self.studio.drop_line();
        }
        self.studio.drop_line();
        if redo {
            self.studio.redo();
        } else {
            self.studio.undo();
        }
    }

    fn zoom(&mut self, amount: f32) {
        // A turn starts from where the camera was, and would undo it.
        if self.turn.is_none() {
            self.gliding = None;
            self.camera.zoom(amount);
        }
    }

    /// Scrolling brings the creature closer, or thickens what is in hand.
    fn scroll(&mut self, amount: f32) {
        if matches!(self.drag, Some((_, Drag::Joint))) && self.tool != Tool::Fan {
            self.studio.thicken(amount.exp());
            self.changed = true;
        } else if matches!(self.drag, Some((_, Drag::Eye))) {
            self.studio.eye_wheel(amount.exp());
            self.changed = true;
        } else if matches!(self.drag, Some((_, Drag::Tug))) {
            self.studio.tug_wheel(amount.exp());
            self.changed = true;
        } else if matches!(self.drag, Some((_, Drag::Line))) && self.studio.web_wheel(amount.exp())
        {
            self.changed = true;
        } else if matches!(self.drag, Some((_, Drag::Fan))) {
            self.studio.fan_wheel(amount);
            self.changed = true;
        } else {
            self.zoom(amount);
        }
    }

    /// Whether the key that shortcuts go with is down. On a Mac, Ctrl with the wheel zooms the
    /// whole screen.
    fn has_command(&self) -> bool {
        if self.travel.has_cmd {
            self.modifiers.super_key()
        } else {
            self.modifiers.control_key()
        }
    }

    /// Makes the brush wider or narrower, or with Shift stronger or weaker.
    fn tune_brush(&mut self, amount: f32) {
        if !self.modifiers.shift_key() {
            return self.resize(amount.exp());
        }
        self.strengthen(0.5 * amount);
    }

    /// Makes the brush this much stronger, or weaker below zero.
    fn strengthen(&mut self, by: f32) {
        if self.tool == Tool::Sculpt {
            let mut brushes = self.brushes();
            let deed = Deed::new(brushes.picked, brushes.strength() < 0.0);
            let strength = (brushes.strength().abs() + by).max(0.0);
            brushes.set_strength(deed.signed(strength));
            self.set_brushes(brushes);
        } else if self.paints() {
            let brush = self.studio.mask_brush();
            self.studio.set_mask_brush(MaskBrush {
                strength: brush.strength + by,
                ..brush
            });
        }
    }

    /// The brush in hand, or the one that the stroke in hand was made with.
    fn brushes(&self) -> Brushes {
        let brushes = self.studio.brushes();
        let look = self.studio.stroke_look();
        look.map_or(brushes, |(brush, width, strength)| {
            brushes.with(brush, width, strength)
        })
    }

    fn set_brushes(&mut self, brushes: Brushes) {
        if self.studio.has_stroke() {
            let (brush, width) = (brushes.picked, brushes.width());
            self.studio.stroke_tune(brush, width, brushes.strength());
            self.studio.stroke_release();
            self.changed = true;
        } else {
            self.studio.set_brushes(brushes);
        }
    }

    /// Makes what the tool works with bigger or smaller.
    fn resize(&mut self, factor: f32) {
        if matches!(self.drag, Some((_, Drag::Joint))) && self.tool != Tool::Fan {
            self.studio.thicken(factor);
        } else if matches!(self.drag, Some((_, Drag::Eye))) {
            self.studio.eye_wheel(factor);
        } else if matches!(self.drag, Some((_, Drag::Tug))) {
            self.studio.tug_wheel(factor);
        } else if matches!(self.drag, Some((_, Drag::Fan))) {
            self.studio.fan_wheel(factor - 1.0);
        } else if matches!(self.drag, Some((_, Drag::Line))) {
            self.studio.web_wheel(factor);
        } else if self.tool == Tool::Scar {
            self.studio.set_brush(self.studio.brush() * factor);
        } else if self.tool == Tool::Sculpt {
            let mut brushes = self.brushes();
            brushes.set_width(brushes.width() * factor);
            self.set_brushes(brushes);
        } else if self.paints() {
            let brush = self.studio.mask_brush();
            self.studio.set_mask_brush(MaskBrush {
                width: brush.width * factor,
                ..brush
            });
        } else if self.tool == Tool::Hair {
            self.studio.thicken_lock(factor);
            self.changed = true;
        } else if let Some(handle) = self.selected().filter(|_| self.sets_thickness()) {
            let thickness = self.studio.thickness(handle) * factor;
            self.studio.set_thickness(handle, thickness);
            self.studio.drop_joint();
        }
    }

    fn reset_view(&mut self) {
        // The creature may have outgrown its first view.
        let fit = OrbitCamera::framing(self.studio.seen().bounding_sphere());
        let fit = self.framed(OrbitCamera {
            yaw: self.home.yaw,
            pitch: self.home.pitch,
            ..fit
        });
        // What shows alone is worth a closer look.
        let is_alone = self.studio.isolated().is_some();
        let to = if is_alone || fit.distance > self.home.distance {
            fit
        } else {
            self.home
        };
        self.glide_to(to, None);
    }

    /// Gets ready to turn the view with a drag of the pointer.
    fn start_turn(&mut self) {
        let ray = self.ray(self.cursor);
        let under = self.studio.seen().raycast(self.camera.eye(), ray);
        let around = under.unwrap_or_else(|| self.pivot());
        let height = f64::from(self.sheet.size[1]) / self.sheet.scale;
        self.turn = Some(Turn::new(self.camera, around, TURN / height as f32, None));
    }

    /// What the view turns around unless the pointer is on something: what is selected if
    /// it can be seen, or else the middle of what is framed.
    fn pivot(&self) -> Vec3 {
        let joint = || Some(self.studio.handles()[self.selected()?].position);
        let held = self.studio.held_middle().or_else(joint);
        let [width, height] = self.sheet.size.map(|side| side as f32);
        let shows = |at: &Vec3| {
            let [x, y] = self.camera.locate(*at);
            let is_ahead = (*at - self.camera.eye()).dot(self.camera.axes()[2]) > 0.0;
            is_ahead && x.abs() < 0.5 * width / height && y.abs() < 0.5
        };
        held.filter(shows)
            .unwrap_or_else(|| self.studio.framed_middle(&self.camera))
    }

    /// Turns the view, given how far the drag went in all, in points.
    fn steer(&mut self, by: [f32; 2]) {
        let snaps = self.modifiers.shift_key();
        let Some(turn) = &mut self.turn else {
            return;
        };
        let to = turn.drag(by, snaps);
        if to != self.camera {
            self.looks.mark(turn.from());
        }
        self.camera = to;
    }

    fn spin(&mut self, spin: Spin) {
        match spin {
            Spin::Start(axis, pace) => {
                self.gliding = None;
                self.turn = Some(Turn::new(self.camera, self.pivot(), pace, Some(axis)));
            }
            Spin::By(by) => self.steer(by),
            Spin::End => self.turn = None,
        }
    }

    fn face(&mut self, face: Face) {
        let around = self.pivot();
        let to = face.seen_from(&self.camera, around);
        self.glide_to(to, Some(around));
    }

    /// All of the creature from the side that the view is on.
    fn whole(&self) -> OrbitCamera {
        let (middle, radius) = self.studio.flesh().bounding_sphere();
        OrbitCamera {
            target: middle,
            distance: 1.1 * radius / OrbitCamera::HALF_HEIGHT,
            ..self.camera
        }
    }

    fn is_close(&self) -> bool {
        self.camera.distance < 0.5 * self.whole().distance
    }

    fn step(&mut self) {
        if self.is_close() {
            self.spot = Some(self.camera);
            let whole = self.whole();
            // The first view sits a little closer, because creatures rarely fill their sphere.
            let distance = 0.8 * whole.distance;
            let whole = self.framed(OrbitCamera { distance, ..whole });
            self.glide_to(whole, None);
        } else if let Some(spot) = self.spot.take() {
            self.glide_to(spot, None);
        }
    }

    fn go_to(&mut self, [x, y]: [f32; 2]) {
        let whole = self.whole();
        let skin = self.studio.flesh();
        let Some(target) = skin.raycast(whole.eye(), whole.ray(x, y)) else {
            return;
        };
        let distance = self.camera.distance.min(0.3 * whole.distance);
        let to = OrbitCamera {
            target,
            distance,
            ..self.camera
        };
        self.glide_to(to, None);
    }

    fn look_back(&mut self) {
        self.gliding = None;
        if let Some(to) = self.looks.back(&self.camera) {
            self.gliding = Some((Glide::new(self.camera, to, None), self.now()));
        }
    }

    fn glide_to(&mut self, to: OrbitCamera, around: Option<Vec3>) {
        if to != self.camera {
            self.looks.mark(self.camera);
            self.gliding = Some((Glide::new(self.camera, to, around), self.now()));
        }
    }

    /// Follows the view to where it is going by itself.
    fn glide(&mut self, now: Instant) {
        if let Some((glide, since)) = &self.gliding {
            let time = now.saturating_duration_since(*since).as_secs_f32() / GLIDE_SECONDS;
            self.camera = glide.at(time);
            if time >= 1.0 {
                self.gliding = None;
            }
        }
    }

    fn show_ground(&mut self, shows: bool) {
        self.shows_ground = shows;
        if !self.travel.is_replay {
            prefs::show_ground(shows);
        }
    }

    fn light(&self) -> Light {
        let follows = || Light::following(&self.camera);
        self.parked.unwrap_or_else(follows)
    }

    fn park_light(&mut self, parks: bool) {
        self.parked = parks.then(|| self.light());
        self.say(match parks {
            true => format!(
                "The light stays here. {}+L and the mouse move it, and L lets it follow you again.",
                desk::command()
            ),
            false => "The light follows you again.".to_owned(),
        });
    }

    fn start_aim(&mut self) {
        if self.aim.is_some() {
            return;
        }
        self.aim = Some(Aim {
            from: self.light(),
            start: self.cursor,
            before: self.parked,
            around: self.studio.framed_middle(&self.camera),
            is_held: self.modifiers.control_key() || self.modifiers.super_key(),
        });
        self.parked = Some(self.light());
    }

    fn pull_light(&mut self) {
        if let Some(aim) = &self.aim {
            let height = f64::from(self.sheet.size[1]);
            let by = [self.cursor.x - aim.start.x, aim.start.y - self.cursor.y];
            let [around, up] = by.map(|way| (way / height) as f32 * LIGHT_TURN);
            self.parked = Some(aim.from.swung(around, up));
            self.redraw();
        }
    }

    /// Leaves the light where it is now.
    fn finish_aim(&mut self) {
        if let Some(aim) = self.aim.take() {
            if aim.before.is_none() {
                self.say("The light stays here. Press L to let it follow you again.");
            }
            self.redraw();
        }
    }

    /// The light on a globe around the creature, while it is being moved.
    fn sun(&self, on_window: impl Fn([f32; 2]) -> [f32; 2]) -> Option<Sun> {
        const RADIUS: f32 = 0.24;
        let aim = self.aim.as_ref()?;
        let [right, up, forward] = self.camera.axes();
        let lamp = self.light().lamp;
        let [x, y] = self.camera.locate(aim.around);
        let at = [x + RADIUS * lamp.dot(right), y + RADIUS * lamp.dot(up)];
        Some(Sun {
            middle: on_window([x, y]),
            radius: RADIUS * self.sheet.size[1] as f32,
            at: on_window(at),
            is_behind: lamp.dot(forward) > 0.0,
        })
    }

    /// The axes that the view turns around, in the scene.
    fn spindle(&self, pixels: impl Fn(&Vec3) -> [f32; 2]) -> Option<Spindle> {
        let turn = self.turn.as_ref()?;
        let [right, _, forward] = self.camera.axes();
        let long = 0.2 * (turn.around - self.camera.eye()).dot(forward);
        let axes = match turn.axis? {
            Axis::Around => vec![Vec3::Y],
            Axis::Tilt => vec![right],
            Axis::Both => vec![Vec3::Y, right],
        };
        let ends = |axis: Vec3| [-long, long].map(|far| pixels(&(turn.around + axis * far)));
        Some(Spindle {
            around: pixels(&turn.around),
            axes: axes.into_iter().map(ends).collect(),
        })
    }

    /// The few shortcuts that also work while a name is being typed. All others are for the
    /// text.
    fn key_while_typing(&mut self, key: &Key) {
        if commands::opens_search(key, self.modifiers) {
            self.searches = !self.searches;
            return self.redraw();
        }
        if !self.modifiers.control_key() && !self.modifiers.super_key() {
            return;
        }
        match key.as_ref() {
            Key::Character("s" | "S") if self.modifiers.shift_key() => {
                self.finish_typing(AfterTyping::SaveAs);
            }
            Key::Character("s") => self.finish_typing(AfterTyping::Save),
            Key::Character("q") => self.put_away(Next::Quit),
            _ => return,
        }
        self.searches = false;
    }

    pub fn key(&mut self, key: Key) {
        self.hear(|| Step::Key(key.clone()));
        self.follow_trail();
        if self.is_typing {
            return self.key_while_typing(&key);
        }
        // Whatever is going on may be what sucks.
        if commands::marks(&key, self.modifiers) {
            return self.mark();
        }
        if let Some(aim) = &self.aim {
            if key == Key::Escape {
                self.parked = aim.before;
                self.aim = None;
                self.redraw();
            }
            return;
        }
        let is_command = self.modifiers.control_key() || self.modifiers.super_key();
        if let Some(hold) = commands::hold(&key, self.modifiers)
            && self.is_at_work()
        {
            if !self.holds.contains(&hold) {
                self.holds.push(hold);
                self.knob = None;
            }
            return self.redraw();
        }
        let is_growing = self.tool == Tool::Grow
            && self.was_making
            && matches!(self.drag, Some((_, Drag::Joint)));
        if self.next.is_some() {
            match key {
                Key::Enter => self.act(Action::Save),
                Key::Escape => self.act(Action::KeepWorking),
                _ => {}
            }
            return self.redraw();
        }
        if self.asks_to_export {
            match key {
                Key::Enter => self.act(Action::Export(true)),
                Key::Escape => self.act(Action::Export(false)),
                _ => {}
            }
            return self.redraw();
        }
        if self.asks_to_print {
            match key {
                Key::Enter => self.act(Action::Print(true)),
                Key::Escape => self.act(Action::Print(false)),
                _ => {}
            }
            return self.redraw();
        }
        if is_command && key == Key::Character("q".into()) {
            self.put_away(Next::Quit);
            return self.redraw();
        }
        if self.asks_which() {
            match key {
                // Undo can still bring back what was here.
                Key::Enter => self.act(Action::TakeTheirs),
                Key::Escape => self.act(Action::DecideLater),
                _ => {}
            }
            return self.redraw();
        }
        if !self.crashed.is_empty() {
            match key {
                Key::Enter => self.recover(Answer::BringBack),
                Key::Escape => self.recover(Answer::Later),
                _ => {}
            }
            return self.redraw();
        }
        let is_busy = self.drag.is_some() || self.tuning.is_some();
        if commands::opens_search(&key, self.modifiers) && !is_busy {
            self.searches = true;
            return self.redraw();
        }
        if self.choices.is_some() && key == Key::Escape {
            if self.has_begun {
                self.act(Action::GoBack);
            }
            return self.redraw();
        }
        if is_growing && key == Key::Space {
            self.pull();
            self.studio.plant();
            self.grabbed_at = self.cursor;
        } else {
            let mut commands = commands::all(&self.desk()).into_iter();
            let Some(command) = commands.find(|it| it.answers_to(&key, self.modifiers)) else {
                return;
            };
            // The rest would pull the creature out from under the hand.
            let is_busy = self.drag.is_some() || self.tuning.is_some();
            if is_busy && !command.works_in_hand() {
                return;
            }
            for action in command.run {
                self.act(action);
            }
        }
        self.changed = true;
        self.redraw();
    }

    /// Whether a key does nothing more while it stays down. Otherwise the light would go on
    /// and off.
    pub fn ignores_repeats(key: &Key) -> bool {
        is_for_light(key) || commands::hold(key, Modifiers::default()).is_some()
    }

    /// Whether nothing on the screen waits for an answer.
    fn is_at_work(&self) -> bool {
        let asks = self.asks_to_export || self.asks_to_print || self.asks_which();
        !asks && self.next.is_none() && self.crashed.is_empty() && self.choices.is_none()
    }

    /// A key that is no longer down.
    pub fn key_up(&mut self, key: &Key) {
        self.hear(|| Step::KeyUp(key.clone()));
        if is_for_light(key) {
            self.let_light_go();
        }
        if let Some(hold) = commands::hold(key, Modifiers::default()) {
            self.holds.retain(|held| *held != hold);
            self.redraw();
        }
    }

    /// The window no longer hears of keys that are let go.
    pub fn look_away(&mut self) {
        self.hear(|| Step::LookAway);
        self.let_light_go();
        self.holds.clear();
    }

    /// Ends moving the light if that goes on for as long as the keys are held.
    fn let_light_go(&mut self) {
        if self.aim.as_ref().is_some_and(|aim| aim.is_held) {
            self.finish_aim();
        }
    }

    fn deselect(&mut self) {
        if self.studio.sets_limits() {
            return self.studio.set_sets_limits(false);
        }
        self.pause();
        if self.studio.has_stroke() {
            self.studio.drop_stroke();
        } else {
            self.picks_strokes = self.tool == Tool::Vein;
        }
        self.select(None);
        self.studio.finish_expression();
        self.studio.deselect();
        self.studio.drop_line();
    }

    /// Whether a drag slices something off, wherever it starts.
    fn trims(&self) -> bool {
        self.tool == Tool::Sculpt
            && !self.picks_strokes
            && !self.modifiers.shift_key()
            && self.studio.brushes().picked == Brush::Trim
    }

    /// The line that is being drawn, and the side that it slices off.
    fn trim_line(&self) -> Option<[[f32; 2]; 3]> {
        if !matches!(self.drag, Some((_, Drag::Trim))) || !self.is_dragged {
            return None;
        }
        let ends = [self.grabbed_at, self.cursor];
        let rays = ends.map(|at| self.ray(at));
        let out = self.studio.trim_side(&self.camera, rays, self.digs())?;
        let [right, up, _] = self.camera.axes();
        let way = [out.dot(right), -out.dot(up)];
        let long = way[0].hypot(way[1]).max(1e-6);
        let [a, b] = ends.map(|at| [at.x as f32, at.y as f32]);
        Some([a, b, way.map(|x| x / long)])
    }

    /// Whether a brush takes away instead of adding.
    fn digs(&self) -> bool {
        self.modifiers.alt_key() || self.pen.is_some_and(|pen| pen.is_eraser)
    }

    /// How strong a brush is because of how hard the pen presses, from 0 to 1. A hand that
    /// draws at ease presses far less than it can, and should still leave a clear mark.
    fn firmness(&self) -> f32 {
        let pressure = self.pen.and_then(|pen| pen.pressure);
        pressure.map_or(1.0, |pressure| pressure.clamp(0.0, 1.0).powf(0.6))
    }

    /// What the pen does as of now, or `None` for a mouse and for a pen in the air. Say so
    /// before the press or the move that came with it.
    pub fn set_pen(&mut self, pen: Option<Pen>) {
        if pen != self.pen {
            self.hear(|| Step::Pen(pen));
        }
        if !self.has_pen && pen.is_some_and(|pen| pen.pressure.is_some()) {
            self.has_pen = true;
            self.redraw();
        }
        self.pen = pen;
    }

    pub fn set_modifiers(&mut self, modifiers: Modifiers) {
        if modifiers != self.modifiers {
            self.hear(|| Step::Held(modifiers));
            self.modifiers = modifiers;
            // The pointer tells what a drag would do now.
            self.redraw();
        }
        if !modifiers.control_key() && !modifiers.super_key() {
            self.let_light_go();
        }
    }

    /// The wheel, sideways and up.
    pub fn wheel(&mut self, [x, y]: [f32; 2]) {
        self.hear(|| Step::Wheel([x, y]));
        self.follow_trail();
        if self.is_over_panel() {
            return;
        }
        if self.has_command()
            && (self.paints() || matches!(self.tool, Tool::Sculpt | Tool::Scar | Tool::Hair))
        {
            // Some systems turn the wheel sideways while Shift is down.
            self.tune_brush(if y == 0.0 { x } else { y });
        } else {
            self.scroll(y);
        }
    }

    /// Two fingers that move apart.
    pub fn pinch(&mut self, amount: f32) {
        self.hear(|| Step::Pinch(amount));
        self.follow_trail();
        if !self.is_over_panel() {
            self.zoom(amount);
        }
    }

    /// A file that was dropped on the window.
    pub fn drop_file(&mut self, path: PathBuf) {
        self.hear(|| {
            let name = path.file_name().unwrap_or_default();
            Step::Dropped(name.to_string_lossy().into_owned())
        });
        if self.drag.is_none() {
            self.put_away(Next::Open(path));
        }
    }

    /// Closes the window, or asks about unsaved work first.
    pub fn quit(&mut self) {
        self.hear(|| Step::Closing);
        self.put_away(Next::Quit);
    }

    /// Goes on with what came back from outside the window.
    pub fn pick_up(&mut self, picked: Picked) {
        if let Picked::Drawn(path, picture) = picked {
            for prefab in &mut self.prefabs {
                if prefab.path.as_ref() == Some(&path) {
                    prefab.picture = picture.clone();
                }
            }
            self.is_drawing = false;
            return self.redraw();
        }
        self.hear_picked(&picked);
        match picked {
            Picked::Drawn(..) => {}
            Picked::Open(path) => self.put_away(Next::Open(path)),
            Picked::SaveAs(path) => self.save_as(path),
            Picked::Export { path, order } => self.export(path, order),
            Picked::Print { path, print } => self.print(path, print),
            Picked::Piece(path) => self.keep_piece(&path),
            Picked::Body(path) => self.keep_body(&path),
            Picked::Exported(told) => self.say(told),
            Picked::Touched => self.check_file(),
            #[cfg(target_os = "macos")]
            Picked::Quit => self.put_away(Next::Quit),
        }
    }
}

fn is_for_light(key: &Key) -> bool {
    matches!(key.as_ref(), Key::Character("l" | "L"))
}

/// How the pointer looks on a part of a gizmo.
fn pointer_on(grip: Grip) -> CursorIcon {
    match grip {
        Grip::Between(_) => CursorIcon::Copy,
        Grip::Turn => CursorIcon::Grab,
        Grip::Size => CursorIcon::ResizeNwSe,
        _ => CursorIcon::Move,
    }
}

#[cfg(test)]
pub mod tests {
    use flesh_kernel::Strap;

    use super::*;
    use crate::MuscleKind;

    /// A new creature in a window, with no trace of what else runs on this computer.
    pub fn table() -> App {
        let creature = Creature::start(Clay::Torso).unwrap();
        let camera = first_view(&creature.studio, true);
        let mut app = start_in(None, creature, camera, true);
        app.act(Action::GoBack);
        app.give_timeline();
        app.set_sheet(Sheet {
            size: [1200, 900],
            scale: 1.0,
        });
        app
    }

    /// Where a joint is in the window.
    fn joint(app: &App, handle: usize) -> Point {
        let [x, y] = app.camera.locate(app.studio.handles()[handle].position);
        let [width, height] = app.sheet.size.map(f64::from);
        let (x, y) = (f64::from(x), f64::from(y));
        Point::new(0.5 * width + x * height, (0.5 - y) * height)
    }

    fn drag(app: &mut App, from: Point, to: Point) {
        app.moved(from);
        app.go_on_to(Instant::now());
        app.button(MouseButton::Left, true);
        for step in 1..=4 {
            let part = f64::from(step) / 4.0;
            let (x, y) = (to.x - from.x, to.y - from.y);
            app.moved(Point::new(from.x + part * x, from.y + part * y));
            // What a drag pulls on follows once a frame.
            app.go_on_to(Instant::now());
        }
        app.button(MouseButton::Left, false);
    }

    fn command(app: &mut App, key: &str) {
        app.set_modifiers(Modifiers {
            control: true,
            ..Modifiers::default()
        });
        app.key(Key::Character(key.into()));
        app.set_modifiers(Modifiers::default());
    }

    #[test]
    fn a_click_and_shift_clicks_make_fingers_like_the_first() {
        let mut app = palm();
        let click = |app: &mut App, finger: &str, has_shift: bool| {
            let joint = app.studio.handle_named(&format!("{finger}.2")).unwrap();
            app.moved(self::joint(app, joint));
            app.set_modifiers(Modifiers {
                shift: has_shift,
                ..Modifiers::default()
            });
            app.go_on_to(Instant::now());
            app.button(MouseButton::Left, true);
            app.button(MouseButton::Left, false);
            app.set_modifiers(Modifiers::default());
        };
        let tone = |app: &App, finger: &str| {
            let joint = app.studio.armature().find(&format!("{finger}.2")).unwrap();
            app.studio.armature().joint_at_rest(joint).tone
        };
        let before = app.studio.contents();
        let was = tone(&app, "middle");
        let knuckle = app.studio.handle_named("index.2").unwrap();
        assert!(app.studio.set_tone(knuckle, 0.9));
        app.studio.drop_joint();
        let done = app.studio.contents();
        app.key(Key::Character("e".into()));
        assert_eq!(app.desk().tool, Tool::Duplicate);
        click(&mut app, "ring", true);
        assert!(app.studio.finished().is_none());
        click(&mut app, "index", false);
        assert_eq!(app.desk().to_match, Some(3));
        click(&mut app, "ring", true);
        click(&mut app, "pinky", true);
        for finger in ["index", "ring", "pinky"] {
            assert!((tone(&app, finger) - 0.9).abs() < 1e-3, "{finger}");
        }
        assert_eq!(tone(&app, "middle"), was);

        // Both are one step.
        command(&mut app, "z");
        assert_eq!(app.studio.contents(), done);
        app.act(Action::DuplicateToAll);
        assert!((tone(&app, "middle") - 0.9).abs() < 1e-3);
        command(&mut app, "z");
        command(&mut app, "z");
        assert_eq!(app.studio.contents(), before);
    }

    #[test]
    fn the_title_tells_the_version_and_the_file() {
        let mut app = table();
        app.set_build("abc123");
        let title = app.title();
        assert!(title.starts_with("Flesh Carver "), "{title}");
        assert!(title.contains("(abc123)"), "{title}");
        assert!(title.ends_with("no file yet"), "{title}");
        app.path = Some("/somewhere/shambler.flesh".into());
        app.is_new = false;
        assert!(app.title().ends_with(" shambler.flesh"));
    }

    #[test]
    fn a_pull_that_lasts_does_not_fall_behind() {
        let mut app = table();
        // In a pose loose flesh goes on to swing.
        app.act(Action::Pick(Tool::Stretch));
        let from = joint(&app, 1);
        app.moved(from);
        app.go_on_to(Instant::now());
        app.button(MouseButton::Left, true);
        // Five seconds of a hand that moves 60 times each, while a step takes 300 ms.
        let mut steps = 0;
        for i in 1..=300 {
            app.moved(Point::new(from.x + 0.3 * f64::from(i), from.y));
            if i % 18 == 0 {
                app.go_on_to(Instant::now());
                steps += usize::from(app.changed().is_some());
            }
        }
        assert!((10..=16).contains(&steps), "{steps} steps");
        for _ in 0..2 {
            app.go_on_to(Instant::now());
            app.changed();
        }
        app.studio.finish_hide();
        let there = app.studio.handles()[1].position;
        for _ in 0..3 {
            app.go_on_to(Instant::now());
            assert!(app.changed().is_none(), "it goes on without the hand");
            assert_eq!(app.studio.handles()[1].position, there, "without the hand");
        }
        app.button(MouseButton::Left, false);
    }

    #[test]
    fn a_click_selects_a_joint_and_one_beside_it_lets_go() {
        let mut app = table();
        app.act(Action::Pick(Tool::Select));
        let at = joint(&app, 1);
        drag(&mut app, at, at);
        assert_eq!(app.selected(), Some(1));
        assert!(!app.studio.is_unsaved());
        let beside = Point::new(150.0, 150.0);
        drag(&mut app, beside, beside);
        assert_eq!(app.selected(), None);
    }

    #[test]
    fn a_line_with_ctrl_makes_a_web_and_a_plain_drag_does_not() {
        let mut app = table();
        app.key(Key::Character("w".into()));
        assert_eq!(app.desk().tool, Tool::Web);
        let [from, to] = [1, 2].map(|i| joint(&app, i));
        let half = Point::new(0.5 * (from.x + to.x), 0.5 * (from.y + to.y));
        drag(&mut app, from, to);
        assert!(!app.studio.has_line());
        assert!(!app.studio.is_unsaved());

        let held = Modifiers {
            control: !cfg!(target_os = "macos"),
            logo: cfg!(target_os = "macos"),
            ..Modifiers::default()
        };
        app.set_modifiers(held);
        drag(&mut app, from, to);
        app.set_modifiers(Modifiers::default());
        assert!(app.studio.has_line());
        assert!(!app.studio.is_unsaved());

        let webs = |app: &App| app.studio.armature().webs().len();
        drag(&mut app, half, Point::new(half.x + 400.0, half.y));
        assert!(!app.studio.has_line());
        assert!(webs(&app) > 0);
        assert!(app.studio.picked_web_name().is_some());
        assert!(!app.desk().dials.is_empty());
        command(&mut app, "z");
        assert_eq!(webs(&app), 0);
    }

    #[test]
    fn a_drag_moves_a_joint_and_undo_brings_it_back() {
        let mut app = table();
        app.act(Action::Pick(Tool::Stretch));
        let last = app.studio.handles().len() - 1;
        let was = app.studio.handles()[last].position;
        let from = joint(&app, last);
        // Mirror keeps the spine in the middle, so sideways it would not follow.
        let to = Point::new(from.x, from.y - 40.0);
        drag(&mut app, from, to);
        let now = joint(&app, last);
        assert!(
            (now.x - to.x).hypot(now.y - to.y) < 15.0,
            "it is at {now:?}"
        );
        command(&mut app, "z");
        assert!((app.studio.handles()[last].position - was).length() < 1e-4);
    }

    /// Where a place is in the window.
    fn spot(app: &App, place: Vec3) -> Point {
        let [x, y] = app.camera.locate(place);
        let [width, height] = app.sheet.size.map(f64::from);
        let (x, y) = (f64::from(x), f64::from(y));
        Point::new(0.5 * width + x * height, (0.5 - y) * height)
    }

    /// A drag with the key held that makes things.
    fn drag_new(app: &mut App, from: Point, to: Point) {
        app.set_modifiers(Modifiers {
            control: true,
            ..Modifiers::default()
        });
        drag(app, from, to);
        app.set_modifiers(Modifiers::default());
    }

    #[test]
    fn only_with_the_key_does_a_drag_make_a_muscle() {
        let beside = Point::new(150.0, 150.0);
        for kind in [MuscleKind::One, MuscleKind::Fan, MuscleKind::Row] {
            let mut app = table();
            app.act(Action::Pick(Tool::Muscle));
            app.studio.set_muscle_kind(kind);
            let count = |app: &App| app.studio.armature().straps().len();
            let chest = joint(&app, 1);
            let at = |x: f64, y: f64| Point::new(chest.x + x, chest.y + y);
            drag(&mut app, at(-60.0, -40.0), at(40.0, 20.0));
            assert_eq!(count(&app), 0);
            assert!(!app.studio.is_unsaved() && app.message.is_some());
            drag_new(&mut app, at(-60.0, -40.0), at(40.0, 20.0));
            let laid = count(&app);
            assert!(laid > 0, "{kind:?}");
            let name = app.studio.muscles()[0].clone();

            for is_picked in [true, false] {
                for dot in 0..app.studio.dots_of(&name).len() {
                    if !is_picked {
                        drag(&mut app, beside, beside);
                        assert!(app.studio.muscles().is_empty());
                    }
                    let from = spot(&app, app.studio.dots_of(&name)[dot]);
                    app.moved(from);
                    app.go_on_to(Instant::now());
                    assert_eq!(app.pointer, CursorIcon::Move, "{kind:?} {dot}");
                    assert_eq!(app.hinted.is_empty(), is_picked, "{kind:?} {dot}");
                    let to = Point::new(from.x + 14.0, from.y - 20.0);
                    drag(&mut app, from, to);
                    assert_eq!(count(&app), laid, "{kind:?} {dot}");
                    let now = spot(&app, app.studio.dots_of(&name)[dot]);
                    let missed = (now.x - to.x).hypot(now.y - to.y);
                    // The bulge only goes along the muscle.
                    let slides = kind == MuscleKind::One && dot == 1;
                    assert!(
                        slides || missed < 15.0,
                        "{kind:?} {dot} {is_picked} {missed}"
                    );
                }
            }
            // With the key it makes one on top of the others too, dots or not.
            let from = spot(&app, app.studio.dots_of(&name)[0]);
            drag_new(&mut app, from, Point::new(from.x + 50.0, from.y + 60.0));
            assert_eq!(count(&app), 2 * laid, "{kind:?}");
        }
    }

    #[test]
    fn the_bulge_of_a_limb_slides_along_it_and_does_nothing_else() {
        let mut app = table();
        let end = (0..app.studio.handles().len())
            .find(|end| app.studio.limb_muscle_dial(*end).is_some())
            .expect("a limb that can have a muscle of its own");
        app.studio.set_limb_muscle(end, 1.5);
        app.studio.release_muscle();
        app.act(Action::Pick(Tool::Muscle));
        app.select(Some(end));
        let handles: Vec<_> = app.studio.handles().iter().map(|h| h.position).collect();
        let before = app.studio.contents().unwrap();
        let size = app.studio.limb_muscle_dial(end).unwrap().value;
        let bone = [handles[end - 1], handles[end]].map(|at| spot(&app, at));
        let dot = |app: &App| spot(app, app.studio.bulge_place(end).unwrap());
        let way = [0.2 * (bone[1].x - bone[0].x), 0.2 * (bone[1].y - bone[0].y)];
        // Sloppily: as far across the limb as along it.
        for by in [1.0, -1.5] {
            let from = dot(&app);
            app.moved(from);
            app.go_on_to(Instant::now());
            assert_eq!(app.pointer, CursorIcon::Move);
            let goal = Point::new(from.x + by * way[0], from.y + by * way[1]);
            let to = Point::new(goal.x - by * way[1], goal.y + by * way[0]);
            drag(&mut app, from, to);
            let now = dot(&app);
            assert!((now.x - goal.x).hypot(now.y - goal.y) < 4.0, "{by}");
            assert_eq!(app.studio.limb_muscle_dial(end).unwrap().value, size);
            for (now, then) in app.studio.handles().iter().zip(&handles) {
                assert!(now.position.distance(*then) < 1e-5);
            }
        }
        // A click changes nothing, and undo brings it all back.
        let slid = app.studio.contents().unwrap();
        let at = dot(&app);
        drag(&mut app, at, at);
        assert_eq!(app.studio.contents().unwrap(), slid);
        app.studio.undo();
        app.studio.undo();
        assert_eq!(app.studio.contents().unwrap(), before);
    }

    #[test]
    fn only_with_the_key_does_a_drag_make_a_limb_a_plate_or_a_string() {
        let mut app = table();
        let texts = |app: &App| app.studio.contents().unwrap();
        let at = |from: Point, x: f64, y: f64| Point::new(from.x + x, from.y + y);
        let pointer = |app: &mut App, at: Point, is_held: bool| {
            app.set_modifiers(Modifiers {
                control: is_held,
                ..Modifiers::default()
            });
            app.moved(at);
            app.go_on_to(Instant::now());
            app.set_modifiers(Modifiers::default());
            app.pointer
        };
        let chest = joint(&app, 1);
        let skin = at(chest, -60.0, -40.0);

        app.act(Action::Pick(Tool::Grow));
        let joints = app.studio.handles().len();
        assert_eq!(pointer(&mut app, skin, false), CursorIcon::Default);
        assert_eq!(pointer(&mut app, skin, true), CursorIcon::Copy);
        let before = texts(&app);
        drag(&mut app, skin, at(skin, -80.0, -60.0));
        assert_eq!(texts(&app), before);
        assert!(app.message.take().is_some());
        drag(&mut app, skin, skin);
        assert!(app.selected.is_some() && texts(&app) == before);
        // On a joint it moves that one.
        assert_eq!(pointer(&mut app, chest, false), CursorIcon::Move);
        drag(&mut app, chest, at(chest, 12.0, 8.0));
        assert_eq!(app.studio.handles().len(), joints);
        assert_ne!(texts(&app), before);
        app.studio.undo();
        drag_new(&mut app, skin, at(skin, -160.0, -120.0));
        assert!(app.studio.handles().len() > joints);
        app.studio.undo();
        assert_eq!(texts(&app), before);

        app.act(Action::Pick(Tool::Plate));
        let plates = |app: &App| app.studio.armature().plates().len();
        let had = plates(&app);
        assert_eq!(pointer(&mut app, skin, false), CursorIcon::Default);
        assert_eq!(pointer(&mut app, skin, true), CursorIcon::Copy);
        app.act(Action::DrawRibs(true));
        drag(&mut app, skin, at(skin, 60.0, 20.0));
        assert!(plates(&app) == had && app.message.take().is_some());
        drag_new(&mut app, skin, at(skin, 60.0, 20.0));
        // One on each side.
        let laid = plates(&app);
        assert!(laid > had);
        let place = |app: &App| {
            let plate = app.studio.armature().plates().last().unwrap().name.clone();
            let origin = app.studio.flesh().plate(&plate).unwrap().origin;
            spot(app, origin)
        };
        // Without the key that one goes under the skin, with it there is another on top.
        let rib = place(&app);
        drag(&mut app, rib, at(rib, 0.0, 30.0));
        assert_eq!(plates(&app), laid);
        assert!(app.studio.armature().plates().last().unwrap().depth != 0.0);
        app.studio.undo();
        drag_new(&mut app, rib, at(rib, 10.0, 50.0));
        assert!(plates(&app) > laid);
        app.studio.undo();

        app.act(Action::Pick(Tool::String));
        let ties = |app: &App| app.studio.armature().ties().len();
        let had = ties(&app);
        let (from, to) = (joint(&app, 1), place(&app));
        drag(&mut app, from, to);
        assert!(ties(&app) == had && app.message.take().is_some());
        drag_new(&mut app, from, to);
        assert!(ties(&app) > had);
    }

    #[test]
    fn a_drag_from_a_spare_dot_makes_another_bulge() {
        let mut app = table();
        app.act(Action::Pick(Tool::Muscle));
        let chest = joint(&app, 1);
        let at = |x: f64, y: f64| Point::new(chest.x + x, chest.y + y);
        drag_new(&mut app, at(-60.0, -40.0), at(60.0, 40.0));
        let bulges = |app: &App| app.studio.armature().straps()[0].bulges.clone();
        assert_eq!(bulges(&app).len(), 1);
        let spare = app.studio.spare_knots(&app.camera, app.reach());
        assert_eq!(spare.len(), 2);
        let from = spot(&app, spare[0].at);
        drag_new(&mut app, from, from);
        assert_eq!(bulges(&app).len(), 1);
        drag_new(&mut app, from, Point::new(from.x + 8.0, from.y - 12.0));
        assert_eq!(bulges(&app).len(), 2);
    }

    /// The sample arm, seen from the palm.
    fn palm() -> App {
        let creature = Creature::demo();
        let camera = first_view(&creature.studio, true);
        let mut app = start_in(None, creature, camera, true);
        app.act(Action::GoBack);
        app.set_sheet(Sheet {
            size: [1200, 900],
            scale: 1.0,
        });
        app
    }

    fn look_at_thumb(app: &mut App, yaw: f32, pitch: f32) -> [Vec3; 2] {
        let ends = ["thumb.1", "thumb.3"];
        let ends = ends.map(|bone| app.studio.flesh().part(bone).unwrap().posed.start());
        app.camera.target = ends[0].midpoint(ends[1]);
        app.camera.distance = 0.45;
        (app.camera.yaw, app.camera.pitch) = (std::f32::consts::PI + yaw, pitch);
        ends
    }

    /// All that can be taken hold of on the selected muscle, and where it is.
    fn holds(app: &App) -> Vec<(MuscleHold, [f32; 2])> {
        let knots = app.studio.muscle_knots(&app.camera, app.reach());
        let gizmo = app.studio.muscle_gizmo(&app.camera).unwrap();
        let knots = knots.iter().map(|knot| {
            let at = app.camera.locate(knot.at);
            (MuscleHold::Knot(knot.kind), at)
        });
        let tips = gizmo.arrows.iter().map(|(grip, line)| (*grip, line[1]));
        let grips = tips.chain([(Grip::Size, gizmo.knob)]);
        knots
            .chain(grips.map(|(grip, at)| (MuscleHold::Grip(grip), at)))
            .collect()
    }

    /// Lays a muscle on the inside of the sample arm's thumb.
    fn padded_thumb() -> App {
        let mut app = palm();
        app.act(Action::Pick(Tool::Muscle));
        let ends = look_at_thumb(&mut app, 0.0, 0.0);
        let [a, b] = ends.map(|end| spot(&app, end));
        drag_new(&mut app, a, b);
        assert_eq!(app.studio.muscles().len(), 1);
        app
    }

    #[test]
    fn limbs_that_are_picked_together_can_be_linked() {
        let mut app = palm();
        app.act(Action::Pick(Tool::Select));
        let offer = |app: &App| {
            let groups = crate::settings::groups(&app.desk());
            let settings = groups.into_iter().flat_map(|group| group.settings);
            let presses = settings.flat_map(|setting| match setting {
                crate::settings::Setting::Buttons(presses) => presses,
                _ => Vec::new(),
            });
            let labels = presses.map(|press| press.label.to_string());
            let labels =
                labels.filter(|label| label.contains("ink these") || label.contains("linked"));
            labels.collect::<Vec<_>>()
        };
        assert!(offer(&app).is_empty());
        let mut last = None;
        for finger in ["index", "middle", "ring"] {
            let part = Part::Limb(finger_start(&app, finger));
            last = app.studio.toggle_part(part, last);
        }
        assert_eq!(offer(&app), ["Link these 3"]);
        app.act(Action::Link { all: false });
        assert_eq!(app.studio.linked().len(), 3);
        assert_eq!(offer(&app), ["Release 3 linked"]);
        app.act(Action::ReleaseLink);
        assert!(app.studio.linked().is_empty());
    }

    fn finger_start(app: &App, finger: &str) -> Arc<str> {
        let name = format!("{finger}.0");
        assert!(app.studio.armature().find(&name).is_some(), "{name}");
        name.into()
    }

    #[test]
    fn small_drags_on_a_muscle_do_what_they_look_like() {
        const SIDE: f32 = 900.0;
        let mut app = padded_thumb();
        let count = app.studio.armature().straps().len();
        let name = app.studio.muscles()[0].clone();
        let strap = |app: &App| {
            let mut straps = app.studio.armature().straps().iter();
            straps.find(|strap| strap.name == name).unwrap().clone()
        };
        let size = |at: [f32; 2]| at[0].hypot(at[1]);
        let minus = |a: [f32; 2], b: [f32; 2]| [a[0] - b[0], a[1] - b[1]];
        let ways = [[9.0, -7.0], [-10.0, 4.0], [3.0, 11.0], [-6.0, -5.0]];
        let views = [
            (0.0, 0.0),
            (0.5, 0.2),
            (-0.5, -0.2),
            (0.0, 0.7),
            (1.0, 0.0),
            (-1.0, 0.3),
            // From behind, where the muscle is out of sight.
            (3.1, 0.0),
        ];
        let bent = views[..3].iter().map(|view| (view, true));
        let views = views.iter().map(|view| (view, false)).chain(bent);
        for (&(yaw, pitch), is_bent) in views {
            look_at_thumb(&mut app, yaw, pitch);
            let bend = holds(&app).into_iter();
            let mut bend =
                bend.filter(|(hold, _)| *hold == MuscleHold::Knot(KnotKind::SpareBend(0)));
            if is_bent && let Some((_, at)) = bend.next() {
                let x = 600.0 + f64::from(at[0] * SIDE);
                let y = 450.0 - f64::from(at[1] * SIDE);
                drag(&mut app, Point::new(x, y), Point::new(x + 25.0, y + 5.0));
                assert_eq!(strap(&app).bends.len(), 1);
            }
            for (i, (hold, at)) in holds(&app).into_iter().enumerate() {
                for by in ways {
                    let what = format!("{hold:?} by {by:?} from {yaw} {pitch}");
                    let (before, old) = (holds(&app), strap(&app));
                    let from = Point::new(
                        600.0 + f64::from(at[0] * SIDE),
                        450.0 - f64::from(at[1] * SIDE),
                    );
                    app.moved(from);
                    app.go_on_to(Instant::now());
                    let knot = app.held_knot.map(MuscleHold::Knot);
                    let lit = knot.or(app.grip.map(MuscleHold::Grip));
                    assert_eq!(lit, Some(hold), "{what}");
                    let to = Point::new(from.x + f64::from(by[0]), from.y - f64::from(by[1]));
                    drag(&mut app, from, to);
                    let (after, new) = (holds(&app), strap(&app));
                    assert_eq!(app.studio.armature().straps().len(), count, "{what}");
                    assert_eq!(before.len(), after.len(), "{what}");

                    let went = |k: usize| minus(after[k].1, before[k].1).map(|side| side * SIDE);
                    let thick = |strap: &Strap| (strap.thickness, strap.bulges[0].radius);
                    let is_seen = yaw.abs() < 0.6 && pitch < 0.5;
                    // How far it is from where the hand wants it.
                    let mut missed = 0.0;
                    let steers = matches!(
                        hold,
                        MuscleHold::Knot(KnotKind::Bend(_) | KnotKind::SpareBend(_))
                    );
                    assert!(steers || new.bends == old.bends, "{what}");
                    match hold {
                        MuscleHold::Knot(KnotKind::Thick(_)) => {
                            assert_eq!(new.ends, old.ends, "{what}");
                            assert_eq!(new.bulges[0].at, old.bulges[0].at, "{what}");
                        }
                        MuscleHold::Knot(KnotKind::Wide) => {
                            assert_eq!(new.ends, old.ends, "{what}");
                            assert_eq!(new.bulges[0].at, old.bulges[0].at, "{what}");
                            let deep = |strap: &Strap| {
                                strap.bulges[0].radius / (1.0 + 2.0 * strap.flat).sqrt()
                            };
                            assert!((deep(&new) / deep(&old) - 1.0).abs() < 0.01, "{what}");
                        }
                        MuscleHold::Knot(KnotKind::Bulge(_)) => {
                            assert_eq!(new.ends, old.ends, "{what}");
                            // Along the muscle it keeps up with the hand.
                            let way = minus(before[i + 1].1, before[i - 1].1);
                            let way = way.map(|side| side / size(way));
                            let far = |by: [f32; 2]| by[0] * way[0] + by[1] * way[1];
                            missed = (far(went(i)) - far(by)).abs();
                        }
                        MuscleHold::Knot(kind) => {
                            assert_eq!(new.bulges, old.bulges, "{what}");
                            if let KnotKind::End(end) = kind {
                                assert_eq!(new.ends[1 - end], old.ends[1 - end], "{what}");
                            } else {
                                assert_eq!(new.ends, old.ends, "{what}");
                            }
                            missed = size(minus(went(i), by));
                            // A handle that stands off to the side also goes around the dot that it
                            // keeps away from.
                            let more = if steers { 14.0 } else { 6.0 };
                            assert!(size(went(i)) < size(by) + more, "{what}: {:?}", went(i));
                        }
                        MuscleHold::Grip(grip @ (Grip::Along | Grip::Around)) => {
                            let gizmo = app.studio.muscle_gizmo(&app.camera).unwrap();
                            let arrow = gizmo.arrows.iter().find(|(other, _)| *other == grip);
                            let line = &arrow.unwrap().1;
                            let way = minus(line[1], line[0]);
                            let way = way.map(|side| side / size(way));
                            let far = by[0] * way[0] + by[1] * way[1];
                            missed = size(minus(went(i), way.map(|side| side * far)));
                        }
                        MuscleHold::Grip(_) => {}
                    }
                    let is_sizing = matches!(
                        hold,
                        MuscleHold::Knot(KnotKind::Thick(_) | KnotKind::Wide)
                            | MuscleHold::Grip(Grip::Size)
                    );
                    assert!(is_sizing || thick(&new) == thick(&old), "{what}");
                    // Pulled along itself a straight one stays straight.
                    let is_none = hold == MuscleHold::Knot(KnotKind::SpareBend(0)) && new == old;
                    // Around the thumb a bend goes a little faster than the hand.
                    let most = if steers { 9.0 } else { 5.0 };
                    assert!(
                        !is_seen || is_none || missed < most,
                        "{what}: {:?}",
                        went(i)
                    );
                    // Nothing else runs off either.
                    let most = (0..after.len()).map(|k| size(went(k))).fold(0.0, f32::max);
                    assert!(most < 40.0, "{what}: {most}");
                    if new != old {
                        command(&mut app, "z");
                    }
                }
            }
        }
    }

    #[test]
    fn select_grabs_what_is_lit() {
        let mut app = padded_thumb();
        let muscle = app.studio.muscles()[0].clone();
        app.act(Action::Pick(Tool::Select));
        let mut count = 0;
        // The muscle, a joint, and a whole finger, all with others right behind them.
        for part in 0..3 {
            for (yaw, pitch) in [(0.0, 0.0), (0.6, 0.3), (3.1, 0.0)] {
                look_at_thumb(&mut app, yaw, pitch);
                let knuckle = app.studio.handle_named("index.1").unwrap();
                match part {
                    0 => app.studio.pick_muscles(&muscle),
                    _ => {
                        app.studio.deselect();
                        app.select(Some(knuckle));
                        app.is_whole = part == 2;
                    }
                }
                let middle = match part {
                    0 => spot(&app, app.studio.knots()[0].at),
                    _ => joint(&app, knuckle),
                };
                let before = app.studio.contents();
                for i in 0..23 * 23 {
                    let [x, y] = [i % 23, i / 23].map(|i| f64::from(i - 11) * 11.0);
                    app.moved(Point::new(middle.x + x, middle.y + y));
                    app.go_on_to(Instant::now());
                    let lit = (app.held_knot, app.grip);
                    if lit == (None, None) {
                        continue;
                    }
                    app.button(MouseButton::Left, true);
                    assert_eq!((app.held_knot, app.grip), lit, "{part} {yaw}: {x} {y}");
                    app.button(MouseButton::Left, false);
                    count += 1;
                }
                // Clicks alone change nothing.
                assert!(
                    app.studio.contents().unwrap() == before.unwrap(),
                    "{part} {yaw}"
                );
            }
        }
        assert!(count > 200, "{count}");
    }

    #[test]
    fn an_end_only_leaps_to_another_finger_with_the_key() {
        let mut app = padded_thumb();
        let place = |app: &App, bone: &str| {
            let bone = &app.studio.flesh().part(bone).unwrap().posed;
            bone.start().midpoint(bone.end())
        };
        let end = |app: &App| {
            let name = app.studio.muscles()[0].clone();
            let mut straps = app.studio.armature().straps().iter();
            let strap = straps.find(|strap| strap.name == name).unwrap();
            strap.ends[1].home.to_string()
        };
        let index = place(&app, "index.2");
        let to = spot(&app, index);
        for leaps in [false, true] {
            let from = spot(&app, app.studio.knots()[2].at);
            app.moved(from);
            app.go_on_to(Instant::now());
            app.button(MouseButton::Left, true);
            for step in 1..=6 {
                hold(&mut app, leaps && step > 3);
                let part = f64::from(step) / 6.0;
                let by = [part * (to.x - from.x), part * (to.y - from.y)];
                app.moved(Point::new(from.x + by[0], from.y + by[1]));
                app.go_on_to(Instant::now());
                assert_eq!(app.held_knot, Some(KnotKind::End(1)));
            }
            app.button(MouseButton::Left, false);
            hold(&mut app, false);
            assert_eq!(end(&app).starts_with("index"), leaps, "{}", end(&app));
        }
    }

    #[test]
    fn a_drag_beside_the_creature_turns_the_view() {
        let mut app = table();
        let yaw = app.camera.yaw;
        drag(&mut app, Point::new(150.0, 150.0), Point::new(350.0, 150.0));
        assert_ne!(app.camera.yaw, yaw);
        assert!(!app.studio.is_unsaved());
    }

    #[test]
    fn a_drag_that_just_misses_the_edge_still_shapes_it() {
        let mut app = table();
        app.tool = Tool::Shape;
        // From the left to the first place on the creature.
        let height = f64::from(app.sheet.size[1]);
        let on = |app: &mut App, x: f64| {
            app.moved(Point::new(x, 0.5 * height));
            app.is_on_skin()
        };
        let edge = (0..app.sheet.size[0]).map(f64::from);
        let edge = edge.into_iter().find(|x| on(&mut app, *x)).unwrap();
        let yaw = app.camera.yaw;
        let start = Point::new(edge - 4.0, 0.5 * height);
        drag(&mut app, start, Point::new(edge - 40.0, 0.5 * height));
        assert_eq!(app.camera.yaw, yaw);
        assert!(app.studio.is_unsaved());
        // The next one is aimed as ever.
        assert_eq!(app.aside, [0.0; 2]);
        let start = Point::new(edge - 90.0, 0.5 * height);
        drag(&mut app, start, Point::new(edge - 140.0, 0.5 * height));
        assert_ne!(app.camera.yaw, yaw);
    }

    fn hold(app: &mut App, control: bool) {
        app.set_modifiers(Modifiers {
            control,
            ..Modifiers::default()
        });
    }

    #[test]
    fn the_light_follows_until_it_is_parked() {
        let mut app = table();
        let light_key = || Key::Character("l".into());
        let turned_light = |app: &mut App| {
            let was = app.light();
            drag(app, Point::new(150.0, 150.0), Point::new(350.0, 150.0));
            app.light() != was
        };
        assert!(turned_light(&mut app));
        app.key(light_key());
        app.key_up(&light_key());
        assert!(!turned_light(&mut app));
        app.key(light_key());
        app.key_up(&light_key());
        assert_eq!(app.light(), Light::following(&app.camera));
        assert!(!app.studio.is_unsaved());
    }

    #[test]
    fn holding_the_keys_moves_the_light() {
        let mut app = table();
        let light_key = || Key::Character("l".into());
        let start = app.light();
        app.moved(Point::new(500.0, 400.0));
        hold(&mut app, true);
        app.key(light_key());
        assert!(app.desk().sun.is_some());
        app.moved(Point::new(600.0, 300.0));
        let moved = app.light();
        assert!(moved.lamp.x > start.lamp.x && moved.lamp.y > start.lamp.y);
        // Whichever key goes up first, it stays there.
        hold(&mut app, false);
        app.moved(Point::new(700.0, 300.0));
        app.key_up(&light_key());
        assert_eq!(app.parked, Some(moved));
        assert!(app.desk().sun.is_none());

        hold(&mut app, true);
        app.key(light_key());
        app.moved(Point::new(100.0, 300.0));
        app.key(Key::Escape);
        app.key_up(&light_key());
        assert_eq!(app.parked, Some(moved));
    }

    #[test]
    fn without_the_keys_a_click_ends_moving_the_light() {
        let mut app = table();
        app.act(Action::MoveLight);
        app.moved(Point::new(300.0, 300.0));
        app.button(MouseButton::Left, true);
        app.button(MouseButton::Left, false);
        let light = app.light();
        app.moved(Point::new(500.0, 300.0));
        assert_eq!(app.light(), light);
        assert!(app.drag.is_none() && app.parked.is_some());
    }

    #[test]
    fn the_start_screen_only_takes_keys_for_files() {
        let mut app = table();
        app.act(Action::Choose);
        let tool = app.tool;
        app.key(Key::Character("s".into()));
        assert_eq!(app.tool, tool);
        assert!(app.choices.is_some());
        command(&mut app, "n");
        assert!(app.choices.is_none());
    }

    #[test]
    fn a_creature_can_be_kept_to_start_others_from() {
        let folder = std::env::temp_dir().join(format!("flesh_bodies_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("gaunt.flesh");
        let mut app = table();
        app.keep_body(&file);
        let again = Creature::start_from(&file).unwrap();
        assert!(again.is_new && !again.studio.is_unsaved() && again.studio.can_save());
        assert_ne!(again.path.as_deref(), Some(&*file));
        let joints = |studio: &Studio| studio.handles().len();
        assert_eq!(joints(&again.studio), joints(&app.studio));
        std::fs::remove_dir_all(folder).unwrap();

        // A part goes on the creature that is there.
        app.act(Action::Choose);
        let claw = app
            .desk()
            .prefabs
            .iter()
            .find(|prefab| prefab.name == "Claw");
        let action = claw.unwrap().action.clone();
        app.act(action);
        assert!(app.choices.is_none() && app.desk().prefabs.is_empty());
        assert_eq!((app.tool, app.studio.piece()), (Tool::Fan, Some("claw")));
    }

    #[test]
    fn quitting_asks_only_about_work_that_would_be_lost() {
        let mut app = table();
        app.act(Action::Pick(Tool::Stretch));
        let from = joint(&app, 0);
        drag(&mut app, from, Point::new(from.x, from.y + 40.0));
        command(&mut app, "q");
        assert!(app.asks_to_save() && !app.is_done());
        app.key(Key::Escape);
        assert!(!app.asks_to_save() && !app.is_done());
        command(&mut app, "z");
        command(&mut app, "q");
        assert!(app.is_done());
    }

    #[test]
    fn the_other_end_of_the_pen_digs() {
        let mut app = table();
        let pen = |is_eraser| Pen {
            pressure: Some(0.5),
            is_eraser,
        };
        app.set_pen(Some(pen(false)));
        assert!(!app.digs());
        app.set_pen(Some(pen(true)));
        assert!(app.digs());
    }

    #[test]
    fn a_pen_sculpts_as_hard_as_it_presses() {
        let sculpted = |pressures: Option<[f32; 2]>| {
            let mut app = table();
            app.act(Action::Pick(Tool::Sculpt));
            let from = joint(&app, 1);
            app.moved(from);
            for i in 0..=8_u8 {
                let t = f32::from(i) / 8.0;
                app.set_pen(pressures.map(|[a, b]| Pen {
                    pressure: Some(a + (b - a) * t),
                    is_eraser: false,
                }));
                app.moved(Point::new(from.x + 6.0 * f64::from(i), from.y));
                match i {
                    0 => app.button(MouseButton::Left, true),
                    _ => app.go_on_to(Instant::now()),
                }
            }
            app.set_pen(None);
            app.moved(Point::new(from.x + 54.0, from.y));
            app.button(MouseButton::Left, false);
            let stroke = app.studio.strokes().last().expect("it was on the skin")[0].clone();
            let count = stroke.points().len();
            (0..count).map(|i| stroke.press(i)).collect::<Vec<_>>()
        };
        assert!(sculpted(None).iter().all(|press| *press == 1.0));
        let harder = sculpted(Some([0.05, 1.0]));
        assert!(harder.len() > 4 && harder.is_sorted(), "{harder:?}");
        // Lifting the pen at the end does not make it press harder or softer.
        assert!(
            harder[0] < 0.25 && *harder.last().unwrap() > 0.9,
            "{harder:?}"
        );
        let step = harder.windows(2).map(|p| p[1] - p[0]).fold(0.0, f32::max);
        assert!(step < 0.35, "{harder:?}");
        // At ease it leaves a clear mark.
        assert!(sculpted(Some([0.3; 2])).iter().all(|press| *press > 0.4));
    }

    #[test]
    fn a_pen_brings_the_switch_for_its_size() {
        let mut app = table();
        app.act(Action::Pick(Tool::Sculpt));
        let has_switch = |app: &App| {
            let groups = crate::settings::groups(&app.desk());
            let mut all = groups.into_iter().flat_map(|group| group.settings);
            let label = "Pen changes size";
            all.any(|it| matches!(it, crate::settings::Setting::Switch { label: own, .. } if own == label))
        };
        assert!(!has_switch(&app));
        let pen = Pen {
            pressure: Some(0.3),
            is_eraser: false,
        };
        app.set_pen(Some(pen));
        assert!(has_switch(&app));
        let from = joint(&app, 1);
        for tapers in [false, true] {
            app.act(Action::Taper(tapers));
            app.set_pen(Some(pen));
            drag(&mut app, from, Point::new(from.x + 40.0, from.y));
        }
        let [plain, tapered] = app.studio.strokes() else {
            panic!("both were on the skin");
        };
        assert!(!plain[0].tapers() && tapered[0].tapers());
        // Narrow dabs have to be closer together.
        assert!(tapered[0].points().len() > plain[0].points().len());
    }

    #[test]
    fn a_pen_has_all_of_the_view_with_keys_that_are_held() {
        let mut app = table();
        app.act(Action::Pick(Tool::Sculpt));
        let from = joint(&app, 1);
        let to = Point::new(from.x + 60.0, from.y - 90.0);
        let key = |text: &str| Key::Character(text.into());
        let mut dragged = |held: &[&str]| {
            let before = app.camera;
            held.iter().for_each(|it| app.key(key(it)));
            drag(&mut app, from, to);
            held.iter().for_each(|it| app.key_up(&key(it)));
            let after = std::mem::replace(&mut app.camera, before);
            app.gliding = None;
            let has_turned = (before.yaw, before.pitch) != (after.yaw, after.pitch);
            (
                has_turned,
                after.distance / before.distance,
                app.studio.strokes().len(),
            )
        };
        let (has_turned, away, _) = dragged(&["v"]);
        assert!(!has_turned && away == 1.0);
        let (has_turned, away, _) = dragged(&["z"]);
        assert!(!has_turned && away < 0.95, "{away}");
        // On the skin too, and without leaving a mark.
        let (has_turned, _, strokes) = dragged(&["v", "z"]);
        assert!(has_turned && strokes == 0);
        // Let go of, they are out of the way.
        assert_eq!(dragged(&[]), (false, 1.0, 1));
    }

    #[test]
    fn a_held_key_sizes_the_brush_where_it_is() {
        let mut app = table();
        app.act(Action::Pick(Tool::Sculpt));
        let from = joint(&app, 1);
        let look = |app: &App| {
            (
                app.studio.brushes().width(),
                app.studio.brushes().strength(),
            )
        };
        let (width, strength) = look(&app);
        app.moved(from);
        app.key(Key::Character("c".into()));
        // It counts from where the pointer is once it moves.
        app.moved(from);
        app.moved(Point::new(from.x + 50.0, from.y));
        let (wider, same) = look(&app);
        assert!(wider > 1.1 * width && same == strength);
        app.moved(Point::new(from.x + 50.0, from.y + 40.0));
        assert!(look(&app).1 < strength && look(&app).0 == wider);
        assert_eq!((app.cursor.x, app.cursor.y), (from.x, from.y));
        app.key_up(&Key::Character("c".into()));
        app.moved(Point::new(from.x + 90.0, from.y));
        assert_eq!(look(&app).0, wider);
        assert_eq!(app.cursor.x, from.x + 90.0);
    }

    #[test]
    fn a_lock_of_hair_is_pulled_picked_bent_and_cut_with_the_mouse() {
        let mut app = table();
        let on_window = |app: &App, p: Vec3| {
            let [x, y] = app.camera.locate(p).map(f64::from);
            Point::new(600.0 + 900.0 * x, 450.0 - 900.0 * y)
        };
        let places = |app: &App, i: usize| app.studio.locks_of_hair()[0].points()[i].0;
        app.act(Action::Pick(Tool::Hair));
        let middle = on_window(&app, app.studio.handles()[1].position);
        let to = Point::new(middle.x + 80.0, middle.y + 90.0);
        drag(&mut app, middle, to);
        let count = app.studio.locks_of_hair().len();
        assert!(count > 0 && app.studio.has_lock());

        // Its last dot goes along, and the root stays.
        let (tip, root) = (places(&app, 15), places(&app, 0));
        let from = on_window(&app, tip);
        drag(&mut app, from, Point::new(from.x + 60.0, from.y));
        assert_eq!(app.studio.locks_of_hair().len(), count);
        assert!(places(&app, 15).distance(tip) > 0.01);
        assert!(places(&app, 0).distance(root) < 1e-3);

        // The comb takes all of it along, and so does Shift. Neither makes another.
        for shift in [false, true] {
            app.act(Action::Hair(match shift {
                true => HairWay::Pull,
                false => HairWay::Comb,
            }));
            app.set_modifiers(Modifiers {
                shift,
                ..Modifiers::default()
            });
            let tip = places(&app, 15);
            let from = on_window(&app, places(&app, 8));
            drag(&mut app, from, Point::new(from.x - 60.0, from.y));
            assert!(places(&app, 15).distance(tip) > 0.01);
            assert_eq!(app.studio.locks_of_hair().len(), count);
            assert!(!app.studio.has_lock());
            app.act(Action::Undo);
            assert!(places(&app, 15).distance(tip) < 1e-3);
        }
        app.set_modifiers(Modifiers::default());

        // A click beside it drops it, and one on it picks it again.
        app.act(Action::Pick(Tool::Hair));
        assert!(!app.studio.has_lock());
        let on_it = on_window(&app, places(&app, 8));
        drag(&mut app, on_it, on_it);
        assert!(app.studio.has_lock());
        assert_eq!(app.studio.locks_of_hair().len(), count);

        app.act(Action::Pick(Tool::Cut));
        let long = places(&app, 15).distance(root);
        drag(&mut app, on_it, on_it);
        assert!(places(&app, 15).distance(root) < 0.8 * long);
        app.act(Action::Undo);
        assert!((places(&app, 15).distance(root) - long).abs() < 1e-3);
    }

    #[test]
    fn posing_with_the_timeline_open_makes_keys() {
        let mut app = table();
        app.act(Action::Animate(true));
        assert_eq!(app.tool, Tool::Pose);
        let keys = |app: &App| app.desk().timeline.unwrap().keys;
        assert!(keys(&app).is_empty());
        app.act(Action::GoToFrame(20));
        let pull = |app: &mut App, x: f64| {
            let last = app.studio.handles().len() - 1;
            let at = joint(app, last);
            drag(app, at, Point::new(at.x + x, at.y + 30.0));
        };
        pull(&mut app, 90.0);
        assert_eq!(keys(&app), [0, 20]);
        let posed = app.studio.handles().to_vec();

        // The creature's own pose is still the one that it had.
        app.act(Action::GoToFrame(10));
        assert_ne!(app.studio.handles(), posed);
        app.act(Action::Pick(Tool::Sculpt));
        assert!(app.desk().timeline.is_none() && !app.studio.is_posed());
        app.act(Action::Animate(true));
        assert_eq!(app.desk().timeline.unwrap().frame, 10.0);

        app.act(Action::SlideKey {
            from: 20,
            to: 30,
            copies: false,
        });
        assert_eq!(keys(&app), [0, 30]);
        assert_eq!(app.studio.handles(), posed);
        app.act(Action::Undo);
        assert_eq!(keys(&app), [0, 20]);
        assert!(app.studio.is_on_stage());

        // It plays, and turning the view does not stop that. Delete takes a key and no limb.
        app.act(Action::GoToFrame(5));
        app.act(Action::Play);
        app.go_on_to(Instant::now() + Duration::from_millis(200));
        assert!(app.desk().timeline.unwrap().frame > 10.0);
        drag(&mut app, Point::new(600.0, 450.0), Point::new(700.0, 450.0));
        assert!(app.playing.is_some());
        assert_eq!(keys(&app), [0, 20]);
        app.act(Action::Play);
        assert!(app.playing.is_none() && app.studio.is_on_stage());
        let count = app.studio.handles().len();
        app.act(Action::GoToFrame(20));
        app.act(Action::Delete);
        assert_eq!(keys(&app), [0]);
        assert_eq!(app.studio.handles().len(), count);
        app.act(Action::Undo);
        app.act(Action::Undo);
        assert!(app.studio.moves().is_empty());
        app.act(Action::Animate(false));
        assert!(!app.studio.is_on_stage() && !app.studio.is_posed());
    }

    #[test]
    fn a_move_with_loose_flesh_shows_as_it_was_worked_out() {
        let mut app = table();
        app.studio.set_jiggle(0.6);
        app.studio.release_fat();
        app.act(Action::Animate(true));
        let next = |app: &mut App| app.go_on_to(Instant::now());
        let pull = |app: &mut App, x: f64| {
            let last = app.studio.handles().len() - 1;
            let at = joint(app, last);
            drag(app, at, Point::new(at.x + x, at.y + 30.0));
        };
        for (frame, x) in [(0, -90.0), (24, 90.0)] {
            app.act(Action::GoToFrame(frame));
            next(&mut app);
            pull(&mut app, x);
        }
        next(&mut app);
        assert_eq!(app.desk().timeline.unwrap().keys, [0, 24]);
        // It comes by itself, a moment after the hand lets go.
        let begun = Instant::now();
        while !app.studio.shows_take() {
            assert!(begun.elapsed() < Duration::from_secs(60));
            assert!(app.next_change(Instant::now()).is_some());
            std::thread::sleep(Duration::from_millis(5));
            next(&mut app);
        }

        app.act(Action::GoToFrame(12));
        assert!(app.studio.shows_take() && app.studio.flesh().drift().is_some());
        app.act(Action::Play);
        app.go_on_to(Instant::now() + Duration::from_millis(100));
        assert!(app.playing.is_some() && app.studio.shows_take());
        assert!(app.swung.is_none() && app.wobbled.is_none());

        // A tool that works on the creature itself gets it without any of that.
        app.act(Action::Pick(Tool::Sculpt));
        next(&mut app);
        assert!(!app.studio.shows_take() && app.studio.flesh().drift().is_none());
    }

    #[test]
    fn changing_the_body_with_the_timeline_open_leaves_its_own_pose_alone() {
        let mut app = table();
        app.act(Action::Animate(true));
        app.act(Action::GoToFrame(12));
        let last = app.studio.handles().len() - 1;
        let at = joint(&app, last);
        drag(&mut app, at, Point::new(at.x + 80.0, at.y));
        let posed = app.studio.handles()[last].position;
        app.act(Action::Mirror(true));
        app.act(Action::Height("3 m".into()));
        assert!(app.studio.is_on_stage());
        assert!(app.studio.handles()[last].position.distance(posed) < 1e-3);
        app.act(Action::Undo);
        assert!(app.studio.is_on_stage());
        app.act(Action::Animate(false));
        assert!(!app.studio.is_posed());
        assert_eq!(app.studio.moves().len(), 1);
    }

    #[test]
    fn a_window_with_room_starts_from_where_it_was_told_to() {
        let creature = Creature::demo();
        let mut camera = first_view(&creature.studio, false);
        camera.yaw = 2.0;
        camera.zoom(0.5);
        let mut app = start_in(None, creature, camera, true);
        app.give_own_place();
        let is = app.camera;
        assert_eq!((is.yaw, is.pitch), (camera.yaw, camera.pitch));
        assert!((is.distance / camera.distance - 1.0).abs() < 1e-4);
        let off = (is.target - camera.target).length();
        assert!(off < 1e-4 * camera.distance, "{off}");
    }
}
