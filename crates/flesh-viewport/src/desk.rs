//! What there is to show, and what the artist can ask for.
//!
//! The [`App`](crate::app::App) fills in a [`Desk`]. Whatever draws the panels shows it, and
//! answers with [`Action`]s. That is all that they know of each other.

use std::{path::PathBuf, sync::Arc};

use flesh_creature::{Clay, EditLayer, MaskLabel, Unit};
use flesh_kernel::{FatKind, Finish, Floor, PaintBlend, Pupil, Sac, Vec3, Veins, Within};
use flesh_mesh::Print;

use crate::{
    Anatomy, Axis, BoneDial, Brushes, Dial, Drawn, Face, FaceDial, FacePart, Feature, Grip, Growth,
    HairWay, HideLook, HideZone, Kind, Light, MaskBrush, MuscleKind, OrbitCamera, OwnSlider, Pull,
    Room, Stop, Tool, TurnGrip, app::Tunes, colors::Color, engines, export::Parcel,
    hand::CursorIcon, hand::Modifiers, keymap::Keymap, prefabs::Prefab, prefs::Preference,
};

/// A part of the face that a drag would open or turn, in pixels of the window.
pub struct FaceMark {
    pub part: FacePart,
    /// Its edge, which lights up.
    pub edge: Vec<[f32; 2]>,
    /// Where the front of a jaw goes as it opens.
    pub way: Vec<[f32; 2]>,
}

/// The brush, in pixels of the window.
pub struct Ring {
    /// Where that is on the skin.
    pub at: flesh_kernel::Vec3,
    pub middle: [f32; 2],
    pub radius: f32,
    /// From 0 for an empty circle to 1 for a full one.
    pub strength: f32,
    /// That of what the brush will do.
    pub color: Color,
    /// The middles and radii of the same on the limbs that are linked.
    pub echoes: Vec<([f32; 2], f32)>,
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
    /// Steers a muscle around things.
    Bend,
    /// The same, where it is still straight.
    BendMore,
    /// Makes a muscle thicker here.
    Thick,
    /// Makes a muscle wider.
    Wide,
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
    pub arrows: Vec<(Grip, Vec<[f32; 2]>)>,
    pub ring: Option<f32>,
    pub knob: [f32; 2],
    pub aim: Option<[f32; 2]>,
    pub dots: Vec<(Grip, [f32; 2])>,
    /// The one in hand, or that a click would take hold of.
    pub hot: Option<Grip>,
}

/// What there is to know before answering which creature to keep.
pub const WHICH: &str = "Its file was changed outside the app, and you have changes here that \
                         are not saved. If you take the file's, Undo brings yours back.";

impl Desk<'_> {
    /// All tools, those of plugins after the ones in the program.
    pub fn tools(&self) -> impl Iterator<Item = Tool> + use<'_> {
        let outside = self.plugged.iter().filter_map(|one| one.tool);
        Tool::ALL.into_iter().chain(outside.map(Tool::Plug))
    }
}

/// What the panels show.
pub struct Desk<'a> {
    /// The commands and tools of plugins.
    pub plugged: &'a [crate::plugged::Plugged],
    /// The one whose panel is open.
    pub open_plug: Option<&'a crate::plugged::Plugged>,
    pub is_plugin_at_work: bool,
    pub camera: OrbitCamera,
    /// What the view turns around right now.
    pub turns: Option<Axis>,
    pub spindle: Option<Spindle>,
    pub can_look_back: bool,
    /// The view that has all of the creature in it, from the same side.
    pub whole: OrbitCamera,
    /// Whether the view is so close that much of the creature is outside of it.
    pub is_close: bool,
    /// Whether there is a spot to go back to that the artist stepped back from.
    pub can_step_in: bool,
    pub shows_ground: bool,
    /// What the artist changed about the keys.
    pub keymap: &'a Keymap,
    /// Whether the text at the bottom says what the tool does.
    pub shows_help: bool,
    /// Whether the whole help card of the tool shows.
    pub has_help_open: bool,
    /// The keys that are down, with a finger or because they were clicked.
    pub held: Modifiers,
    /// Those that were clicked.
    pub latched: Modifiers,
    /// Whether a drag paints on or wipes off, with a tool that is not only for that.
    pub paints: bool,
    /// Where the ground is, once it has shown.
    pub floor: Option<Floor>,
    /// How low and how high it makes sense to have it.
    pub floor_range: [f32; 2],
    /// Where the light is, if it stays there instead of going along with the view.
    pub parked: Option<Light>,
    /// The light that is being moved.
    pub sun: Option<Sun>,
    pub tool: Tool,
    /// How deep down in the body the work is. What is further out does not show.
    pub depth: Anatomy,
    /// What the creature has any of, from the inside out.
    pub has: [bool; Anatomy::ALL.len()],
    pub name: &'a str,
    pub saved: Saved<'a>,
    /// Whether to ask what to do with unsaved work.
    pub asks_to_save: bool,
    /// Whether to ask which creature to keep: the one here, which is not saved, or the one in
    /// its file, which something else has changed.
    pub asks_which: bool,
    /// How to print the creature, while that is being asked.
    pub print: Option<Print>,
    /// The same for an export.
    pub order: Option<Parcel>,
    /// What of the creature an `.obj` can't take along.
    pub stays_behind: Option<&'static str>,
    pub can_undo: bool,
    pub can_redo: bool,
    pub show_bones: bool,
    /// How strongly they cover what is behind them.
    pub bone_strength: f32,
    /// The color of clay that nobody has painted, as on the screen.
    pub clay: [u8; 3],
    pub is_mirrored: bool,
    /// Whether the creature has two sides to work on.
    pub can_mirror: bool,
    pub can_play: bool,
    pub is_playing: bool,
    pub is_posed: bool,
    /// Whether there are eyeballs to turn.
    pub has_gaze: bool,
    /// The sliders for jaws and eyelids.
    pub face_dials: Vec<FaceDial>,
    /// What a drag with Pose from here opens or turns, in pixels of the window.
    pub face: Option<FaceMark>,
    /// Whether the window can show a timeline.
    pub can_animate: bool,
    /// The move that is being made, while there is one.
    pub timeline: Option<Timeline>,
    /// How thick the selected joint is.
    pub thickness: Option<f32>,
    /// What that is colored with, if it is solid.
    pub solid_colors: Option<[[f32; 3]; 2]>,
    /// The color of the soft skin in the gap around it, if it has one.
    pub gap_color: Option<[f32; 3]>,
    /// The hard bone at the selected joint, while the work is on those.
    pub bone: Option<[BoneDial; 3]>,
    /// How firm the flesh is at the selected joint.
    pub tone: Option<f32>,
    /// How deep the skin creases at the selected joint, or on the whole limb in hand.
    pub crease: Option<f32>,
    /// How much of the selected joint's twist wrings the limb before it, if it can.
    pub wring: Option<f32>,
    /// How bony or plump the creature is, from -1 to 1.
    pub fat: f32,
    /// How loose all of its flesh is, from 0 to 1.
    pub jiggle: f32,
    pub squish: f32,
    /// How tight its skin is, from 0 to 1.
    pub tight: f32,
    /// Whether a drag only fattens one place.
    pub fattens_spot: bool,
    /// Whether a click puts guts in, and those that were in hand last.
    pub stuffs: bool,
    pub sac: Option<Sac>,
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
    /// Whether a pen that can tell how hard it presses was used since the start.
    pub has_pen: bool,
    /// Whether the selected joint takes its whole limb over the body.
    pub starts_limb: bool,
    /// What the limb is called that is picked, or that the picked joint is on.
    pub picked_name: Option<String>,
    /// Whether the joint is on a limb that could be selected as a whole.
    pub has_whole_limb: bool,
    /// Whether that is solid all along, and goes as one piece until someone wants its points.
    pub is_one_piece: bool,
    pub brush: f32,
    /// What can be dragged out of the body, and what the next drag pulls out.
    pub pieces: Vec<String>,
    pub piece: Option<String>,
    /// Whether the selected joint's limb can become another piece.
    pub can_keep: bool,
    /// How many limbs are like the one that it is on.
    pub alike: usize,
    /// How many limbs are linked, so that all are sculpted at once.
    pub linked: usize,
    /// Whether the limb in hand is one of them, and how many there are like it, if a limb is.
    pub is_linked: bool,
    /// How many limbs are like the one that the others are to be made like, without itself.
    /// `None` if none is picked.
    pub to_match: Option<usize>,
    /// Whether the others lose their own touches when they are made like it again. `None` if
    /// there are no copies yet.
    pub starts_over: Option<bool>,
    /// How many whole limbs are selected together, if not all of them are linked yet.
    pub can_link: usize,
    pub like: usize,
    pub muscles: MuscleKind,
    /// What a click makes, if not a fan.
    pub feature: Option<Feature>,
    /// The pupil of the eye that was in hand last.
    pub pupil: Option<Pupil>,
    /// The limb that is dressed alone.
    pub dressed: Option<&'a str>,
    pub hide_zone: HideZone,
    /// Whether what the creature wears is only where it is painted.
    pub is_hide_painted: bool,
    /// The colors of the skin and of its spots, if it wears anything.
    pub hide_colors: Option<[Vec3; 2]>,
    /// The colors inside of the mouth that was in hand last, and of its teeth.
    pub mouth_colors: Option<[Vec3; 2]>,
    /// Whether that eye has a ball, and the colors of its iris and the rest.
    pub ball: Option<(bool, [[f32; 3]; 2])>,
    /// Whether it is round behind that eye where it has none.
    pub is_socket: bool,
    pub brushes: Brushes,
    /// Whether a click picks a stroke that was sculpted before, and whether one is in hand,
    /// which the brushes then are for.
    pub picks_strokes: bool,
    pub has_stroke: bool,
    /// Whether a lock of hair is picked.
    pub has_lock: bool,
    /// What a drag with the hair tool does.
    pub hair_way: HairWay,
    /// The colors of hair at the skin and at the tips.
    pub hair_colors: [Vec3; 2],
    pub has_hair: bool,
    /// The lines of the stroke that a click would pick, in pixels of the window.
    pub faint: Vec<Vec<[f32; 2]>>,
    /// What veins are like, whether there are some, and the only limb that they grow on.
    pub veins: Veins,
    pub has_veins: bool,
    pub veined: Option<&'a str>,
    pub masks: &'a [MaskLabel],
    /// What the thickness of the layers inside goes by.
    pub girth: f32,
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
    /// Whether all eyes are posed together, if there are more than two.
    pub eyes_together: Option<bool>,
    /// Whether a pull at the skin was in hand last.
    pub has_tug: bool,
    pub sliders: Vec<OwnSlider>,
    /// The edit layer that everything goes into, which is one of those sliders, or `None` for
    /// the plain creature.
    pub layer: Option<OwnSlider>,
    /// Why nothing can be done to that layer, such as that it is hidden.
    pub why_not_on_layer: Option<String>,
    /// How tall the real creature is at rest, in meters, if it has a file to keep that in.
    pub height: Option<f64>,
    /// What the artist picked to see sizes in.
    pub unit: Option<Unit>,
    /// How much bigger the creature is in the end than it is here.
    pub scale: f32,
    /// Whether the creature has a file to keep sliders in.
    pub can_make_sliders: bool,
    /// The slider that the creature is reshaped for, or `Some(None)` for a new one.
    pub shaping: Option<Option<OwnSlider>>,
    /// The slider that gets another name.
    pub naming: Option<&'a str>,
    /// How many moments are marked, while what the hand does is being recorded.
    pub records: Option<usize>,
    /// The mark that wants a word about why, in one line. The answer is [`Action::SayWhy`].
    pub asks_why: Option<usize>,
    /// Tells the form for that apart from earlier ones, which are done.
    pub form: usize,
    pub notices: &'a [String],
    pub message: Option<&'a str>,
    pub strings: Vec<Line>,
    pub hearts: Vec<Heart>,
    /// Where the weight is while a move is being made.
    pub ghost: Option<Ghost>,
    pub dots: Vec<Dot>,
    pub gizmo: Option<Handles>,
    /// How far the selected joint turns, to drag.
    pub limits: Option<Limits>,
    /// Around the places that its limb can glide to, in pixels of the window.
    pub glides: Vec<[f32; 2]>,
    /// Joints that are locked, in pixels of the window, and whether the lock stands out.
    pub locks: Vec<([f32; 2], bool)>,
    /// The joints that are pinned, and those that are forced past their limits, in pixels of
    /// the window.
    pub pins: Vec<[f32; 2]>,
    pub cracks: Vec<[f32; 2]>,
    /// The joints at their limit that keep a pull from going on.
    pub stopped: Vec<[f32; 2]>,
    /// The line that a limb is being laid along.
    pub drawn: Vec<[f32; 2]>,
    /// What a drag with Pose does.
    pub pull: Pull,
    /// What a drag that makes a limb does.
    pub growth: Growth,
    pub drawn_limb: Drawn,
    /// Whether the selected joint is pinned, if there is one.
    pub is_pinned: Option<bool>,
    pub is_broken: bool,
    /// Where the selected joint is, to stop it there or let it go further.
    pub stop: Option<Stop>,
    /// How the selected joint turns, if it can.
    pub turning: Option<Kind>,
    /// Whether the selected limb runs through its joints as one smooth curve, if it can.
    pub is_curved: Option<bool>,
    /// Whether any of its bones is bent.
    pub has_bow: bool,
    /// Whether the selected limb stays out of the exported skeleton, if it can.
    pub is_secondary: Option<bool>,
    /// The export group that what is selected is in, if anything is: no name if it is in
    /// none, or if there are several.
    pub export_group: Option<Option<String>>,
    /// Whether a stroke on one segment of a bone goes on all of them, if there are any.
    pub all_segments: Option<bool>,
    /// All of them, with how many parts are in each.
    pub export_groups: Vec<(String, usize)>,
    /// Those that are out of sight.
    pub hidden_groups: Vec<String>,
    /// Whether the limits of joints are being set, and not poses.
    pub sets_limits: bool,
    /// Whether it cannot bend forward and back, bend to the side, or twist.
    pub locked_ways: [bool; 3],
    /// How far it goes each way that it can, and the most that it could.
    pub rooms: Vec<(Room, [f32; 2])>,
    /// Whether the rest of its limb turns in another way.
    pub can_share_turning: bool,
    /// Whether the bend of the joint turns along with its twist, if it has both.
    pub bend_follows: Option<bool>,
    /// Whether the selected joints are one solid piece. `None` if there are not several.
    pub is_group_locked: Option<bool>,
    /// How many limbs show while the rest is hidden, or `None` if all of it shows.
    pub isolated: Option<usize>,
    /// Whether something is selected that can show alone.
    pub can_isolate: bool,
    /// Whether the ends of the two selected limbs are tied together. `None` if there are not
    /// two that could be.
    pub is_tied: Option<bool>,
    /// Between the ends that are tied together, in pixels of the window.
    pub bonds: Vec<[[f32; 2]; 2]>,
    /// The edges of all parts that are selected together, or one point for a joint.
    pub marks: Vec<Vec<[f32; 2]>>,
    /// Whether two plates are selected that could be one.
    pub can_join: bool,
    /// Where a plate is about to be cut in two.
    pub cut: Option<[[f32; 2]; 2]>,
    /// Where something is about to be sliced off: the ends of the line, and the way to what
    /// goes, which is one pixel long.
    pub trim: Option<[[f32; 2]; 3]>,
    /// The corners of the box that is being dragged.
    pub frame: Option<[[f32; 2]; 2]>,
    /// Whether the plate tool draws ribs.
    pub draws_ribs: bool,
    /// Whether a line waits for a web to be pulled out of it.
    pub has_line: bool,
    /// Whether the skin over the plate in hand stretches or tears.
    pub skin_stretches: Option<bool>,
    /// Whether the plate in hand rides over a joint, if there is one under it.
    pub rides: Option<bool>,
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
    /// What the grid shows while there is something to choose, and nothing otherwise.
    pub prefabs: &'a [Prefab],
    /// Whether there is a creature to go back to without choosing.
    pub can_go_back: bool,
    /// The creature that is on its way, once that takes long enough to say so.
    pub opening: Option<Opening<'a>>,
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

/// A move of the creature along a line of time, in frames.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Timeline {
    /// All moves of the creature.
    pub names: Vec<Arc<str>>,
    /// This one. It is not among the others until it has a key.
    pub name: Arc<str>,
    pub frames: u32,
    pub loops: bool,
    /// Where its key poses are.
    pub keys: Vec<u32>,
    /// Those that only hold some of the face.
    pub face_keys: Vec<u32>,
    /// Whether there are eyelids.
    pub can_blink: bool,
    /// Where the creature is right now.
    pub frame: f32,
    /// How much is worked out of how loose things swing in it, from 0 to 1, while that is
    /// under way.
    pub worked_out: Option<f32>,
    /// Whether it shows where the weight is and wants to go.
    pub shows_weight: bool,
    /// Whether that is somewhere else than the keys have it, at any frame.
    pub wants_elsewhere: bool,
}

impl Timeline {
    pub fn has_key(&self) -> bool {
        self.keys.contains(&(self.frame.round() as u32))
    }
}

/// Where the weight of the creature is and where it wants the bones, in pixels of the window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ghost {
    /// None where they are fine.
    pub bones: Vec<[[f32; 2]; 2]>,
    /// From the weight straight down to the floor.
    pub weight: [[f32; 2]; 2],
}

/// What the artist asked for. Recordings have these in them, so whatever is in one has to be
/// readable by serde, and must not say where a file is. See [`trip`](crate::trip).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Action {
    /// Opens the panel of a plugin's command, or takes its tool in hand.
    PickPlug(String),
    TurnPlugDial(String, String, f32),
    RunPlug(String),
    /// Takes back all that it did, too.
    StopPlug,
    /// Opens or closes the timeline.
    Animate(bool),
    PickMove(String),
    NewMove,
    /// Gives the move on the timeline another name.
    NameMove(String),
    DeleteMove,
    /// Whether the move goes on from its start when it is over.
    LoopMove(bool),
    /// How many frames it takes.
    MoveLength(u32),
    GoToFrame(u32),
    /// To the next key pose, or the one before.
    GoToKey {
        forward: bool,
    },
    /// Makes a key of how the creature stands now.
    SetKey,
    /// Turns all eyes to whoever is looking at the creature.
    LookAtMe,
    /// Shuts all eyes at this frame and opens them again.
    Blink,
    /// Whether to show where the weight is in a move, and where it wants the body.
    ShowWeight(bool),
    /// Puts the keys of the move where the weight wants them.
    TakeWeight,
    DeleteKey(u32),
    /// Puts a key at another frame, or a copy of it.
    SlideKey {
        from: u32,
        to: u32,
        copies: bool,
    },
    /// Whether to change old strokes instead of making new ones.
    PickStrokes(bool),
    /// What a drag with the hair tool does from now on.
    Hair(HairWay),
    HairColors([Vec3; 2]),
    /// Gives all hair the look that is set.
    StyleAllHair,
    Pick(Tool),
    /// Goes down into the body, or back out.
    Depth(Anatomy),
    /// Lists the creatures to choose from.
    Choose,
    GoBack,
    /// Gives up on the creature that is on its way.
    StopOpening,
    New(Clay),
    /// A new creature that starts out like the body with this name.
    StartFrom(String),
    /// Asks for a name to keep the whole creature under, to start others from.
    KeepBody,
    Demo,
    Open(PathBuf),
    Browse,
    Save,
    SaveAs,
    /// Asks how to export the creature for other tools: as one, with its bones and its
    /// flesh in a file each, or ready for Unreal.
    AskToExport {
        in_layers: bool,
        #[serde(default)]
        for_unreal: bool,
    },
    /// Changes the answer to that.
    SetExport(Parcel),
    /// Exports it like that, or lets it be.
    Export(bool),
    /// Sends it into the game from last time, or asks which one it is.
    #[serde(alias = "SendToUnreal")]
    SendToGame,
    /// Asks for another project, and sends it there.
    SendElsewhere,
    /// Asks for a name, makes a project of that name for this engine, and opens it with the creature in it.
    SendToNew(engines::EngineKind),
    /// Asks how to print the creature.
    AskToPrint,
    /// Changes the answer to that.
    SetPrint(Print),
    /// Prints it like that, or lets it be.
    Print(bool),
    /// Goes on without saving.
    Discard,
    /// Stays with the creature after all.
    KeepWorking,
    /// Goes on with the creature as it is in its file now.
    TakeTheirs,
    /// Goes on with the one here. The next save replaces the one in the file.
    KeepMine,
    /// Leaves that open until the next save.
    DecideLater,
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
    /// Hides everything that is not selected.
    Isolate,
    /// Shows all of the creature again.
    ShowAll,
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
    /// Out to the whole creature, or back in to the same spot.
    Step,
    /// Goes to what is at this place in an image of [`Desk::whole`], in heights of it right and
    /// up from its middle.
    GoTo([f32; 2]),
    ShowGround(bool),
    ShowHelp(bool),
    OpenHelp(bool),
    Prefer(Preference),
    /// Holds these keys for whoever works with one hand, until it is done again or another tool
    /// is taken.
    Latch(Modifiers),
    /// Moves or tilts the ground.
    Floor(Floor),
    /// Puts it level and right under the creature.
    FloorToFeet,
    /// Whether the light stays where it is, or goes along with the view.
    ParkLight(bool),
    /// Lets the light go where the pointer goes.
    MoveLight,
    Play,
    Relax,
    Thickness(f32),
    Tone(f32),
    /// Changes the hard bone at the selected joint.
    Bone(BoneDial),
    Crease(f32),
    Wring(f32),
    /// Keeps the limb out of the exported skeleton, or puts it back.
    Secondary(bool),
    /// Lets the selected limb run through its joints as one smooth curve.
    Curved(bool),
    /// Makes the bones of the selected limb straight again.
    Straighten,
    /// Puts what is selected in the export group with this name, or in none without a name.
    ExportGroup(String),
    /// Selects all that is in one.
    PickExportGroup(String),
    /// Hides all that is in one, or shows it again.
    HideExportGroup(String, bool),
    /// Whether what is sculpted on one segment of a bone goes on all of them.
    AllSegments(bool),
    Turning(Kind),
    /// Shows the limits of joints to change them, or puts them away.
    SetLimits(bool),
    /// Makes where the joint is now its limit, or takes away the one that it is at.
    StopHere,
    GoFurther,
    /// Locks one of the ways a joint turns, or lets it go.
    LockWay(TurnGrip, bool),
    Room(Room, f32),
    ShareTurning,
    /// Lets the bend of a joint turn along with its twist, or keeps it where it is.
    BendFollows(bool),
    /// What the next drag with Pose does.
    Pull(Pull),
    /// What the next new limb with Grow follows.
    Growth(Growth),
    Drawn(Drawn),
    /// Pins the selected joint where it is, or lets it go.
    Pin(bool),
    /// Lets all pins go.
    Unpin,
    /// Holds the selected joint to its limits again.
    Heal,
    /// Makes one solid piece of the joints that are selected, or not.
    LockGroup(bool),
    /// Ties the ends of the two selected limbs together, or lets them go.
    TieEnds(bool),
    Fat(f32),
    Jiggle(f32),
    Squish(f32),
    Tight(f32),
    FattenSpot(bool),
    /// Puts guts in with the Fat tool.
    Stuff(bool),
    /// How full the guts in hand are.
    SacFull(f32),
    /// How far they go one way: side, along or front.
    SacSize(usize, f32),
    DeleteSac,
    ShapeSpot(bool),
    LimbFollows(bool),
    /// Whether a brush is narrower where a pen presses less.
    Taper(bool),
    Brush(f32),
    Sculpt(Brushes),
    AddMask,
    /// Takes the mask in hand that says which clay is solid.
    PickSolid,
    /// Makes a mask that is fat of this kind, and paints it.
    AddFat(String, FatKind),
    FatKind(FatKind),
    PickMask(usize),
    RenameMask(usize, String),
    ExportMask(bool),
    /// What the creature looks like where the mask in hand is painted, or no change.
    MaskFinish(Option<Finish>),
    MaskColor([f32; 3]),
    /// How much of the look of the mask in hand shows.
    MaskStrength(f32),
    /// How its color mixes with what is below.
    MaskBlend(PaintBlend),
    /// Whether it only shows where the one below it is.
    MaskClings(bool),
    HideMask(bool),
    /// Makes another layer inside the creature.
    AddInside,
    /// Where the one in hand is, with its thickness relative to the size of the creature.
    Inside(Within),
    /// Whether brushes cut the skin open.
    Cuts(bool),
    BreaksBones(bool),
    LockMask(bool),
    /// Up is on top of the next one.
    MoveMask(usize, bool),
    ClearMask(usize),
    RemoveMask(usize),
    MaskBrush(MaskBrush),
    /// Grows veins in the place of those that are there, or others.
    GrowVeins,
    OtherVeins,
    Veins(Veins),
    ClearVeins,
    /// Lets veins grow on the whole creature again.
    VeinsAllOver,
    DrawRibs(bool),
    StretchSkin(bool),
    /// Lets the plate in hand ride over the joint under it, or fixes it to its bone.
    Ride(bool),
    Piece(String),
    /// Makes a piece of the selected limb.
    KeepPiece,
    /// Copies the selected limb to those like the one that it is on.
    GiveToAlike,
    Muscles(MuscleKind),
    Feature(Feature),
    Pupil(Pupil),
    HideLook(HideLook),
    HideZone(HideZone),
    /// Wears scales and the like only where they are painted.
    PaintHide(bool),
    HideColors([Vec3; 2]),
    Undress,
    Ball(bool),
    /// Whether it is round behind an eye without a ball, instead of straight.
    Socket(bool),
    MouthColors([[f32; 3]; 2]),
    EyeColors([[f32; 3]; 2]),
    Dial(usize, f32),
    /// What a solid limb is colored with, and what that runs into toward its tip.
    SolidColors([[f32; 3]; 2]),
    /// The color of the soft skin in the gap around it.
    GapColor([f32; 3]),
    WholeLimb,
    /// Shows the joints of a solid limb, to work on them one by one.
    ItsPoints,
    /// Makes all limbs that are like the picked one the same.
    DuplicateToAll,
    /// Whether limbs lose their own touches when they are made like the picked one again.
    StartOver(bool),
    /// Links the limb in hand with those that are linked, or also all that are like it. With
    /// several limbs selected, it links those.
    Link {
        all: bool,
    },
    ReleaseLink,
    Slider(String, f32),
    /// Opens a jaw or the eyelids. See [`Desk::face_dials`].
    OpenFace(usize, f32),
    /// Opens or shuts all jaws, or all eyelids if not `jaws`.
    OpenFaces {
        jaws: bool,
        open: bool,
    },
    Express(Arc<str>, f32),
    /// Starts to make an expression, by what the artist calls it.
    NewExpression(String),
    EditExpression(Arc<str>),
    RenameExpression(String, String),
    DeleteExpression(Arc<str>),
    FinishExpression,
    CancelExpression,
    PullSkin(bool),
    /// Whether all eyes do what one of them is posed to do.
    PoseEyes(bool),
    ResetSliders,
    ShuffleSliders,
    /// From now on, all that is reshaped goes into a new slider.
    /// How tall the creature is, as it was typed.
    Height(String),
    Unit(Option<Unit>),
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
    /// Adds an edit layer and takes it in hand.
    NewLayer,
    /// Everything goes into this edit layer from now on, or into the plain creature.
    PickLayer(Option<String>),
    /// Hides or shows an edit layer, or locks it or not.
    SetLayer(String, EditLayer),
    CopyLayer(String),
    /// Puts it into the one below.
    MergeLayer(String),
    /// Makes an edit layer of a slider, or a slider of an edit layer.
    TurnLayer(String, bool),
    /// Records what the hand does from now on, or ends that. See [`trip`](crate::trip).
    Record(bool),
    /// This moment sucks. Soon after another one, asks why.
    Mark,
    /// Why the last mark sucks. Nothing if it is empty.
    SayWhy(String),
}

impl Action {
    /// Whether it makes sense while a creature is on its way, when there is nothing to work on.
    pub(crate) fn goes_elsewhere(&self) -> bool {
        matches!(
            self,
            Self::StopOpening
                | Self::Quit
                | Self::Discard
                | Self::KeepWorking
                | Self::Save
                | Self::Open(_)
        )
    }
}

/// What the ball asks for. A drag tells how far it went in all.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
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

/// A creature on its way to the table.
pub struct Opening<'a> {
    pub name: &'a str,
    /// What is being done right now, and how far that is.
    pub what: String,
    pub can_stop: bool,
}

/// The light while it is being moved around the creature, in pixels of the window.
pub struct Sun {
    pub middle: [f32; 2],
    pub radius: f32,
    pub at: [f32; 2],
    /// Whether it is on the far side.
    pub is_behind: bool,
}

/// The limits of a joint, in pixels of the window. See
/// [`TurnDial`](crate::TurnDial).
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
    /// The bones where that one would bring them, while it is not in hand yet.
    pub ghosts: Vec<[[f32; 2]; 2]>,
}

/// The key that goes with the letters of shortcuts.
pub fn command() -> &'static str {
    if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    }
}
