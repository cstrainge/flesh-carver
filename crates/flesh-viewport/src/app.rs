//! The hand on the table: what every press, drag and key does.

use std::{
    cell::Cell,
    f32::consts::TAU,
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, TryRecvError, channel},
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use flesh_mesh::{Print, Size};

use crate::settings::FLOPPY;
use crate::studio::{Trimmed, WHOLE, Webbed};
use crate::{
    Anatomy, Axis, Brushes, Deed, Dial, Face, FacePart, Feature, Frame, Glide, Grip, Ground,
    HairWay, HungString, KnotKind, Light, Looks, Markers, MaskBrush, MuscleHold, OrbitCamera, Part,
    Pulled, Room, Strung, Studio, Tied, Tool, Turn, TurnGrip,
    commands::{self, Always, Hold, Keys, Sight},
    desk::{self, Action, Desk, FaceMark, Limits, Look, Saved, Spin, Spindle, Sun},
    engines,
    export::{self, Parcel, Settings, export},
    expressions,
    hand::{Bend, CursorIcon, Key, Modifiers, MouseButton, Pen, Point, Sheet},
    keymap::Keymap,
    prefabs::{self, Picture, Prefab},
    prefs::{Import, Prefs},
    recovery::{self, Answer, Keeper, Leftover, Work},
    shelf::{self, Creature},
    trip::Step,
    watch::Watch,
};
use flesh_creature::pieces;
use flesh_creature::{Clay, Draft, SaveError, Unit};
use flesh_kernel::{Brush, Follow, Form, JointId, Meeting, Sac, Stuff, Vec3, light, shown};

mod acts;
mod animate;
mod brushes;
#[cfg(test)]
mod clicks;
mod files;
mod finding;
mod keys;
mod opening;
mod plugs;
mod pointing;
mod portraits;
mod prefer;
mod pressing;
mod pulling;
mod reload;
mod showing;
mod trips;
mod turning;
#[cfg(test)]
mod typed;

use animate::{Animate, keeps_stage};
pub use opening::{Made, Progress};
use prefer::Before;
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
const BESIDE: f64 = 10.0;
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

const BENDING_STAYS: &str = "Something else in the creature's file sets how this bends.";
const TURNING_STAYS: &str = "Something else in the creature's file sets how this turns.";

/// How many steps a drag may take to get to where the hand is.
const SETTLING: u32 = 2;

/// How many commands the search remembers.
const RECENT: usize = 6;
/// How long a message stays.
const MESSAGE_SECONDS: u64 = 6;
/// The same for one that tells what became of something that took a while.
const RESULT_SECONDS: u64 = 30;
/// How long to wait before looking again at what is done on the side.
const WORK_CHECK: Duration = Duration::from_millis(500);
/// The same for whether there is anything to save.
const WRITE_CHECK: Duration = Duration::from_millis(50);
/// How long to wait before looking again whether new clay is done.
const CLAY_CHECK: Duration = Duration::from_millis(100);
/// What takes less than this may be done while the window waits.
const AT_ONCE: Duration = Duration::from_millis(4);
/// The same for a move that is being worked out.
const TAKE_CHECK: Duration = Duration::from_millis(50);
/// The same for what is being measured for the brush.
const SURVEY_CHECK: Duration = Duration::from_millis(15);
/// The same while a stroke waits for it.
const STROKE_CHECK: Duration = Duration::from_millis(4);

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
    /// The project of a game to send the creature to, from now on.
    Project(PathBuf),
    /// Where an engine itself is.
    Engine(engines::EngineKind, PathBuf),
    /// Where to make a new project for the creature.
    NewProject(engines::EngineKind, PathBuf),
    /// Where a limb is kept as a piece.
    Piece(PathBuf),
    /// Where the creature is kept to start others from.
    Body(PathBuf),
    /// An export is done, or went wrong.
    Exported(String),
    /// Where to write the preferences, and whether with the folders on this computer.
    PrefsTo {
        path: PathBuf,
        is_whole: bool,
    },
    /// A file with preferences.
    PrefsFrom(PathBuf),
    /// Something may have written to the creature's file.
    Touched,
    /// The picture of a file is done.
    /// The pictures of these files.
    Drawn(Vec<(PathBuf, Picture)>),
    /// A creature is ready for the table.
    Made(Made),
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

/// What a dialog asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wants {
    Open,
    Save,
    Folder,
}

/// Something that the app cannot do by itself. What comes of it goes to [`App::pick_up`].
pub enum Errand {
    /// Asks for a file.
    File {
        dialog: Box<rfd::AsyncFileDialog>,
        wants: Wants,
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
pub fn start(creature: Creature, camera: OrbitCamera) -> App {
    start_with(recovery::folder(), creature, camera)
}

fn start_with(folder: Option<PathBuf>, mut creature: Creature, camera: OrbitCamera) -> App {
    // There is nothing wrong with the sample itself. It is there in place of another file.
    let problem = creature.notices.pop_if(|_| creature.is_sample);
    // It shows once it is whole. The window opens without waiting for that.
    let stand_in = Creature {
        studio: opening::stand_in(),
        path: creature.path.clone(),
        is_new: creature.is_new,
        notices: Vec::new(),
        is_sample: creature.is_sample,
    };
    let mut app = start_in(folder, stand_in, camera, false);
    app.is_bare = true;
    app.finish_first(creature);
    if let Some(problem) = problem {
        // For as long as it takes to be read. It goes once something is picked.
        app.message = Some((problem, app.now() + Duration::from_secs(600)));
    }
    app
}

/// The same, with another folder for the copies that outlive a crash, or none at all.
pub fn start_in(
    folder: Option<PathBuf>,
    creature: Creature,
    camera: OrbitCamera,
    show_bones: bool,
) -> App {
    let is_asking = creature.is_sample;
    // Without a folder nothing of the person's own is read or written.
    let mut prefs = Prefs::in_folder(folder.as_deref().and_then(Path::parent));
    let choices = prefs.choices();
    let mut notices = creature.notices;
    notices.extend(prefs.trouble());
    let camera = between_panels(camera);
    let mut app = App {
        plugins: plugs::Plugins::default(),
        under_pointer: Cell::new(None),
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
        has_looked: false,
        is_watched: Arc::new(AtomicBool::new(true)),
        portrait: Default::default(),
        opening: None,
        openings: 0,
        waits_for_picture: false,
        is_bare: false,
        spare: None,
        is_unseen: false,
        is_sample: is_asking,
        prefabs: if is_asking {
            prefabs::all(false)
        } else {
            Vec::new()
        },
        tool: first_tool(creature.is_new && !creature.is_sample),
        studio: creature.studio,
        path: creature.path,
        is_new: creature.is_new,
        notices,
        home: camera,
        camera,
        looks: Looks::default(),
        spot: None,
        turn: None,
        gliding: None,
        ground: None,
        tall: None,
        tall_took: Duration::ZERO,
        measuring: None,
        measures_again: false,
        shows_ground: choices.ground,
        shows_help: choices.hints,
        keymap: choices.keymap,
        prefs,
        before: Vec::new(),
        has_new_panels: false,
        import: None,
        sight: None,
        has_help_open: false,
        parked: None,
        aim: None,
        bone_strength: choices.bones,
        clay: choices.clay,
        show_bones,
        lit_bone: None,
        limb_follows: true,
        has_pen: false,
        touched: None,
        modifiers: Modifiers::default(),
        pressed_keys: Modifiers::default(),
        latched: Modifiers::default(),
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
        bends: None,
        bent_at: None,
        grip: None,
        limit: None,
        face: None,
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
        writing: None,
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
            for_unreal: false,
            side: export::NORMAL,
        },
        asks_to_export: false,
        works: Vec::new(),
        working: None,
        sending: Arc::default(),
        recent: Vec::new(),
        changed: false,
    };
    if let Some(missing) = app.missing() {
        app.say(missing);
    }
    app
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

/// How much further away the view has to be so that its sides show as much as its height does.
fn narrowness(sheet: Sheet) -> f32 {
    let [width, height] = sheet.size.map(|side| side.max(1) as f32);
    (height / width).max(1.0)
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
    /// Whatever a plugin's tool does.
    Plug,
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
#[derive(Clone)]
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
    /// The color of clay that nobody has painted.
    Clay,
    Floor,
}

/// How often to look whether scales are ready to put on.
const LAYING: Duration = Duration::from_millis(60);
/// How often to look whether hair lies on the body again.
const COMBING: Duration = Duration::from_millis(30);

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
    plugins: plugs::Plugins,
    /// From where the pointer was last followed to the skin, which way, and where it hit.
    /// The window asks many times for each picture, and finding out takes a while.
    under_pointer: Cell<Option<([Vec3; 2], Option<Vec3>)>>,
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
    /// Whether somebody is looking for their pictures, or drawing one.
    is_drawing: bool,
    /// Whether those that were kept have been looked for.
    has_looked: bool,
    /// Whether somebody still waits for the picture that is being drawn.
    is_watched: Arc<AtomicBool>,
    portrait: portraits::Portrait,
    /// The creature that is on its way to the table.
    opening: Option<opening::Opening>,
    /// How many there were.
    openings: usize,
    /// Whether the window says when a new creature shows.
    waits_for_picture: bool,
    /// Whether what is on the table only stands in for a creature, and must not show.
    is_bare: bool,
    /// The sample arm, ready before anybody picks it. It is only on the table once somebody does.
    spare: Option<Box<Creature>>,
    /// Whether the window has not shown it yet.
    is_unseen: bool,
    /// Whether it is the sample arm, or another ready body.
    is_sample: bool,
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
    /// How long it took to find that out.
    tall_took: Duration,
    /// How tall it is by now, once that is known.
    measuring: Option<Receiver<f32>>,
    /// Whether something has changed since that began.
    measures_again: bool,
    shows_ground: bool,
    shows_help: bool,
    has_help_open: bool,
    /// What the artist changed about the keys.
    keymap: Keymap,
    prefs: Prefs,
    /// What the preferences were before each change, the last one at the end.
    before: Vec<Before>,
    /// Whether an import or undo changed what is open in the window, which it has to follow.
    has_new_panels: bool,
    /// A file with preferences that waits for a yes.
    import: Option<Import>,
    /// What the last key wants to show.
    sight: Option<Sight>,
    /// Where the light stays, or `None` while it goes along with the view.
    parked: Option<Light>,
    /// The light being moved.
    aim: Option<Aim>,
    tool: Tool,
    show_bones: bool,
    /// How strongly the bones cover what is behind them.
    bone_strength: f32,
    /// The color of clay that nobody has painted, as on the screen.
    clay: [u8; 3],
    /// The bone under the pointer.
    lit_bone: Option<flesh_kernel::BoneLine>,
    limb_follows: bool,
    has_pen: bool,
    /// The joint that was taken hold of last, by name.
    touched: Option<String>,
    /// What a drag goes by: the keys that are down, and those that were clicked.
    modifiers: Modifiers,
    pressed_keys: Modifiers,
    latched: Modifiers,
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
    /// The bone whose dot for bending it is under the pointer, by the joint it ends at.
    bends: Option<usize>,
    /// The bone that was last taken by that dot, and when.
    bent_at: Option<(usize, Instant)>,
    /// The part of the gizmo in hand, or the one a click would grab.
    grip: Option<Grip>,
    /// The mark on a joint's limits in hand, or the one a click would grab.
    limit: Option<TurnGrip>,
    /// The part of the face in hand, or the one a drag with Pose would open.
    face: Option<FacePart>,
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
    /// That on its way: what the files would hold.
    writing: Option<Receiver<[String; 2]>>,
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
    /// What is being done on the side, and what to show about it.
    works: Vec<Weak<files::Work>>,
    working: Option<String>,
    /// Something else holds this too while a creature is on its way to a game.
    sending: Arc<()>,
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

    /// The same for something that nobody was waiting for in front of the screen.
    fn say_result(&mut self, message: String) {
        self.say(message);
        let until = self.now() + Duration::from_secs(RESULT_SECONDS);
        self.message = self.message.take().map(|(message, _)| (message, until));
    }

    /// Whether the creature is in the middle of a movement.
    fn is_busy(&self) -> bool {
        self.drag.is_some()
            || self.is_plugin_at_work()
            || self.tuning.is_some()
            || self.playing.is_some()
            || self.swung.is_some()
            || self.wobbled.is_some()
    }

    /// Works out whether there is anything to save, once the hand is still.
    fn check_unsaved(&mut self) {
        self.is_unchecked |= self.changed;
        let written = self.writing.as_ref().map(Receiver::try_recv);
        match written {
            Some(Err(TryRecvError::Empty)) => return,
            Some(Err(TryRecvError::Disconnected)) => return self.check_unsaved_now(),
            Some(Ok(texts)) => {
                self.writing = None;
                let draft = self.studio.unsaved_in(Some(texts));
                self.redraw();
                self.note_unsaved(draft);
            }
            None => {}
        }
        if !self.is_unchecked || self.is_busy() {
            return;
        }
        if self.studio.is_hurrying() && !self.is_on_trip() {
            self.is_unchecked = false;
            self.writing = self.studio.write_aside();
            if self.writing.is_some() {
                return;
            }
        }
        self.check_unsaved_now();
    }

    /// The same without waiting for anything. Closing asks the creature itself.
    fn check_unsaved_now(&mut self) {
        self.writing = None;
        self.is_unchecked = false;
        let draft = self.studio.unsaved();
        self.note_unsaved(draft);
    }

    fn note_unsaved(&mut self, draft: Option<Draft>) {
        self.hear_edit(draft.as_ref());
        self.is_unsaved = draft.is_some();
        let path = self.path.as_ref();
        self.keeper.keep(draft.zip(path).map(|(draft, path)| Work {
            path: path.clone(),
            is_new: self.is_new,
            draft,
        }));
        self.keep_portrait();
    }

    /// Goes on to this moment. Call it before drawing.
    pub fn go_on_to(&mut self, now: Instant) {
        self.go_on_with_hand(now);
        self.under_pointer.set(None);
    }

    fn go_on_with_hand(&mut self, now: Instant) {
        self.under_pointer.set(None);
        // This goes by the real clock, because no trip has it.
        self.tend_opening(now);
        let now = self.hear_image(now);
        self.follow_trail();
        if self
            .message
            .as_ref()
            .is_some_and(|(_, until)| *until <= now)
        {
            self.message = None;
        }
        self.works.retain(|work| work.strong_count() > 0);
        let work = self.works.last().and_then(Weak::upgrade);
        self.working = work.map(|work| work.told(now));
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
        self.changed |= self.studio.tend_weight();
        self.glide(now);
        self.swing(now);
        self.tend_plugs();
        self.changed |= self.studio.change_hide();
        self.changed |= self.studio.tend_hair();
        self.changed |= self.studio.tend_clay();
        if self.trail.len() < 2 {
            // The hand is still, so what the brush owes has time to come.
            self.changed |= self.studio.follow_stroke();
        }
        self.changed |= self.studio.tend_tint();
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
        let mut actions = actions;
        if self.is_opening() {
            actions.retain(Action::goes_elsewhere);
        }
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

    /// Where the pointer is on the skin. The skin may have changed since it was asked last if
    /// anything was done in between, but not later than the next step.
    fn skin_under_pointer(&self) -> Option<Vec3> {
        let from = [self.camera.eye(), self.ray(self.cursor)];
        if let Some((last, hit)) = self.under_pointer.get()
            && last == from
        {
            return hit;
        }
        let hit = self.studio.seen().raycast(from[0], from[1]);
        self.under_pointer.set(Some((from, hit)));
        hit
    }

    /// Finds out how tall the creature is by now. One with many muscles takes so long that the
    /// window would stop each time the hand lets go, so that is done on the side.
    fn measure(&mut self) {
        if self.tall_took < AT_ONCE || self.is_on_trip() {
            self.tall = None;
            self.measuring = None;
            return;
        }
        if self.measuring.is_some() {
            self.measures_again = true;
            return;
        }
        let (send, tall) = channel();
        let measure = self.studio.measure_height();
        // Nobody waits for it any more if there is another creature by then.
        std::thread::spawn(move || send.send(measure()));
        self.measuring = Some(tall);
    }

    /// What to draw, and whether nothing moves.
    pub fn frame(&mut self) -> (Frame, bool) {
        self.hear_thought();
        if let Some(why) = self.studio.take_astray() {
            self.say(format!("{why}, so this went on the plain creature."));
        }
        let selected = self.selected();
        if self.studio.set_clay(crate::base_clay::linear(self.clay)) {
            self.changed = true;
        }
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
            self.measure();
        }
        if let Some(measuring) = &self.measuring {
            match measuring.try_recv() {
                Ok(tall) => {
                    self.tall = Some(tall);
                    self.measuring = None;
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.measuring = None,
            }
            if self.measuring.is_none() && std::mem::take(&mut self.measures_again) {
                self.measure();
            }
        }
        if self.tall.is_none() {
            let start = Instant::now();
            self.tall = Some(self.studio.sculpted_height());
            self.tall_took = start.elapsed();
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
        if has_changed {
            self.portrait.forget();
        }
        has_changed.then_some(&self.studio)
    }

    /// When to draw again if nothing happens until then.
    pub fn next_change(&mut self, now: Instant) -> Option<Instant> {
        let is_moving = self.playing.is_some()
            || self.swung.is_some()
            || self.wobbled.is_some()
            || self.gliding.is_some()
            || self.studio.is_stroke_behind() && !self.studio.is_stroke_waiting();
        let message_ends = self.message.as_ref().map(|(_, until)| *until);
        let written = self.writing.is_some().then(|| now + WRITE_CHECK);
        let clay_comes =
            (self.studio.is_remaking() || self.studio.is_tinting()).then(|| now + CLAY_CHECK);
        let tall_comes = self.measuring.is_some().then(|| now + CLAY_CHECK);
        let survey_comes = self.studio.tend_surveys().then(|| now + SURVEY_CHECK);
        let stroke_goes_on = self.studio.is_stroke_waiting().then(|| now + STROKE_CHECK);
        let take_comes = self.studio.take_done().map(|_| now + TAKE_CHECK);
        let laid = self.studio.is_laying().then(|| now + LAYING);
        let combed = self.studio.is_hair_behind().then(|| now + COMBING);
        let work_goes_on = (!self.works.is_empty()).then(|| now + WORK_CHECK);
        let moves = is_moving.then_some(now);
        moves
            .into_iter()
            .chain(message_ends)
            .chain(clay_comes)
            .chain(tall_comes)
            .chain(written)
            .chain(survey_comes)
            .chain(stroke_goes_on)
            .chain(laid)
            .chain(combed)
            .chain(take_comes)
            .chain(self.next_opening(now))
            .chain(work_goes_on)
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
        // What was all in sight stays in sight when a panel makes the view narrow, and comes
        // back as it was. Who works on a detail keeps it at its size.
        let by = narrowness(sheet) / narrowness(self.sheet);
        if self.has_own_place && by != 1.0 && !self.is_close() && self.drag.is_none() {
            self.camera.distance *= by;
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
            let distance = camera.distance * narrowness(self.sheet);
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
        // It is about what was done before, and may not be true any more.
        self.message = None;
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
            // Toward what is under the pointer, or it would leave the window.
            let point = self.under_pointer();
            self.camera.focus(point);
            self.camera.zoom_to(amount, point);
        }
    }

    /// What is under the pointer. Beside the creature that is a place as far away as the
    /// creature is there. The camera's target will not do, because it can be far behind the
    /// creature, and then a small step from there is a leap for the creature.
    fn under_pointer(&self) -> Vec3 {
        let [x, y] = self.place(self.cursor);
        let (eye, ray) = (self.camera.eye(), self.camera.ray(x, y));
        let flesh = self.studio.seen();
        flesh.raycast(eye, ray).unwrap_or_else(|| {
            let far = (flesh.closest_on_ray(eye, ray) - eye).dot(ray);
            // It can be behind the camera too.
            eye + ray * far.max(flesh.distance(eye).value).max(0.02)
        })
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

    pub(super) fn drag(app: &mut App, from: Point, to: Point) {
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

    pub fn command(app: &mut App, key: &str) {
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

    /// Chloë clicked on a lower jaw and nothing told them how to open it.
    #[test]
    fn a_jaw_shows_how_it_opens() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../models/crocodile.flesh");
        let creature = Creature::open(std::path::Path::new(path), &[]).unwrap();
        let camera = first_view(&creature.studio, false);
        let mut app = start_in(None, creature, camera, false);
        app.set_sheet(Sheet {
            size: [1200, 800],
            scale: 1.0,
        });
        app.act(Action::Pick(Tool::Pose));
        let open = |app: &App| app.desk().face_dials[0].value;
        assert_eq!(
            app.desk().face_dials.len(),
            2,
            "one for the jaw, one for the lids"
        );
        assert_eq!(open(&app), 0.0);

        for (text, label) in [
            ("open the mouth", "Open the jaw"),
            ("open the jaw", "Open the jaw"),
            ("open jaw", "Open the jaw"),
            ("jaw", "Pose: Jaw"),
            ("shut the jaw", "Shut the jaw"),
        ] {
            let list = crate::commands::all(&app.desk());
            let found = crate::find::find(&list, text, &[]);
            assert_eq!(found[0].command.label, label, "for {text:?}");
        }
        // These are the names of expressions too.
        for (text, label) in [
            ("close mouth", "Shut the jaw"),
            ("blink", "Shut the eyelids"),
        ] {
            let list = crate::commands::all(&app.desk());
            let found = crate::find::find(&list, text, &[]);
            let first: Vec<_> = found.iter().take(3).map(|it| &*it.command.label).collect();
            assert!(first.contains(&label), "for {text:?}: {first:?}");
        }

        // On the left of the lower jaw, a little below the middle of the lip.
        let head = app.studio.flesh().heads()[0].posed;
        let lip = app.studio.flesh().heads()[0].lower_lip();
        let on_jaw = lip[8] - head.turn * Vec3::Y * (0.03 * head.length);
        app.camera.target = on_jaw;
        app.act(Action::Face(Face::Left));
        let mut now = Instant::now();
        for _ in 0..60 {
            now += Duration::from_millis(30);
            app.go_on_to(now);
        }
        app.camera.target = on_jaw;
        app.camera.distance = 3.0 * head.length;
        // It is in the middle of the view.
        let (x, y) = (600.0, 400.0);
        app.moved(Point::new(x, y));
        app.go_on_to(now);
        let face = app.desk().face.expect("the pointer is on the jaw");
        assert!(matches!(face.part, FacePart::Jaw(_)));
        assert!(face.edge.len() > 10 && face.way.len() > 10);
        assert!(crate::help::help(&app.desk()).now.contains("lower jaw"));

        app.button(MouseButton::Left, true);
        app.button(MouseButton::Left, false);
        assert_eq!(open(&app), 0.0);
        assert!(app.message().unwrap().contains("Drag the jaw"));

        app.button(MouseButton::Left, true);
        for step in 1..=6 {
            app.moved(Point::new(x, y + 20.0 * f64::from(step)));
            now += Duration::from_millis(30);
            app.go_on_to(now);
        }
        app.button(MouseButton::Left, false);
        assert!(open(&app) > 0.1, "{}", open(&app));
        app.act(Action::Undo);
        assert_eq!(open(&app), 0.0);

        app.act(Action::OpenFaces {
            jaws: true,
            open: true,
        });
        assert!(open(&app) > 0.5);
        app.act(Action::OpenFaces {
            jaws: true,
            open: false,
        });
        assert_eq!(open(&app), 0.0);
        app.act(Action::OpenFace(0, 0.3));
        app.act(Action::OpenFace(0, 0.4));
        app.finish_tuning();
        assert!((open(&app) - 0.4).abs() < 1e-3);
        app.act(Action::Undo);
        assert_eq!(open(&app), 0.0);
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
    fn only_with_the_key_does_a_drag_pull_out_a_piece() {
        let mut app = table();
        app.act(Action::Pick(Tool::Fan));
        app.studio.set_piece("claw");
        let texts = |app: &App| app.studio.contents().unwrap();
        let before = texts(&app);
        let chest = joint(&app, 1);
        let skin = Point::new(chest.x - 60.0, chest.y - 40.0);
        let out = Point::new(skin.x - 160.0, skin.y - 120.0);
        for to in [out, skin] {
            drag(&mut app, skin, to);
            assert_eq!(texts(&app), before);
            assert!(
                app.message
                    .take()
                    .is_some_and(|(text, _)| text.contains("claw"))
            );
        }
        assert_eq!(app.pointer, CursorIcon::Default);
        let joints = app.studio.handles().len();
        drag_new(&mut app, skin, out);
        let made = app.studio.handles().len();
        assert!(made > joints);
        // On that claw a drag without the key only bends or moves it.
        let on_it = joint(&app, made - 1);
        drag(&mut app, on_it, Point::new(on_it.x, on_it.y - 30.0));
        assert_eq!(app.studio.handles().len(), made);

        for feature in [Feature::Eye, Feature::Mouth] {
            app.act(Action::Feature(feature));
            let before = texts(&app);
            drag(&mut app, skin, skin);
            assert_eq!(texts(&app), before);
            assert!(app.message.take().is_some());
        }
        app.act(Action::Feature(Feature::Eye));
        let eyes = app.studio.armature().eyes().len();
        drag_new(&mut app, skin, skin);
        assert!(app.studio.armature().eyes().len() > eyes);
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

    /// Clicks on the flesh of a finger, which picks all of it. Returns where that was.
    fn pick_index(app: &mut App) -> Point {
        app.act(Action::Pick(Tool::Select));
        let bone = &app.studio.flesh().part("index.1").unwrap().posed;
        let (start, end) = (bone.start(), bone.end());
        app.camera.target = start;
        app.camera.distance = 0.6;
        let on = spot(app, start.midpoint(end));
        drag(app, on, on);
        assert!(app.is_whole && app.limb_in_hand().is_some());
        on
    }

    #[test]
    fn a_picked_limb_goes_along_by_its_flesh_and_escape_puts_it_back() {
        let mut app = palm();
        let root = |app: &App| app.studio.flesh().part("index.1").unwrap().posed.start();
        let on = pick_index(&mut app);
        let (before, edits, view) = (root(&app), app.studio.place(), app.camera.yaw);
        assert!(app.held_limb_under_cursor().is_some());
        // Another click changes nothing.
        drag(&mut app, on, on);
        assert_eq!(app.studio.place(), edits);
        assert!(app.limb_in_hand().is_some());
        let to = Point::new(on.x + 25.0, on.y + 15.0);
        drag(&mut app, on, to);
        assert_ne!(app.studio.place(), edits);
        assert_eq!(app.camera.yaw, view);
        assert!(root(&app).distance(before) > 1e-3);
        app.act(Action::Undo);
        assert!(root(&app).distance(before) < 1e-5);

        app.moved(on);
        app.go_on_to(Instant::now());
        app.button(MouseButton::Left, true);
        app.moved(to);
        app.go_on_to(Instant::now());
        assert!(root(&app).distance(before) > 1e-3);
        app.key(Key::Escape);
        assert!(app.drag.is_none());
        assert!(root(&app).distance(before) < 1e-5);
        assert_eq!(app.studio.place(), edits);
        app.moved(on);
        app.go_on_to(Instant::now());
        app.button(MouseButton::Left, false);
        assert!(root(&app).distance(before) < 1e-5);
        assert_eq!(app.studio.place(), edits);
    }

    #[test]
    fn a_picked_joint_goes_along_by_the_flesh_around_it() {
        let mut app = palm();
        let place = |app: &App| app.studio.flesh().part("index.1").unwrap().posed.end();
        pick_index(&mut app);
        let bone = &app.studio.flesh().part("index.1").unwrap().posed;
        // Neither on the joint nor on the dot in the middle that adds one.
        let near = bone.start().lerp(bone.end(), 0.73);
        let on = spot(&app, near);
        app.pick_part(Some(Part::Joint("index.1".into())));
        app.moved(on);
        app.go_on_to(Instant::now());
        assert!(app.joint_under_cursor().is_none(), "beside the joint");
        assert!(app.held_joint_under_cursor().is_some());
        assert_eq!(app.pointer, CursorIcon::Move);
        let (before, edits, view) = (place(&app), app.studio.place(), app.camera.yaw);
        let to = Point::new(on.x + 25.0, on.y + 15.0);
        drag(&mut app, on, to);
        assert_eq!(app.camera.yaw, view);
        assert!(place(&app).distance(before) > 1e-3);
        assert_eq!(app.selected.as_deref(), Some("index.1"));
        app.act(Action::Undo);
        assert_eq!(app.studio.place(), edits);
        // A click there still picks the whole finger.
        drag(&mut app, on, on);
        assert!(app.is_whole && app.limb_in_hand().is_some());
        assert_eq!(app.studio.place(), edits);
    }

    #[test]
    fn shift_adds_a_joint_of_the_body_by_its_flesh() {
        let mut app = palm();
        pick_index(&mut app);
        let bone = &app.studio.flesh().part("arm.1").unwrap().posed;
        let (start, end) = (bone.start(), bone.end());
        app.camera.target = start;
        app.camera.distance = 2.0;
        let on = spot(&app, start.lerp(end, 0.4));
        app.moved(on);
        assert!(app.joint_under_cursor().is_none());
        app.set_modifiers(Modifiers {
            shift: true,
            ..Modifiers::default()
        });
        drag(&mut app, on, on);
        let parts = app.studio.group().to_vec();
        assert_eq!(parts.len(), 2, "{parts:?}");
        assert!(matches!(&parts[1], Part::Joint(name) if name.starts_with("arm.")));
        // Once more takes it out again.
        drag(&mut app, on, on);
        assert!(app.is_whole && app.limb_in_hand().is_some());
    }

    #[test]
    fn delete_takes_what_is_picked_and_not_what_is_under_the_pointer() {
        let mut app = padded_thumb();
        let name = app.studio.muscles()[0].clone();
        let line = app.studio.strap_line(&name);
        let on = spot(&app, line[line.len() / 2]);
        app.act(Action::Pick(Tool::Select));
        app.pick_part(Some(Part::Limb("pinky.0".into())));
        let camera = app.camera;
        app.moved(on);
        app.go_on_to(Instant::now());
        app.act(Action::Delete);
        let has = |app: &App, joint: &str| app.studio.armature().find(joint).is_some();
        let has_muscle = |app: &App| {
            let mut straps = app.studio.armature().straps().iter();
            straps.any(|strap| strap.name == name)
        };
        assert!(!has(&app, "pinky.1") && has_muscle(&app));
        // With nothing picked, the pointer says what goes.
        app.pick_part(None);
        app.camera = camera;
        app.moved(on);
        app.go_on_to(Instant::now());
        app.act(Action::Delete);
        assert!(!has_muscle(&app) && has(&app, "thumb.1"));
    }

    #[test]
    fn a_muscle_beside_the_picked_parts_is_taken_at_once() {
        let mut app = padded_thumb();
        let name = app.studio.muscles()[0].clone();
        let line = app.studio.strap_line(&name);
        let on = spot(&app, line[line.len() / 2]);
        app.act(Action::Pick(Tool::Select));
        app.pick_part(None);
        let [pinky, ring] = ["pinky.0", "ring.0"].map(|limb| Part::Limb(limb.into()));
        app.studio.toggle_part(pinky, Some(ring));
        assert_eq!(app.studio.group().len(), 2);
        let view = app.camera.yaw;
        drag(&mut app, on, Point::new(on.x + 12.0, on.y));
        assert!(app.studio.group().is_empty());
        assert_eq!(app.studio.muscles(), [name]);
        assert_eq!(app.camera.yaw, view);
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
        // Nothing selected leaves nothing about a selection in the panel.
        app.act(Action::Deselect);
        assert_eq!(offer(&app), ["Release 3 linked"]);
        let groups = crate::settings::groups(&app.desk());
        let about = crate::settings::About::Selected;
        assert!(groups.iter().all(|group| group.about != about));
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
        check_small_drags(padded_thumb());
    }

    #[test]
    fn a_sunk_muscle_can_still_be_grabbed() {
        let mut app = padded_thumb();
        let name = app.studio.muscles()[0].clone();
        app.studio.set_strap_dial(2, 1.0);
        app.studio.finish_strap_dial();
        let mut straps = app.studio.armature().straps().iter();
        assert_eq!(straps.find(|strap| strap.name == name).unwrap().deep, 1.0);
        // A click on the skin over it picks it.
        let belly = app.studio.knots();
        let belly = belly
            .iter()
            .find(|knot| matches!(knot.kind, KnotKind::Bulge(_)));
        let at = spot(&app, belly.unwrap().at);
        app.act(Action::Pick(Tool::Select));
        app.studio.deselect();
        assert!(app.studio.muscles().is_empty());
        drag(&mut app, at, at);
        assert_eq!(app.studio.muscles(), [name]);
        app.act(Action::Pick(Tool::Muscle));
        check_small_drags(app);
    }

    fn check_small_drags(mut app: App) {
        const SIDE: f32 = 900.0;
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
    fn a_limb_on_a_locked_bone_is_picked_like_any_other() {
        let mut app = palm();
        app.act(Action::Pick(Tool::Select));
        let host = app.studio.armature().find("thumb.0").unwrap();
        let host = app.studio.armature().parent_of(host).unwrap();
        assert!(app.studio.armature().is_locked(host));
        let bone = &app.studio.flesh().part("thumb.1").unwrap().posed;
        let middle = bone.start().midpoint(bone.end());
        app.camera.target = middle;
        app.camera.distance = 0.6;
        let on = spot(&app, middle);
        drag(&mut app, on, on);
        let limb = app.limb_in_hand().filter(|_| app.is_whole).unwrap();
        assert_eq!(app.studio.armature().name(limb), "thumb.0");

        // Its sizes are lengths, and it gets thicker without its lock or its palm changing.
        let groups = crate::settings::groups(&app.desk());
        let slides = groups.iter().flat_map(|group| &group.settings);
        let slides = slides.filter_map(|setting| match setting {
            crate::settings::Setting::Slide(slide) => Some((&*slide.label, slide.says.as_deref())),
            _ => None,
        });
        let sizes: Vec<_> = slides.filter(|(_, says)| says.is_some()).collect();
        assert_eq!(sizes.len(), 4, "{sizes:?}");
        assert_eq!(sizes[0].0, "Length");
        assert!(
            sizes.iter().all(|(_, says)| says.unwrap().ends_with(" mm")),
            "{sizes:?}"
        );
        let radius = |app: &App, name: &str| {
            let body = app.studio.armature();
            body.joint_at_rest(body.find(name).unwrap()).radius
        };
        let was = ["thumb.1", "hand.1"].map(|name| radius(&app, name));
        let thick = app.studio.whole_limb_dials(limb)[1].value;
        app.act(Action::Dial(1, 1.2 * thick));
        let now = ["thumb.1", "hand.1"].map(|name| radius(&app, name));
        assert!(
            (now[0] / was[0] - 1.2).abs() < 0.01 && now[1] == was[1],
            "{was:?} {now:?}"
        );
        assert!(app.studio.armature().is_locked(host));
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

    /// Every tool that shapes or paints the skin takes hold right beside a thin finger too, the
    /// pointer says so before, and a bit further out the view turns.
    #[test]
    fn beside_the_edge_the_pointer_tells_what_a_drag_does() {
        let tools = [
            (Tool::Sculpt, 1.0),
            (Tool::Sculpt, 2.5),
            (Tool::Scar, 1.0),
            (Tool::Mask, 1.0),
            (Tool::Shape, 2.5),
            (Tool::Pose, 1.0),
        ];
        let mut wrong = Vec::new();
        for (tool, closeness) in tools {
            let mut app = palm();
            app.act(Action::Pick(tool));
            app.camera.target = app.studio.flesh().part("index.1").unwrap().posed.start();
            app.camera.distance = 0.6 * closeness;
            let bone = &app.studio.flesh().part("index.1").unwrap().posed;
            let at = spot(&app, bone.start().midpoint(bone.end()));
            let skin = |app: &mut App, x: f64| {
                app.cursor = Point::new(x, at.y);
                app.aside = [0.0; 2];
                app.is_on_skin()
            };
            let mut edges = Vec::new();
            for x in 1..app.sheet.size[0] {
                let x = f64::from(x);
                if skin(&mut app, x) && !skin(&mut app, x - 1.0) {
                    edges.push(x);
                }
            }
            let edge = edges[0];
            for (beside, takes) in [(2.0, true), (6.0, true), (9.0, true), (25.0, false)] {
                let look = app.camera;
                let from = Point::new(edge - beside, at.y);
                app.moved(from);
                app.go_on_to(Instant::now());
                let hand = app.pointer;
                if matches!(tool, Tool::Sculpt | Tool::Mask) {
                    assert_eq!(app.desk().ring.is_some(), takes, "{beside} beside");
                }
                drag(&mut app, from, Point::new(from.x - 30.0, from.y - 10.0));
                let turns = app.camera != look;
                if turns == takes || turns != (hand == CursorIcon::Grab) {
                    let name = tool.card().label;
                    wrong.push(format!(
                        "{name}, {beside} beside, {closeness} times as far: turns {turns}, {hand:?}"
                    ));
                }
                app.camera = look;
                while app.studio.can_undo() {
                    command(&mut app, "z");
                }
            }
        }
        assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
    }

    /// However it got there, and wherever the pointer is.
    #[test]
    fn a_notch_of_the_wheel_is_never_a_leap() {
        let size = |app: &App| {
            let handles = app.studio.handles().iter();
            let at: Vec<_> = handles.map(|h| app.camera.locate(h.position)).collect();
            let wide = |axis: usize| {
                let along = at.iter().map(|at| at[axis]);
                let [least, most] = [
                    along.clone().fold(f32::MAX, f32::min),
                    along.fold(f32::MIN, f32::max),
                ];
                most - least
            };
            wide(0).hypot(wide(1))
        };
        for far in [0.3, 1.0, 5.0] {
            let mut app = palm();
            // Looking at something far behind the creature, or in front of it.
            let (eye, forward) = (app.camera.eye(), app.camera.axes()[2]);
            app.camera.distance *= far;
            app.camera.target = eye + forward * app.camera.distance;
            let mut before = size(&app);
            for (x, y) in [(150.0, 150.0), (600.0, 450.0), (900.0, 700.0)] {
                app.moved(Point::new(x, y));
                for _ in 0..4 {
                    app.wheel([0.0, -0.12]);
                    let after = size(&app);
                    let by = after / before;
                    assert!((0.82..0.93).contains(&by), "{far}, {x}: {by}");
                    before = after;
                }
            }
        }
    }

    /// The wheel and drags of the view go by what the hand did, not by how long that took.
    #[test]
    fn slow_pictures_do_not_change_how_far_the_view_goes() {
        let ways = [0, 16, 500].map(|wait| {
            let mut app = palm();
            let mut now = Instant::now();
            let mut draw = |app: &mut App| {
                // At zero nothing is drawn until everything has arrived.
                if wait > 0 {
                    now += Duration::from_millis(wait);
                    app.go_on_to(now);
                }
            };
            for button in [MouseButton::Right, MouseButton::Middle] {
                app.moved(Point::new(500.0, 400.0));
                draw(&mut app);
                app.button(button, true);
                for step in 1..=5 {
                    let along = 20.0 * f64::from(step);
                    app.moved(Point::new(500.0 + along, 400.0 - 0.5 * along));
                    draw(&mut app);
                }
                app.button(button, false);
                for _ in 0..3 {
                    app.wheel([0.0, 0.12]);
                    draw(&mut app);
                }
            }
            app.camera
        });
        assert_eq!(ways[0], ways[1]);
        assert_eq!(ways[1], ways[2]);
    }

    /// Finding out whether there is something to save takes long for a big creature, so it
    /// happens on the side. That may show late, but nothing may get lost by it.
    #[test]
    fn work_that_was_not_checked_yet_is_not_lost() {
        let edited = || {
            let mut app = table();
            app.studio.hurry();
            app.act(Action::Pick(Tool::Shape));
            let settle = |app: &mut App| {
                for _ in 0..2000 {
                    app.go_on_to(Instant::now());
                    if app.writing.is_none() && !app.is_unchecked && !app.changed {
                        return;
                    }
                    let _ = app.changed();
                    std::thread::sleep(Duration::from_millis(2));
                }
                panic!("it never gets done");
            };
            settle(&mut app);
            assert!(!app.is_unsaved());
            let from = joint(&app, 1);
            drag(&mut app, from, Point::new(from.x - 60.0, from.y));
            assert!(app.studio.is_unsaved());
            (app, settle)
        };
        // Closing right away asks, whatever is known by then.
        let (mut app, _) = edited();
        app.quit();
        assert!(app.asks_to_save() && !app.is_done());
        let (mut app, _) = edited();
        app.go_on_to(Instant::now());
        app.quit();
        assert!(app.asks_to_save() && !app.is_done());

        let (mut app, settle) = edited();
        settle(&mut app);
        assert!(app.is_unsaved());
        // What comes from before a save says nothing about the creature after it.
        app.is_unchecked = true;
        app.go_on_to(Instant::now());
        app.check_unsaved_now();
        assert!(app.writing.is_none() && app.is_unsaved());
        // An edit during the check is checked too.
        command(&mut app, "z");
        app.is_unchecked = true;
        app.go_on_to(Instant::now());
        command(&mut app, "y");
        settle(&mut app);
        assert!(app.is_unsaved());
        command(&mut app, "z");
        settle(&mut app);
        assert!(!app.is_unsaved());
        app.quit();
        assert!(app.is_done());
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
        app.key(Key::Escape);
        assert!(app.choices.is_none());
        // New asks what it should be.
        command(&mut app, "n");
        assert!(app.choices.is_some());
        assert_eq!(app.take_sight(), Some(Sight::Bodies));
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
                (after.eye() - before.eye()).dot(before.axes()[2]),
                app.studio.strokes().len(),
            )
        };
        let (has_turned, closer, _) = dragged(&["v"]);
        assert!(!has_turned && closer.abs() < 1e-4, "{closer}");
        let (has_turned, closer, _) = dragged(&["z"]);
        assert!(!has_turned && closer > 0.1, "{closer}");
        // On the skin too, and without leaving a mark.
        let (has_turned, _, strokes) = dragged(&["v", "z"]);
        assert!(has_turned && strokes == 0);
        // Let go of, they are out of the way.
        assert_eq!(dragged(&[]), (false, 0.0, 1));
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
        // Nothing new comes out without the key.
        drag(&mut app, middle, to);
        assert!(app.studio.locks_of_hair().is_empty());
        let held = Modifiers {
            control: true,
            ..Modifiers::default()
        };
        app.set_modifiers(held);
        drag(&mut app, middle, to);
        app.set_modifiers(Modifiers::default());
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

    /// What the line at the bottom says about a key is so, and it says it of every key that
    /// changes something.
    #[test]
    fn the_hints_tell_the_truth() {
        use crate::{Growth, HairWay, Pull, help};

        let none = Modifiers::default();
        let keys = [
            Modifiers {
                control: !cfg!(target_os = "macos"),
                logo: cfg!(target_os = "macos"),
                ..none
            },
            Modifiers {
                shift: true,
                ..none
            },
            Modifiers { alt: true, ..none },
        ];
        let mut states: Vec<Vec<Action>> = Tool::ALL.map(|tool| vec![Action::Pick(tool)]).into();
        let more = [HairWay::Paint, HairWay::Comb, HairWay::Style].map(Action::Hair);
        states.extend(more.map(|way| vec![Action::Pick(Tool::Hair), way]));
        let more = [Pull::Draw, Pull::Stretch, Pull::Crack].map(Action::Pull);
        states.extend(more.map(|pull| vec![Action::Pick(Tool::Pose), pull]));
        let draws = Action::Growth(Growth::Draw);
        states.push(vec![Action::Pick(Tool::Grow), draws]);
        states.push(vec![Action::Pick(Tool::Sculpt), Action::PickStrokes(true)]);
        for deed in Deed::ROWS.iter().flatten().chain(&Deed::LAST) {
            let mut brushes = table().desk().brushes;
            brushes.picked = deed.brush;
            brushes.set_strength(deed.signed(brushes.strength()));
            states.push(vec![Action::Pick(Tool::Sculpt), Action::Sculpt(brushes)]);
        }

        // What a drag takes hold of, what it leaves of the creature, and where one looks from.
        let try_out = &|state: &[Action], held: Modifiers, place: usize| {
            let mut app = table();
            for action in state {
                app.act(action.clone());
            }
            let count = app.studio.handles().len();
            let [at, next] = [count / 2, count / 2 - 1].map(|index| joint(&app, index));
            let from = [
                Point::new(0.5 * (at.x + next.x) + 25.0, 0.5 * (at.y + next.y)),
                at,
                Point::new(150.0, 300.0),
            ][place];
            app.set_modifiers(held);
            app.moved(from);
            app.go_on_to(Instant::now());
            app.button(MouseButton::Left, true);
            let kind = app.drag.map(|(_, drag)| drag);
            for step in [0.5, 1.0] {
                app.moved(Point::new(from.x + 60.0 * step, from.y - 50.0 * step));
                app.go_on_to(Instant::now());
            }
            app.button(MouseButton::Left, false);
            let said = app.desk().message.map(str::to_owned);
            (kind, app.studio.contents(), app.camera, said)
        };
        let mut wrong = Vec::new();
        for state in &states {
            let mut app = table();
            for action in state {
                app.act(action.clone());
            }
            let help = help::help(&app.desk());
            let places = [0, 1, 2];
            let plain =
                places.map(|place| std::cell::LazyCell::new(move || try_out(state, none, place)));
            for held in keys {
                let own = |way: &help::Way| {
                    way.held == help::plain(held) && way.with != help::With::Scroll
                };
                let is_listed = help.ways.iter().any(own);
                // One is enough, and each takes its time.
                let changes = places
                    .into_iter()
                    .any(|place| try_out(state, held, place) != *plain[place]);
                if is_listed != changes {
                    wrong.push(format!(
                        "{}, {held:?}: listed {is_listed}, changes a drag {changes}",
                        help.name
                    ));
                }
            }
        }
        assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
    }

    #[test]
    fn a_panel_never_pushes_the_creature_out_of_sight() {
        let mut app = table();
        app.give_own_place();
        let sheet = |width| Sheet {
            size: [width, 900],
            scale: 1.0,
        };
        app.set_sheet(sheet(1200));
        let before = app.camera;
        app.set_sheet(sheet(450));
        assert!((app.camera.distance / before.distance - 2.0).abs() < 1e-4);
        app.set_sheet(sheet(1200));
        assert!((app.camera.distance / before.distance - 1.0).abs() < 1e-4);
        // Up close the size of things counts.
        app.camera.distance = 0.1 * before.distance;
        let close = app.camera;
        app.set_sheet(sheet(450));
        assert_eq!(app.camera, close);
    }

    #[test]
    fn a_key_that_was_clicked_stays_until_the_next_tool() {
        let mut app = table();
        let command = crate::help::plain(Modifiers {
            control: true,
            ..Modifiers::default()
        });
        app.act(Action::Pick(Tool::Select));
        app.act(Action::Latch(command));
        let beside = Point::new(150.0, 150.0);
        let to = Point::new(200.0, 200.0);
        let look = app.camera;
        drag(&mut app, beside, to);
        assert_eq!(app.camera, look, "it draws a box");
        // It is no part of a shortcut.
        app.key(Key::Character("5".into()));
        assert_eq!(app.desk().tool, Tool::Grow);
        assert_eq!(app.desk().held, Modifiers::default());
        app.act(Action::Latch(command));
        app.key(Key::Escape);
        assert_eq!(app.desk().latched, Modifiers::default());
        app.act(Action::Latch(command));
        app.act(Action::Latch(command));
        assert_eq!(app.desk().held, Modifiers::default());
    }

    /// The same moves with every tool, so that a new one works like those that there are.
    #[test]
    fn every_tool_keeps_to_the_same_rules() {
        let none = Modifiers::default();
        let keys = [
            ("no key", none),
            (
                "Ctrl",
                Modifiers {
                    control: true,
                    ..none
                },
            ),
            (
                "Shift",
                Modifiers {
                    shift: true,
                    ..none
                },
            ),
            ("Alt", Modifiers { alt: true, ..none }),
        ];
        let mut wrong = Vec::new();
        for tool in Tool::ALL {
            for (key, modifiers) in keys {
                for place in ["on the skin", "on a joint", "beside the creature"] {
                    let mut app = table();
                    app.act(Action::Pick(tool));
                    let count = app.studio.handles().len();
                    let [at, next] = [count / 2, count / 2 - 1].map(|index| joint(&app, index));
                    let from = match place {
                        "on the skin" => {
                            Point::new(0.5 * (at.x + next.x) + 25.0, 0.5 * (at.y + next.y))
                        }
                        "on a joint" => at,
                        _ => Point::new(150.0, 300.0),
                    };
                    let (before, look) = (app.studio.contents(), app.camera);
                    app.set_modifiers(modifiers);
                    app.moved(from);
                    app.go_on_to(Instant::now());
                    let pointer = app.pointer;
                    drag(&mut app, from, Point::new(from.x + 60.0, from.y - 50.0));
                    app.set_modifiers(none);
                    let edits = app.studio.contents() != before;
                    let turns = app.camera != look;
                    let is_told = app.desk().message.is_some();
                    let mut blame = |what: &str| {
                        let tool = tool.card().label;
                        wrong.push(format!("{tool} with {key} {place}: {what} ({pointer:?})"));
                    };
                    if turns != (pointer == CursorIcon::Grab) {
                        blame("the open hand is for turning the view, and only for that");
                    }
                    if edits && turns {
                        blame("it changes the creature and turns the view");
                    }
                    if pointer == CursorIcon::Default && !is_told {
                        blame("nothing happens, and nobody says why");
                    }
                    if edits {
                        command(&mut app, "z");
                        if app.studio.contents() != before || app.studio.can_undo() {
                            blame("one undo does not take it back");
                        }
                        command(&mut app, "y");
                        if app.studio.contents() == before {
                            blame("redo does not bring it back");
                        }
                    }
                    app.key(Key::Escape);
                    if app.desk().tool != tool {
                        blame("Escape puts the tool away");
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
    }

    /// A creature that takes long to measure keeps the height it had until the new one is known.
    #[test]
    fn a_heavy_creature_is_measured_on_the_side() {
        let mut app = table();
        app.frame();
        app.tall_took = Duration::from_secs(1);
        app.act(Action::Pick(Tool::Shape));
        let top = joint(&app, 1);
        drag(&mut app, top, Point::new(top.x + 60.0, top.y));
        app.changed = true;
        app.frame();
        let before = app.tall;
        app.measure();
        assert!(before.is_some() && app.tall == before);
        assert!(app.next_change(Instant::now()).is_some());
        // Whatever changes meanwhile counts too, but only one is under way at a time.
        app.measure();
        assert!(app.measures_again);
        let start = Instant::now();
        while app.measuring.is_some() && start.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(5));
            app.changed = false;
            app.frame();
        }
        assert!(!app.measures_again);
        assert_eq!(app.tall, Some(app.studio.sculpted_height()));
    }
}
