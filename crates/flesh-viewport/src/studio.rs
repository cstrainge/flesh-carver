use std::{
    cell::{Cell, OnceCell, RefCell},
    ops::Range,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    thread,
    time::Duration,
};

use flesh_creature::pieces::{FanShape, Ready};
use flesh_creature::{Called, Carving, Document, Draft, LoadError, MaskLabel, SaveError, Shoot};
use flesh_kernel::{
    Armature, Bone, Brush, Clay, CrossSection, Field, Floor, Follow, Hinge, Joint, JointId, Move,
    Pose, Quat, Scar, ScarRelief, Shades, Side, Stance, Strand, Sway, Vec2, Vec3, mirrored,
};

use crate::{
    Anatomy, Dial, OrbitCamera, Tool,
    app::Progress,
    fat::Kneading,
    larder,
    muscles::Flexing,
    one_side::SidePull,
    shape::{Molding, Pinch, reach},
};

#[cfg(test)]
mod beating;
mod bond;
mod carry;
mod cleave;
mod combing;
mod covers;
mod depth;
pub use depth::BoneDial;
mod drags;
mod drawn_limbs;
mod duplicates;
mod edit_layers;
pub(crate) mod export_groups;
mod expressions;
mod eyes;
mod faces;
pub use faces::{FaceDial, FacePart};
mod fan;
mod feathers;
mod fuse;
mod group;
mod group_gizmo;
mod growing_hair;
mod hair_style;
mod hide;
mod hung_on;
mod in_hand;
mod isolate;
mod jiggle;
mod join;
mod joint_gizmo;
mod joints;
mod limbs;
mod limits;
mod links;
mod locks;
mod masks;
mod mirror;
mod mouths;
mod muscle_groups;
mod old_strokes;
mod pads;
mod pieces;
mod plates;
mod reread;
mod reshape;
#[cfg(test)]
mod riding;
mod rows;
mod sacs;
mod sculpt;
mod segments;
mod select;
mod sheets;
mod shown;
mod sliders;
mod solid;
mod solid_gizmo;
mod solids;
mod squish;
mod stage;
mod standing;
pub(crate) mod straps;
mod strings;
mod surveys;
mod takes;
mod tight;
mod tints;
mod trim;
mod veins;
mod webbing;
mod webs;
mod weight;
mod whole_limb;

pub use drags::Pull;
use drawn_limbs::NewLimb;
pub use drawn_limbs::{Drawn, Growth};
use fan::Made;
pub(crate) use feathers::hung_feathers;
pub use group::Part;
use hide::{Dressing, Wardrobe};
pub use hide::{HideLook, HideZone};
use in_hand::InHand;
pub use limits::{Kind, Room, Stop, TurnDial, TurnGrip};
use locks::Hair;
pub use locks::{HairWay, Pulled};
pub use masks::MaskBrush;
use masks::Masks;
use mirror::{held_in_middle, stretch_twin};
pub use mouths::Feature;
pub use muscle_groups::MuscleKind;
use old_strokes::{Course, PickedStroke};
pub use pads::READY_FAT;
use reread::Reread;
use rows::Row;
pub use sculpt::Brushes;
use sculpt::{Remake, Sculpting, Shelving};
pub(crate) use select::shaft;
pub use select::{CornerDot, Gizmo, Grip};
pub use sliders::OwnSlider;
use sliders::{Mark, Whole};
use solid::Solid;
use stage::Stage;
pub use straps::{Knot, KnotKind, MuscleHold, Strung};
pub use strings::{HungBeat, HungString, Tied};
use surveys::Surveys;
pub use trim::Trimmed;
use veins::VeinHand;
pub use webbing::Webbed;
pub use weight::Ghost;
pub(crate) use whole_limb::WHOLE;
use whole_limb::{LimbRoot, Measure};

/// A joint that can be grabbed, and where it is in the current pose.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Handle {
    pub joint: JointId,
    pub position: Vec3,
}

/// Something that was undone.
pub(crate) enum Edit {
    Stroke(Vec<Scar>),
    Change(Box<Change>),
}

pub(crate) type Undone = Edit;

/// What to put back to undo or redo a pull on a joint.
pub(crate) enum Change {
    Shape(Body),
    /// The bones are different ones, so the pose and the scars changed too.
    Bones(Body, Pose, Vec<Vec<Scar>>),
    Pose(Pose),
    /// The creature does something else.
    Moves(Arc<[Move]>),
    /// Something of the above that the moves had to follow.
    WithMoves(Box<Change>, Arc<[Move]>),
    /// A scar was wiped off.
    Scars(Vec<Vec<Scar>>),
    /// One stroke of sculpting was changed or taken out.
    Stroke(usize, Vec<Scar>),
    /// A mask was added, renamed, cleared or taken off.
    Masks(Vec<MaskLabel>, Vec<Vec<Scar>>),
    /// The first mask, which came by itself with the stroke after this. They go together.
    FirstMask(Vec<MaskLabel>),
    /// Many things changed in one step, such as all that was done for a slider.
    Slider(Box<Whole>),
    /// The floor was moved.
    Floor(Option<Floor>),
    /// The mirror was turned on or off.
    Mirror(bool),
    /// The file was changed by hand and read again.
    Reread(Box<Reread>),
}

impl Change {
    /// Whether the creature's own file changed too.
    fn reshapes(&self) -> bool {
        match self {
            Change::WithMoves(change, _) => change.reshapes(),
            _ => matches!(
                self,
                Change::Shape(_) | Change::Bones(..) | Change::Slider(_)
            ),
        }
    }
}

/// A body and what is known about its joints.
#[derive(Clone)]
pub(crate) struct Body {
    pub(crate) armature: Armature,
    /// The joints that can be grabbed.
    pub(crate) points: Vec<JointId>,
}

/// Where a new piece of limb comes out.
#[derive(Clone, Copy)]
struct Bud {
    from: JointId,
    /// The joint after that and how far along the way there, if it comes out of the
    /// side of a bone.
    toward: Option<(JointId, f32)>,
    /// Where it starts in the pose, if not on the bone.
    base: Option<Vec3>,
    /// Whether it carries on the limb that `from` ends, instead of starting one.
    extend: bool,
    /// How thick it is where it starts.
    radius: f32,
}

/// How deep under the skin a joint is at most for its own flesh, in how thick it is. Muscles
/// count too.
const OWN_FLESH: f32 = 3.0;

/// How far a limb can be made to glide, relative to how thick the body beneath it is.
const GLIDE: f32 = 1.5;

/// How thick a new limb is, relative to what it grows from.
const LIMB: f32 = 0.5;
/// The same on a head, where limbs are ears and horns.
const EAR: f32 = 0.5;
/// How thick a new joint is, relative to the one before it.
const TAPER: f32 = 0.85;
/// How broadly a new limb melts into the body, relative to its thickness.
const LIMB_SOFTNESS: f32 = 0.6;
/// The thinnest and thickest that a joint can be made by hand, in meters.
const THICKNESS: [f32; 2] = [0.001, 2.0];

/// A joint in the hand.
pub(crate) struct Grab {
    joint: JointId,
    tool: Tool,
    /// The body and pose when it was grabbed. Every pull starts over from here, so the
    /// result depends on where the joint is and not on the way there.
    pub(crate) before: Body,
    pose: Pose,
    /// The flesh of that body in that pose.
    flesh: Field,
    /// Where the joint was, and the way the camera faced. The joint slides in the
    /// plane these make.
    from: Vec3,
    facing: Vec3,
    /// From where the pointer took hold to the joint.
    offset: Vec3,
    /// How much further the joint goes than the pointer.
    lever: f32,
    /// Whether only the joint before it turns in a pose.
    swings: bool,
    /// Where it last went.
    to: Vec3,
    follow: Follow,
    /// What the drag does to a pose, and the line that is drawn for that.
    pull: Pull,
    line: Option<drags::Line>,
    /// How much thicker it has been made.
    thicker: f32,
    /// The body without the limb whose root is in the hand. It keeps to that.
    skin: Option<Field>,
    /// What grows, if it is not the joint itself that moves.
    bud: Option<Bud>,
    /// The joint at the end of what has grown.
    grown: Option<JointId>,
    pub(crate) moved: bool,
    /// The creature's file when it was grabbed, if it has one.
    text: Option<String>,
    /// What was sculpted, if that had to move to other parts of a bone.
    carved: Option<Vec<Vec<Scar>>>,
}

/// A creature on the table: its body, its pose, its scars, and the hand that
/// changes them.
pub struct Studio {
    pub(crate) armature: Armature,
    pub(crate) shades: Shades,
    /// The creature's file. It takes the same moves as the armature.
    pub(crate) document: Option<Document>,
    /// Whether it bends its first hinge when it is played without a pose.
    flexes: bool,
    /// The joints that can be grabbed.
    pub(crate) points: Vec<JointId>,
    pub(crate) pose: Pose,
    /// What the next drag does to it.
    pulling: Pull,
    growth: Growth,
    drawn: Drawn,
    /// Whether what is done on one side happens on the other too.
    mirror: bool,
    pub(crate) flesh: Field,
    /// One entry per stroke. A stroke that slips off the flesh and lands
    /// elsewhere leaves several scars.
    pub(crate) strokes: Vec<Vec<Scar>>,
    /// How many strokes the creature came with. Undo stops there.
    opened: usize,
    /// What its files held when it was opened or last saved.
    clean: Option<[String; 2]>,
    /// What each pull on a joint replaced, with the number of strokes there were by
    /// then.
    changes: Vec<(usize, Change)>,
    undone: Vec<Edit>,
    /// What plugins did in one go: how many edits there were before and after, and whether
    /// it is undone.
    transactions: Vec<([usize; 2], [usize; 2], bool)>,
    /// Strokes that one drag made on linked limbs, and that are undone together.
    bundles: Vec<Range<usize>>,
    /// The limbs that get what is sculpted on any of them, by their names.
    linked: Vec<Arc<str>>,
    /// Whether a stroke on one segment of a bone goes on the others too.
    all_segments: bool,
    /// The limb that others are to be made like, by the joint that it starts at.
    finished: Option<Arc<str>>,
    /// Whether copies replace what was done to the others on their own.
    starts_over: bool,
    /// The limbs that were made like it since, which are one step to undo together.
    duplicated: Option<duplicates::Run>,
    /// How everything was before the slider that is being made.
    mark: Option<Mark>,
    handles: Vec<Handle>,
    pub(crate) grab: Option<Grab>,
    /// The part or dial in the hand. A joint can be in hand along with it, see `grab`.
    in_hand: InHand,
    /// The strokes in the current pose.
    strands: Vec<Vec<Strand>>,
    scars: ScarRelief,
    brush: f32,
    /// All sculpting, in one layer on the skin.
    clay: Arc<Clay>,
    /// How deep down in the body the work is.
    depth: Anatomy,
    /// The clay on the skin while the work is on the bones, and the other way around.
    aside: Option<Arc<Clay>>,
    wardrobe: Wardrobe,
    dressing: Dressing,
    /// Clay on its way to where it is kept, and the folder for that.
    shelving: Option<Shelving>,
    shelves: Option<PathBuf>,
    /// New clay that is being made while the old one is still in use.
    remake: Option<Remake>,
    /// The same for plates that have another shape now.
    plates_remake: Option<mpsc::Receiver<Vec<Arc<Clay>>>>,
    /// Which strokes were made at once and are still one in the clay.
    in_one: Vec<Range<usize>>,
    /// The clay of the sliders that have sculpting.
    sheets: sheets::Sheets,
    surveys: Surveys,
    /// Whether that may take its time. If not, everything waits for the clay.
    in_background: bool,
    /// Whether the clay may not go with the creature anymore.
    is_clay_due: bool,
    /// The clay on each plate that was sculpted.
    shells: Vec<Arc<Clay>>,
    brushes: Brushes,
    /// How hard the pen presses, up to 1.
    press: f32,
    masks: Masks,
    tints: tints::Tints,
    solid: Solid,
    pads: pads::Pads,
    veins: VeinHand,
    hair: Hair,
    sculpting: Option<Sculpting>,
    /// The stroke that was picked to be changed.
    picked_stroke: Option<PickedStroke>,
    /// The same as `strands` for scars that are sculpted into the clay. They are only to find
    /// those by, so they wait until somebody looks.
    wounds: OnceCell<Vec<Vec<Strand>>>,
    /// Where all strokes run, until something moves.
    courses: RefCell<Option<Vec<Course>>>,
    /// Whether the clay was made once more to know what each stroke did.
    has_recalled: bool,
    /// How big the creature was when it came, for the width of brushes.
    size: f32,
    /// A muscle in the hand.
    pub(crate) flexing: Option<Flexing>,
    /// The flesh in the hand, to make the creature bonier or plumper.
    pub(crate) kneading: Option<Kneading>,
    pub(crate) fattens_spot: bool,
    /// Whether the Fat tool puts guts in, and those in hand.
    stuffs: bool,
    sac_grab: Option<sacs::SacGrab>,
    sac_in_hand: Option<Arc<str>>,
    /// Whether the Shape tool only changes the skin near the pointer, and how much of it.
    pub(crate) shapes_spot: bool,
    pub(crate) pinch_size: f32,
    /// The side of a body in the hand, to make it wider or deeper.
    pub(crate) molding: Option<Molding>,
    pub(crate) pinch: Option<Pinch>,
    pub(crate) side_pull: Option<SidePull>,
    /// The pose to go back to after playing.
    resting: Option<Pose>,
    /// What the creature does, from key pose to key pose.
    moves: Arc<[Move]>,
    /// The frame of a move that it shows, while the pose to go back to waits.
    stage: Option<Stage>,
    /// Where the pointer last touched the flesh, and the smoothed tip behind it.
    touch: Option<(Vec3, Vec3)>,
    /// Whether the plate tool draws ribs only.
    draws_ribs: bool,
    /// Loose plates in the middle of a swing.
    sway: Sway,
    loose: jiggle::LooseSkin,
    takes: takes::Takes,
    weight: weight::Weight,
    standing: standing::Standing,
    /// The ground that the flesh has been pressed on since it last changed.
    stood: Option<flesh_kernel::Floor>,
    /// Every fan that was made since the creature was opened, in each shape that it had.
    fans: Vec<Made>,
    /// Which of them can be tuned, and after which change that was.
    fan_found: Cell<(Option<[usize; 3]>, Option<usize>)>,
    /// How big the muscle of the selected limb is, and which limb that was.
    pub(crate) muscle_found: Cell<(Option<usize>, Option<f32>)>,
    /// What the next one is.
    feature: Option<Feature>,
    /// The pull at the skin that was in hand last.
    tug_in_hand: Option<Arc<str>>,
    /// Whether a drag for an expression takes hold of skin wherever it starts.
    pulls_skin: bool,
    /// Whether all eyes do what one of them is posed to do.
    eyes_together: bool,
    /// The pose to go back to when the expression that is being made is done, and the body
    /// that it was for.
    posed_before: Option<(Armature, Pose)>,
    /// How many changes there were before the expression that is being made.
    expressed_from: usize,
    /// The head whose mouth was in hand last.
    mouth_in_hand: Option<Arc<str>>,
    /// The skin between limbs that was selected last.
    web_in_hand: Option<Arc<str>>,
    webbing: webbing::Webbing,
    /// The eye that was in hand last.
    eye_in_hand: Option<Arc<str>>,
    /// What can be dragged out of the body, and which one is next.
    pieces: Vec<Ready>,
    piece: Option<String>,
    /// The shape of the next fan.
    fan_shape: FanShape,
    /// Whether the dials are for that, and not for the last one.
    fan_is_next: bool,
    limb_grip: Option<Grip>,
    open_solid: solid_gizmo::OpenSolid,
    /// Where the selected limb comes out of the body, until something moves.
    limb_root: RefCell<Option<LimbRoot>>,
    limb_measure: RefCell<Option<Measure>>,
    /// How long the limb was when its dial was grabbed.
    limb_length: f32,
    /// Whether the dial sets limits, and does not pose.
    sets_limits: bool,
    /// The joint that was turned last with one of its handles, which one, and whether back.
    last_turn: Option<(JointId, TurnGrip, bool)>,
    row: Option<Row>,
    split: Option<cleave::Split>,
    /// Whether the next drag with Select pulls out a row.
    pulls_row: bool,
    /// The parts that are selected together, if there are several.
    group: Vec<Part>,
    /// The limbs that show while the rest is hidden, and what that looks like.
    isolated: Option<isolate::Isolated>,
    hidden: isolate::HiddenGroups,
    seen: OnceCell<Option<Field>>,
    /// The creature without what is on hidden edit layers, if anything is.
    shown: Option<Field>,
    /// Where a plate is being drawn.
    sketch: Option<Strand>,
    /// What is being drawn, on the other side.
    reflection: Vec<Strand>,
    /// The plate that was in hand last.
    picked: Option<Arc<str>>,
    /// Or the beat.
    picked_beat: Option<Arc<str>>,
    /// The strung muscle that was in hand last.
    picked_strap: Option<Arc<str>>,
    /// Strung muscles that are selected together. They only count while
    /// `picked_strap` is one of them.
    picked_muscles: Vec<Arc<str>>,
    muscle_kind: MuscleKind,
}

/// How near a joint a hand on the flesh holds the joint itself, next to how thick it is.
const ON_JOINT: f32 = 1.5;
/// How much further than the pointer a joint goes at most.
const MOST_LEVER: f32 = 4.0;

impl Studio {
    const BRUSH: f32 = 0.0065;
    /// The narrowest and widest strokes.
    pub const BRUSHES: [f32; 2] = [0.002, 0.02];

    /// # Panics
    ///
    /// If the armature is not valid.
    pub fn new(armature: Armature) -> Self {
        let flesh = armature.compile().expect("the armature is valid");
        let points = armature
            .joints(&Pose::default())
            .into_iter()
            .map(|(joint, _)| joint)
            .collect();
        let mut studio = Self {
            armature,
            shades: Shades::STANDARD,
            document: None,
            flexes: true,
            points,
            pose: Pose::default(),
            pulling: Pull::default(),
            growth: Growth::default(),
            drawn: Drawn::default(),
            mirror: false,
            strokes: Vec::new(),
            opened: 0,
            clean: None,
            changes: Vec::new(),
            undone: Vec::new(),
            transactions: Vec::new(),
            bundles: Vec::new(),
            linked: Vec::new(),
            all_segments: false,
            finished: None,
            starts_over: false,
            duplicated: None,
            mark: None,
            handles: Vec::new(),
            grab: None,
            in_hand: InHand::default(),
            strands: Vec::new(),
            scars: ScarRelief::default(),
            brush: Self::BRUSH,
            clay: Arc::new(Clay::new(flesh.clone())),
            depth: Anatomy::default(),
            aside: None,
            wardrobe: Wardrobe::default(),
            dressing: Dressing::default(),
            remake: None,
            plates_remake: None,
            in_one: Vec::new(),
            sheets: sheets::Sheets::default(),
            surveys: Surveys::default(),
            shelving: None,
            // Tests leave the real one alone.
            shelves: larder::folder().filter(|_| !cfg!(test)),
            in_background: false,
            is_clay_due: false,
            shells: Vec::new(),
            brushes: Brushes::default(),
            press: 1.0,
            masks: Masks::default(),
            tints: tints::Tints::default(),
            solid: Solid::default(),
            pads: pads::Pads::default(),
            veins: VeinHand::default(),
            hair: Hair::default(),
            sculpting: None,
            picked_stroke: None,
            wounds: OnceCell::default(),
            courses: RefCell::default(),
            has_recalled: false,
            size: flesh.bounding_sphere().1,
            flexing: None,
            kneading: None,
            fattens_spot: false,
            stuffs: false,
            sac_grab: None,
            sac_in_hand: None,
            shapes_spot: false,
            pinch_size: crate::shape::PINCH,
            molding: None,
            pinch: None,
            side_pull: None,
            resting: None,
            moves: Arc::new([]),
            stage: None,
            touch: None,
            draws_ribs: false,
            sway: Sway::default(),
            loose: jiggle::LooseSkin::default(),
            takes: Default::default(),
            weight: Default::default(),
            standing: Default::default(),
            stood: None,
            fans: Vec::new(),
            fan_found: Cell::default(),
            muscle_found: Cell::default(),
            feature: None,
            tug_in_hand: None,
            pulls_skin: false,
            eyes_together: false,
            posed_before: None,
            expressed_from: 0,
            mouth_in_hand: None,
            web_in_hand: None,
            webbing: webbing::Webbing::default(),
            eye_in_hand: None,
            pieces: Vec::new(),
            piece: None,
            fan_shape: FanShape::default(),
            fan_is_next: false,
            limb_grip: None,
            open_solid: None,
            limb_root: RefCell::default(),
            limb_measure: RefCell::default(),
            limb_length: 0.0,
            sets_limits: false,
            last_turn: None,
            row: None,
            split: None,
            pulls_row: false,
            group: Vec::new(),
            isolated: None,
            hidden: isolate::HiddenGroups::default(),
            seen: OnceCell::new(),
            shown: None,
            sketch: None,
            reflection: Vec::new(),
            picked: None,
            picked_beat: None,
            picked_strap: None,
            picked_muscles: Vec::new(),
            muscle_kind: MuscleKind::default(),
            flesh,
        };
        studio.handles = studio.find_handles(&Pose::default());
        studio
    }

    /// Puts a creature from a file on the table, with its scars and in its pose.
    /// Nothing that is done to it is on disk until it is [saved](Self::save). Returns
    /// `None` if it has nothing to draw.
    pub fn open(document: Document) -> Option<Self> {
        Self::open_with(document, false)
    }

    /// The same, but without waiting for its sculpting. That appears some time after, if
    /// [`tend_clay`](Self::tend_clay) is called now and then.
    pub fn open_quickly(document: Document) -> Option<Self> {
        Self::open_with(document, true)
    }

    /// Waits for all that is made on the side, and tells how far it is. Returns false if it was
    /// given up. For another thread than the window's.
    pub fn make_whole(&mut self, progress: &Progress) -> bool {
        progress.set([0, self.strokes.len()]);
        loop {
            if progress.is_off() {
                return false;
            }
            let has_changed = self.tend_clay();
            if !has_changed && !self.is_remaking() {
                break;
            }
            thread::sleep(Duration::from_millis(2));
        }
        // What the first image and the first touch would have to work out.
        self.seen();
        true
    }

    /// Whether slow work happens on the side.
    pub fn is_hurrying(&self) -> bool {
        self.in_background
    }

    /// From now on it does not wait for clay that can be made on the side, like a creature
    /// that was [opened quickly](Self::open_quickly).
    pub fn hurry(&mut self) {
        self.in_background = true;
    }

    fn open_with(document: Document, in_background: bool) -> Option<Self> {
        let mut studio = Self::lay_out(document)?;
        studio.in_background = in_background;
        if !in_background {
            studio.follow_pads();
        }
        studio.repose();
        studio.set_clean();
        Some(studio)
    }

    /// Everything that is in the file, but nothing that is worked out from it yet.
    fn lay_out(document: Document) -> Option<Self> {
        let body = document.build();
        let points = own_points(&body);
        let mut studio = Self::new(body.armature?);
        studio.points = points;
        let carving = document.carving();
        studio.pose = carving.stance().pose(&studio.armature);
        studio.moves = carving.moves.clone().into();
        studio.strokes = carving.strokes.clone();
        studio.opened = studio.strokes.len();
        studio.masks.labels = carving.masks.clone();
        studio.mirror = carving.mirror;
        studio.standing.set = carving.floor;
        studio.document = Some(document);
        studio.flexes = false;
        Some(studio)
    }

    /// The same for work that was never saved, and still is not.
    pub fn restore(path: &Path, draft: Draft) -> Result<Option<Self>, LoadError> {
        Self::restore_with(path, draft, false)
    }

    /// The same as [`open_quickly`](Self::open_quickly), for that.
    pub fn restore_quickly(path: &Path, draft: Draft) -> Result<Option<Self>, LoadError> {
        Self::restore_with(path, draft, true)
    }

    fn restore_with(
        path: &Path,
        draft: Draft,
        in_background: bool,
    ) -> Result<Option<Self>, LoadError> {
        let saved = draft.saved.clone();
        let studio = Self::open_with(Document::restore(path, draft)?, in_background);
        Ok(studio.map(|studio| Self {
            clean: Some(saved),
            ..studio
        }))
    }

    /// What would be lost if the creature were put away now.
    pub fn unsaved(&self) -> Option<Draft> {
        self.unsaved_in(self.contents())
    }

    /// Starts to work that out on the side, unless there is no file that it could go in.
    /// [`Studio::unsaved_in`] takes what arrives.
    pub fn write_aside(&self) -> Option<mpsc::Receiver<[String; 2]>> {
        let work = self.document.as_ref()?.contents_aside(self.carving());
        let (done, texts) = mpsc::channel();
        // Nobody may be waiting for it any more.
        thread::spawn(move || done.send(work()));
        Some(texts)
    }

    /// What would be lost if the creature were put away while it is like in these texts.
    pub fn unsaved_in(&self, texts: Option<[String; 2]>) -> Option<Draft> {
        if texts == self.clean {
            return None;
        }
        Some(Draft {
            texts: texts?,
            saved: self.document.as_ref()?.saved(),
        })
    }

    /// The creature at rest with all that was sculpted on it.
    pub fn resting_flesh(&self) -> Field {
        let shown = self.shown_armature().compile();
        let mut flesh = shown.expect("the armature is valid");
        let pelt = self.right_pelt(&flesh);
        let clay = self.clay_on_skin();
        flesh.set_shades(self.shades);
        flesh.set_stiff(self.stiff());
        flesh.set_clay(Some(clay));
        flesh.set_shells(&self.shells);
        flesh.set_hide(pelt.as_deref());
        flesh
    }

    /// All scars and sculpting, one stroke of the hand after the other.
    pub fn strokes(&self) -> &[Vec<Scar>] {
        &self.strokes
    }

    pub fn armature(&self) -> &Armature {
        &self.armature
    }

    /// The clay that all of it is made of where nobody painted it.
    pub fn shades(&self) -> &Shades {
        &self.shades
    }

    /// Makes the creature of clay of another color, given as light. Only what nobody painted
    /// changes. It belongs to the artist's window, and not to the creature, so it is neither saved
    /// nor undone. Returns whether anything changed.
    pub fn set_clay(&mut self, base: Vec3) -> bool {
        let shades = Shades::of(base);
        if shades == self.shades {
            return false;
        }
        self.shades = shades;
        self.wear_hide();
        true
    }

    /// Whether this creature can be saved. The demo arm has no file to go in.
    pub fn can_save(&self) -> bool {
        self.document.is_some()
    }

    /// Whether anything about the creature would be lost if it were put away now.
    /// Undoing all changes since the last save leaves nothing to lose.
    pub fn is_unsaved(&self) -> bool {
        self.contents() != self.clean
    }

    /// What its files held when it was opened or last saved.
    pub(crate) fn clean_texts(&self) -> Option<&[String; 2]> {
        self.clean.as_ref()
    }

    /// Counts the creature as something to lose, whatever it is like.
    pub(crate) fn set_unsaved(&mut self) {
        self.clean = None;
    }

    /// How big the creature was when it came.
    pub(crate) fn size_at_first(&self) -> f32 {
        self.size
    }

    pub(crate) fn set_size_at_first(&mut self, size: f32) {
        self.size = size;
    }

    /// Whether it bends by itself when it is played.
    pub(crate) fn flexes(&self) -> bool {
        self.flexes
    }

    /// Counts the creature as it is now as nothing to lose.
    pub fn set_clean(&mut self) {
        self.clean = self.contents();
    }

    /// Writes the creature, its scars and its pose to its files. This and
    /// [`save_as`](Self::save_as) are all that ever does.
    pub fn save(&mut self) -> Result<(), SaveError> {
        let floor = self.standing.set;
        self.settle_floor();
        let carving = self.carving();
        if let Some(document) = &mut self.document {
            if let Err(error) = document.save_carving(&carving) {
                // Nothing came of it, so nothing is different from the file either.
                self.standing.set = floor;
                return Err(error);
            }
            self.set_clean();
            self.shelve_clay();
            self.shelve_looks();
        }
        Ok(())
    }

    /// The creature's file, if it has one.
    pub(crate) fn document(&self) -> Option<&Document> {
        self.document.as_ref()
    }

    /// Writes the creature to other files and carries on in those.
    pub fn save_as(&mut self, path: &Path) -> Result<(), SaveError> {
        if let Some(document) = &mut self.document {
            document.save_as(path)?;
        }
        self.save()
    }

    /// An older file that is not needed any more. See [`Document::take_merged`].
    pub fn take_merged(&mut self) -> Option<PathBuf> {
        self.document.as_mut()?.take_merged()
    }

    /// What saving would write, or `None` for the demo arm.
    pub fn contents(&self) -> Option<[String; 2]> {
        let document = self.document.as_ref()?;
        Some(document.contents(&self.carving()))
    }

    /// The scars and the pose, also while something else is playing.
    fn carving(&self) -> Carving {
        let pose = &self.pose_apart();
        Carving {
            mirror: self.mirror,
            moves: self.moves.to_vec(),
            floor: self.standing.set,
            masks: self.masks.labels.clone(),
            strokes: self.strokes.clone(),
            ..Carving::posed(Stance::of(&self.armature, pose))
        }
    }

    /// The creature as it stands there, with everything that shows on it.
    pub fn standing_flesh(&self) -> Field {
        let mut flesh = self.flesh().clone();
        flesh.set_joint_detail(Some(Arc::new(self.scars.clone())));
        flesh.with_shortcuts()
    }

    pub fn scars(&self) -> &ScarRelief {
        &self.scars
    }

    pub fn handles(&self) -> &[Handle] {
        &self.handles
    }

    /// The handle that shows up closest to a point of the image, if any is within
    /// `reach`. All in window heights, as for [`OrbitCamera::ray`].
    pub fn handle_near(&self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> Option<usize> {
        self.handles_near(camera, at, reach).next()
    }

    /// The same, but those on the limb of the selected joint go before others. Where many
    /// limbs start in one place, that is how to get at one of them.
    pub fn handle_near_on(
        &self,
        selected: Option<usize>,
        camera: &OrbitCamera,
        at: [f32; 2],
        reach: f32,
    ) -> Option<usize> {
        let limb = |handle: usize| self.handle_name(handle).rsplit_once('.').map(|name| name.0);
        let own = selected.and_then(limb);
        let mut near = self.handles_near(camera, at, reach);
        let on_it = near.find(|handle| own.is_some() && limb(*handle) == own);
        on_it.or_else(|| self.handle_near(camera, at, reach))
    }

    /// The same without markers. What another part of the body is in front of cannot be seen
    /// then, and nobody means to grab it.
    pub fn handle_in_sight_near(
        &self,
        selected: Option<usize>,
        camera: &OrbitCamera,
        at: [f32; 2],
        reach: f32,
    ) -> Option<usize> {
        let first = self.handle_near_on(selected, camera, at, reach);
        let mut near = first
            .into_iter()
            .chain(self.handles_near(camera, at, reach));
        near.find(|handle| Some(*handle) == selected || !self.is_covered(*handle, camera))
    }

    /// Whether there is more flesh in front of a joint than its own.
    fn is_covered(&self, handle: usize, camera: &OrbitCamera) -> bool {
        let handle = &self.handles[handle];
        let eye = camera.eye();
        let away = handle.position - eye;
        let Some(ray) = away.try_normalize() else {
            return false;
        };
        let thick = self.armature.joint_at_rest(handle.joint).radius;
        let thick = thick * self.armature.aspect(handle.joint).max(1.0);
        let hit = self.seen().raycast(eye, ray);
        hit.is_some_and(|hit| hit.distance(eye) < away.length() - OWN_FLESH * thick)
    }

    /// All within `reach`, the closest first.
    fn handles_near(
        &self,
        camera: &OrbitCamera,
        at: [f32; 2],
        reach: f32,
    ) -> impl Iterator<Item = usize> {
        let [_, _, forward] = camera.axes();
        let eye = camera.eye();
        let near = self
            .handles
            .iter()
            .enumerate()
            .filter(|(_, handle)| (handle.position - eye).dot(forward) > 0.0)
            .filter(|(_, handle)| self.shows_joint(handle.joint))
            .filter(|(i, _)| !self.is_tucked(*i))
            .map(|(i, handle)| {
                let [x, y] = camera.locate(handle.position);
                (i, (x - at[0]).hypot(y - at[1]))
            })
            .filter(|(_, away)| *away <= reach);
        let mut near: Vec<_> = near.collect();
        near.sort_by(|a, b| a.1.total_cmp(&b.1));
        near.into_iter().map(|(i, _)| i)
    }

    /// The ends of the bone that leads to a joint.
    pub fn bone_to(&self, handle: usize) -> Option<[Vec3; 2]> {
        let bone = &self.flesh().part(self.handle_name(handle))?.posed;
        Some([bone.start(), bone.end()])
    }

    /// The ends of the bone that shows up closest to a point of the image, if any is within
    /// `reach`. All in window heights.
    pub fn bone_near(&self, camera: &OrbitCamera, at: [f32; 2], reach: f32) -> Option<[Vec3; 2]> {
        let [_, _, forward] = camera.axes();
        let is_ahead = |p: Vec3| (p - camera.eye()).dot(forward) > 0.0;
        let at = Vec2::from(at);
        let bones = self.seen().parts().iter().filter(|part| !part.is_muscle);
        bones
            .map(|part| [part.posed.start(), part.posed.end()])
            .filter(|ends| ends.iter().copied().all(is_ahead))
            .map(|ends| {
                let [start, end] = ends.map(|p| Vec2::from(camera.locate(p)));
                let way = end - start;
                let t = (at - start).dot(way) / way.length_squared().max(1e-12);
                (ends, (start + way * t.clamp(0.0, 1.0)).distance(at))
            })
            .filter(|(_, away)| *away <= reach)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(ends, _)| ends)
    }

    /// The ends of the bone in the flesh under a ray.
    pub fn bone_ends_under(&self, origin: Vec3, ray: Vec3) -> Option<[Vec3; 2]> {
        let hit = self.seen().raycast(origin, ray)?;
        let weights = self.seen().weights(hit, 0.0);
        let bones = weights.iter().filter(|(part, _)| !part.is_muscle);
        let (part, _) = bones.max_by(|a, b| a.1.total_cmp(&b.1))?;
        Some([part.posed.start(), part.posed.end()])
    }

    /// The handle that a hand on the flesh under a ray would take hold of: the nearest
    /// on that limb, or with `outward`, the next one toward its end.
    ///
    /// What is hard on it, such as a spine, only counts if it is what the ray hits. A leg can
    /// have dozens, and one of them is always closer than the joints of the leg.
    pub fn handle_under(&self, origin: Vec3, ray: Vec3, outward: bool) -> Option<usize> {
        let (_, end) = self.held_bone(origin, ray)?;
        self.handle_beside(end, origin, ray, outward)
    }

    /// The same for what Pose takes hold of, which is never something that only sits on a limb.
    pub fn handle_to_pull(&self, origin: Vec3, ray: Vec3) -> Option<usize> {
        let (hit, end) = self.held_bone(origin, ray)?;
        let end = self.carrier(end, hit);
        if self.armature.is_solid(end) {
            return self.handle_of(end);
        }
        self.handle_beside(end, origin, ray, false)
    }

    fn handle_beside(&self, end: JointId, origin: Vec3, ray: Vec3, outward: bool) -> Option<usize> {
        let piece = self.armature.solid_root(end);
        let piece = piece.map(|first| self.armature.solid_piece(first));
        let is_hit = |handle: &Handle| match &piece {
            Some(piece) => piece.contains(&handle.joint),
            None => !self.armature.is_solid(handle.joint),
        };
        // The nearest in the image, because that is where the artist sees the joints.
        let away = |handle: &Handle| (handle.position - origin).normalize().distance(ray);
        let nearest = |outward: bool| {
            let along = |handle: &Handle| {
                self.leads_to(end, handle.joint) || !outward && self.leads_to(handle.joint, end)
            };
            let handles = self.handles.iter().enumerate();
            handles
                .filter(|(_, handle)| along(handle) && self.shows_joint(handle.joint))
                .filter(|(_, handle)| is_hit(handle))
                .map(|(i, handle)| (i, away(handle)))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(i, _)| i)
        };
        nearest(outward)
            .or_else(|| nearest(false))
            .or_else(|| self.handle_of(end))
    }

    /// Where a ray meets the flesh, and the joint at the end of the bone there.
    fn held_bone(&self, origin: Vec3, ray: Vec3) -> Option<(Vec3, JointId)> {
        let hit = self.seen().raycast(origin, ray)?;
        let solid = self.seen().plate_at(hit).filter(|plate| plate.is_limb);
        let name = match solid {
            Some(solid) => solid.name.clone(),
            None => {
                let weights = self.seen().weights(hit, 0.0);
                let (part, _) = weights.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
                part.name.clone()
            }
        };
        let end = match name.split_once('/') {
            Some((limb, _)) => self.end_beside(limb, hit),
            None => self.armature.find(&name),
        };
        Some((hit, end?))
    }

    /// The joint at the end of that bone of a divided limb which is nearest to a point. The
    /// segments go on across the joints, so their names don't tell.
    fn end_beside(&self, limb: &str, p: Vec3) -> Option<JointId> {
        let joints = self.armature.joints(&self.pose);
        let place = |joint| {
            let mut all = joints.iter();
            all.find(|(at, _)| *at == joint).map(|(_, place)| *place)
        };
        let is_on = |joint: &JointId| {
            let name = self.armature.name(*joint);
            name.split('.').next() == Some(limb)
        };
        let away = |joint: JointId| {
            let [from, to] = [place(self.armature.parent_of(joint)?)?, place(joint)?];
            let along = to - from;
            let t = (p - from).dot(along) / along.length_squared().max(1e-12);
            Some((joint, p.distance(from + t.clamp(0.0, 1.0) * along)))
        };
        let joints = joints.iter().map(|(joint, _)| *joint).filter(is_on);
        let nearest = joints.filter_map(away).min_by(|a, b| a.1.total_cmp(&b.1));
        nearest.map(|(joint, _)| joint)
    }

    /// How far a joint is turned.
    #[cfg(test)]
    pub(crate) fn turn_of(&self, name: &str) -> glam::Quat {
        self.pose.rotation(self.armature.find(name).unwrap())
    }

    /// What swings when a handle is pulled in Pose.
    #[cfg(test)]
    pub(crate) fn pivot_name(&self, handle: usize) -> Option<String> {
        let pivot = self
            .armature
            .swings_from(&self.pose, self.handles[handle].joint)?;
        Some(self.armature.name(pivot).to_owned())
    }

    /// The handle to pull at so that what is under a ray swings from where it starts: a hand
    /// from its wrist, a forearm from its elbow. Right on a joint, it is that joint.
    pub fn handle_to_swing(&self, origin: Vec3, ray: Vec3) -> Option<usize> {
        Some(self.swung_under(origin, ray)?.0)
    }

    /// That handle, and whether the hand is away from any joint. Only while a drag pulls.
    fn swung_under(&self, origin: Vec3, ray: Vec3) -> Option<(usize, bool)> {
        if self.pulling != Pull::Reach {
            return None;
        }
        let (hit, end) = self.held_bone(origin, ray)?;
        let end = self.carrier(end, hit);
        let away = |handle: &Handle| handle.position.distance(hit);
        let is_on = |handle: &Handle| {
            let thick = self.armature.joint_at_rest(handle.joint).radius;
            self.leads_to(handle.joint, end)
                && away(handle) < ON_JOINT * thick
                && !self.armature.is_solid(end)
        };
        let handles = || self.handles.iter().enumerate();
        let on = handles().filter(|(_, handle)| is_on(handle));
        let on = on.min_by(|a, b| away(a.1).total_cmp(&away(b.1)));
        let swings = on.is_none();
        let own = || Some(self.handle_of(end)?).map(|i| (i, &self.handles[i]));
        let (found, handle) = on.or_else(own)?;
        let can_reach = self.armature.can_reach(handle.joint);
        can_reach.then_some((found, swings))
    }

    /// Whether `joint` is `from` or somewhere beyond it.
    fn leads_to(&self, from: JointId, joint: JointId) -> bool {
        let mut at = Some(joint);
        while let Some(joint) = at {
            if joint == from {
                return true;
            }
            at = self.armature.parent_of(joint);
        }
        false
    }

    /// The joints that would go if a handle was cut off. Empty for the one that the
    /// body starts from.
    pub fn beyond(&self, handle: usize) -> Vec<Vec3> {
        let from = self.handles[handle].joint;
        if from == Armature::ROOT {
            return Vec::new();
        }
        let twin = self.other(self.armature.name(from));
        let twin = twin.and_then(|twin| self.armature.find(&twin));
        let gone = |h: &&Handle| {
            self.leads_to(from, h.joint) || twin.is_some_and(|twin| self.leads_to(twin, h.joint))
        };
        self.handles
            .iter()
            .filter(gone)
            .map(|h| h.position)
            .collect()
    }

    /// The name of a handle's joint. It stays the same when other joints come and go.
    pub fn handle_name(&self, handle: usize) -> &str {
        self.armature.name(self.handles[handle].joint)
    }

    pub fn handle_named(&self, name: &str) -> Option<usize> {
        let joint = self.armature.find(name)?;
        self.handles.iter().position(|h| h.joint == joint)
    }

    /// Takes hold of a handle with the pointer at `ray`.
    pub fn grab(&mut self, handle: usize, camera: &OrbitCamera, ray: Vec3, tool: Tool) {
        let Handle { joint, position } = self.handles[handle];
        let [_, _, facing] = camera.axes();
        // The marker is drawn on the skin, and from the side a hip comes out of that.
        if tool == Tool::Grow
            && joint_is_inside(&self.armature, joint)
            && self.grab_flank(camera, ray)
        {
            return;
        }
        let mut grab = self.hold(joint, tool, position, facing);
        let under = grab.under(camera.eye(), ray).unwrap_or(position);
        grab.offset = position - under;
        if tool == Tool::Grow {
            grab.bud = Some(self.bud_at(joint));
        }
        let lead = reshape::attached(&self.armature, joint);
        if tool == Tool::Stretch && self.armature.is_sprout(lead) {
            grab.skin = self.skin_without(lead);
        }
        self.grab = Some(grab);
    }

    /// Takes hold of the flesh under `ray` to pose it. What is there swings from where it
    /// starts, and the rest of the limb stays. Returns false where there is nothing to swing:
    /// beside the creature, right on a joint, or with ends that are tied or pinned.
    pub fn grab_to_swing(&mut self, camera: &OrbitCamera, ray: Vec3) -> bool {
        let Some((handle, true)) = self.swung_under(camera.eye(), ray) else {
            return false;
        };
        let Handle { joint, position } = self.handles[handle];
        let Some(pivot) = self.armature.swings_from(&self.pose, joint) else {
            return false;
        };
        let twin = self.other(self.armature.name(pivot));
        let twin = twin.and_then(|twin| self.armature.find(&twin));
        let mut pins = self.pose.pins().iter();
        let is_pinned = pins.any(|pin| {
            self.leads_to(pivot, *pin) || twin.is_some_and(|twin| self.leads_to(twin, *pin))
        });
        if is_pinned || !self.armature.bonds().is_empty() {
            return false;
        }
        self.grab(handle, camera, ray, Tool::Pose);
        let [_, _, facing] = camera.axes();
        if let Some(mut grab) = self.grab.take() {
            grab.swings = true;
            grab.lever = self.lever(pivot, position, position - grab.offset, facing);
            self.grab = Some(grab);
        }
        true
    }

    /// How much further a joint goes than the place where the hand is, if both swing around
    /// `pivot`. So the flesh stays under the pointer.
    fn lever(&self, pivot: JointId, at: Vec3, hand: Vec3, facing: Vec3) -> f32 {
        let Some(pivot) = self.handle_of(pivot).map(|handle| self.handles[handle]) else {
            return 1.0;
        };
        let [whole, part] = [at, hand].map(|at| (at - pivot.position).reject_from(facing));
        let share = part.dot(whole) / whole.length_squared();
        if share.is_finite() && share > 0.0 {
            (1.0 / share).clamp(1.0, MOST_LEVER)
        } else {
            1.0
        }
    }

    pub(crate) fn hold(&self, joint: JointId, tool: Tool, from: Vec3, facing: Vec3) -> Grab {
        Grab {
            joint,
            tool,
            before: self.body(),
            pose: self.pose.clone(),
            flesh: self.flesh().clone(),
            from,
            facing,
            offset: Vec3::ZERO,
            lever: 1.0,
            swings: false,
            to: from,
            follow: Follow::Limb,
            pull: self.pulling,
            line: None,
            thicker: 1.0,
            skin: None,
            bud: None,
            grown: None,
            moved: false,
            text: self.document.as_ref().map(Document::text),
            carved: None,
        }
    }

    pub(crate) fn body(&self) -> Body {
        Body {
            armature: self.armature.clone(),
            points: self.points.clone(),
        }
    }

    /// The bone that a head is on, and how far the skin of the head is from it, if that is
    /// what is there.
    fn skull_under(&self, hit: Vec3) -> Option<(&flesh_kernel::Part, f32)> {
        let head = self.flesh().head_at(hit)?;
        let mut heads = self.armature.heads().iter();
        let own = heads.find(|own| own.name == head.name)?;
        let mut parts = self.flesh().parts().iter();
        let part = parts.find(|part| part.name == own.home)?;
        Some((part, head.spot(hit).away))
    }

    /// Takes hold of the flesh under a ray, to [`pull`](Self::pull) a new limb out of
    /// it. The end of a limb gets longer instead. Returns false if the ray misses.
    pub fn grab_flesh(&mut self, camera: &OrbitCamera, ray: Vec3) -> bool {
        let Some(hit) = self.seen().raycast(camera.eye(), ray) else {
            return false;
        };
        // The skin of a head is not that of the bones under it.
        let head = self.skull_under(hit);
        let weights = self.seen().weights(hit, 0.0);
        let nearest = weights.iter().max_by(|a, b| a.1.total_cmp(&b.1));
        let Some(part) = head
            .map(|(part, _)| part)
            .or(nearest.map(|(part, _)| *part))
        else {
            return false;
        };
        let Some(end) = self.armature.find(&part.name) else {
            return false;
        };
        let bone = &part.posed;
        let t = bone.coords(hit).t.clamp(0.0, 1.0);
        let from = bone.start().lerp(bone.end(), t);
        let near_end =
            from.distance(bone.end()) < (0.6 * bone.radii()[1]).max(0.15 * bone.length());
        let mut bud = match self.armature.parent_of(end) {
            Some(parent)
                if head.is_some()
                    || !(near_end && self.armature.is_tip(end))
                        && !self.armature.is_sprout(end) =>
            {
                let [a, b] = [parent, end].map(|j| self.armature.joint_at_rest(j).radius);
                Bud {
                    from: parent,
                    toward: Some((end, t)),
                    base: None,
                    extend: false,
                    radius: LIMB * head.map_or(a + (b - a) * t, |(_, away)| EAR * away),
                }
            }
            _ => self.bud_at(end),
        };
        let [_, _, facing] = camera.axes();
        // It comes out level with the bone, so the limb is as long as it looks. But one
        // that is pulled out of a flank comes out level with that.
        let flank = self.flank(end, bone, from, hit, facing);
        let flank = flank.filter(|_| !bud.extend);
        let from = from + flank.map_or(Vec3::ZERO, |thick| inside(thick, bud.radius));
        if flank.is_some() {
            bud.base = Some(from);
        }
        let mut grab = self.hold(bud.from, Tool::Grow, from, facing);
        // A hip belongs at the side of a wide body and not in its middle.
        if !bud.extend
            && let Some(under) = grab.under(camera.eye(), ray)
        {
            let way = (under - from).normalize_or_zero();
            let thick = reach(bone, from, way);
            let aside = (under - from).clamp_length_max((thick - bud.radius).max(0.0));
            if aside.length() > 0.2 * thick {
                bud.base = Some(from + aside);
            }
        }
        grab.bud = Some(bud);
        self.grab = Some(grab);
        true
    }

    /// Takes hold of the flank of the body under the pointer. Returns false if that is not
    /// what is there.
    fn grab_flank(&mut self, camera: &OrbitCamera, ray: Vec3) -> bool {
        if !self.grab_flesh(camera, ray) {
            return false;
        }
        let [_, _, facing] = camera.axes();
        let is_flank = self.grab.as_ref().is_some_and(|grab| {
            let middle = grab.before.armature.middle();
            let base = grab.bud.and_then(|bud| bud.base);
            is_sideways(facing) && base.is_some_and(|base| (base.x - middle).abs() > 1e-4)
        });
        if !is_flank {
            self.grab = None;
        }
        is_flank
    }

    /// The way from a bone in the middle of the body out to the flank that the pointer is
    /// on, seen from the side. `None` for the back, the belly and any other view.
    pub(crate) fn flank(
        &self,
        end: JointId,
        bone: &flesh_kernel::TaperedCapsule,
        on_bone: Vec3,
        hit: Vec3,
        facing: Vec3,
    ) -> Option<Vec3> {
        if !is_sideways(facing) || !self.armature.is_in_middle(end) {
            return None;
        }
        let way = Vec3::X * (hit.x - on_bone.x).signum();
        let thick = reach(bone, on_bone, way);
        // Pulls near the edge of what the camera sees are for tails, crests and snouts.
        ((hit.x - on_bone.x).abs() > 0.6 * thick).then_some(way * thick)
    }

    /// What grows out of a joint: more of the limb that ends there, or a new one.
    fn bud_at(&self, joint: JointId) -> Bud {
        let extend = joint != Armature::ROOT && self.armature.is_tip(joint);
        let radius = self.armature.joint_at_rest(joint).radius;
        Bud {
            from: joint,
            toward: None,
            base: None,
            extend,
            radius: if extend { radius } else { radius * LIMB },
        }
    }

    /// The handle of the joint in hand, or of the end of the limb that is growing.
    pub fn held(&self) -> Option<usize> {
        let grab = self.grab.as_ref()?;
        let joint = match grab.bud {
            Some(_) => grab.grown?,
            None => grab.joint,
        };
        self.handles.iter().position(|h| h.joint == joint)
    }

    /// Moves the joint in hand to follow the pointer. The flesh and its scars come
    /// along. `follow` only matters when stretching.
    pub fn pull(&mut self, origin: Vec3, ray: Vec3, follow: Follow) {
        let Some(mut grab) = self.grab.take() else {
            return;
        };
        if let Some(under) = grab.under(origin, ray) {
            grab.to = grab.from + (under + grab.offset - grab.from) * grab.lever;
            grab.follow = follow;
            let to = grab.to;
            self.draw_on(&mut grab, origin, to);
            self.grab = Some(grab);
            self.carry_on();
        } else {
            self.grab = Some(grab);
        }
    }

    /// Makes the joint in hand thicker or thinner, or all of a limb that is just
    /// starting to grow. Does nothing to a pose.
    pub fn thicken(&mut self, factor: f32) {
        let Some(grab) = self.grab.as_mut().filter(|g| g.tool != Tool::Pose) else {
            return;
        };
        let radius = match grab.bud {
            Some(bud) => bud.radius,
            None => grab.before.armature.joint_at_rest(grab.joint).radius,
        };
        let [thin, thick] = THICKNESS;
        grab.thicker = (grab.thicker * factor).clamp(thin / radius, thick / radius);
        if let Some(line) = &grab.line
            && grab.bud.is_some()
        {
            grab.line = Some(line.drawn_again(radius * grab.thicker * self.drawn.reach()));
        }
        self.carry_on();
    }

    /// How thick the flesh is at a handle.
    pub fn thickness(&self, handle: usize) -> f32 {
        self.armature
            .joint_at_rest(self.handles[handle].joint)
            .radius
    }

    /// Makes the flesh at a handle this thick. Finish with
    /// [`drop_joint`](Self::drop_joint).
    pub fn set_thickness(&mut self, handle: usize, radius: f32) {
        let Handle { joint, position } = self.handles[handle];
        if self.grab.is_none() {
            self.grab = Some(self.hold(joint, Tool::Stretch, position, Vec3::Z));
        }
        self.thicken(radius / self.armature.joint_at_rest(joint).radius);
    }

    /// The handle of the joint that bends when this one is pulled about, whose tone
    /// matters: itself, or the one before the end of a limb. `None` if there is none.
    pub fn folding(&self, handle: usize) -> Option<usize> {
        let mut joint = self.handles.get(handle)?.joint;
        if self.armature.is_tip(joint) {
            joint = self.armature.parent_of(joint)?;
            while !self.points.contains(&joint) || self.armature.is_belly(joint) {
                joint = self.armature.parent_of(joint)?;
            }
        }
        let folds = self.armature.folds(joint);
        self.handles.iter().position(|h| folds && h.joint == joint)
    }

    /// The joint that the limb in hand has bent most since it was grabbed. Pulling a
    /// wrist bends the elbow. `None` if nothing is being posed.
    pub fn most_bent(&self) -> Option<usize> {
        let grab = self.grab.as_ref().filter(|grab| grab.tool == Tool::Pose)?;
        let bent = |handle: &Handle| {
            let [now, then] = [&self.pose, &grab.pose].map(|pose| pose.rotation(handle.joint));
            now.angle_between(then)
        };
        let handles = self.handles.iter().enumerate();
        let bent = handles
            .filter(|(_, handle)| self.armature.folds(handle.joint))
            .map(|(i, handle)| (i, bent(handle)))
            .filter(|(_, angle)| *angle > 0.02);
        Some(bent.max_by(|a, b| a.1.total_cmp(&b.1))?.0)
    }

    /// How firm the flesh is that folds at a handle, from 0 to 1.
    pub fn tone(&self, handle: usize) -> f32 {
        self.armature.joint_at_rest(self.handles[handle].joint).tone
    }

    /// Makes the flesh that folds at a handle softer or firmer. Returns false if the
    /// creature's file keeps it from changing. Finish with
    /// [`drop_joint`](Self::drop_joint).
    pub fn set_tone(&mut self, handle: usize, tone: f32) -> bool {
        let Handle { joint, position } = self.handles[handle];
        if self.grab.is_none() {
            self.grab = Some(self.hold(joint, Tool::Stretch, position, Vec3::Z));
        }
        let tone = (tone.clamp(0.0, 1.0) * 100.0).round() / 100.0;
        let twin = self.other(self.armature.name(joint));
        if let Some(document) = &mut self.document {
            if !document.set_tone(self.armature.name(joint), tone) {
                return false;
            }
            if let Some(twin) = twin {
                document.also(|document| document.set_tone(&twin, tone));
            }
            let Some(armature) = document.build().armature else {
                return false;
            };
            self.armature = armature;
        } else {
            self.armature.set_tone(joint, tone);
        }
        if let Some(grab) = &mut self.grab {
            grab.moved = true;
        }
        self.repose();
        true
    }

    /// How deep the skin creases at a handle, or on average at the joints of its whole limb.
    /// `None` if nothing bends there.
    pub fn crease(&self, handle: usize, is_whole: bool) -> Option<f32> {
        let on_it = self.creased(handle, is_whole);
        let depths = on_it
            .iter()
            .map(|joint| self.armature.joint_at_rest(*joint).crease);
        (!on_it.is_empty()).then(|| depths.sum::<f32>() / on_it.len() as f32)
    }

    fn creased(&self, handle: usize, is_whole: bool) -> Vec<JointId> {
        let own = self.handle_name(handle);
        let limb = |name: &str| name.split('.').next().map(str::to_owned);
        let joints = self.handles.iter().map(|handle| handle.joint);
        let joints = joints.filter(|joint| self.armature.folds(*joint));
        let joints = joints.filter(|joint| {
            let name = self.armature.name(*joint);
            name == own || is_whole && limb(name) == limb(own)
        });
        joints.collect()
    }

    /// Creases the skin at a handle, or all along its limb. Returns false if the creature's
    /// file keeps it from changing. Finish with [`drop_joint`](Self::drop_joint).
    pub fn set_crease(&mut self, handle: usize, crease: f32, is_whole: bool) -> bool {
        let Handle { joint, position } = self.handles[handle];
        if self.grab.is_none() {
            self.grab = Some(self.hold(joint, Tool::Stretch, position, Vec3::Z));
        }
        let crease = (crease.clamp(0.0, 1.0) * 100.0).round() / 100.0;
        let twin = self.other(self.armature.name(joint));
        if self.document.is_none() {
            for joint in self.creased(handle, is_whole) {
                self.armature.set_crease(joint, crease);
            }
        } else if let Some(document) = &mut self.document {
            if !document.set_crease(self.armature.name(joint), crease, is_whole) {
                return false;
            }
            if let Some(twin) = twin {
                document.also(|document| document.set_crease(&twin, crease, is_whole));
            }
            let Some(armature) = document.build().armature else {
                return false;
            };
            self.armature = armature;
        }
        if let Some(grab) = &mut self.grab {
            grab.moved = true;
        }
        self.repose();
        true
    }

    /// How much of a joint's twist wrings the limb before it, from 0 to 1. `None` if nothing
    /// there can wring.
    pub fn wring(&self, handle: usize) -> Option<f32> {
        let joint = self.handles.get(handle)?.joint;
        let can = self.armature.can_wring(joint);
        can.then(|| self.armature.joint_at_rest(joint).wring)
    }

    /// Changes how much of a joint's twist wrings the limb before it. Returns
    /// false if the creature's file keeps it from changing. Finish with [`drop_joint`](Self::drop_joint).
    pub fn set_wring(&mut self, handle: usize, wring: f32) -> bool {
        let Handle { joint, position } = self.handles[handle];
        if self.grab.is_none() {
            self.grab = Some(self.hold(joint, Tool::Stretch, position, Vec3::Z));
        }
        let wring = (wring.clamp(0.0, 1.0) * 100.0).round() / 100.0;
        let twin = self.other(self.armature.name(joint));
        if self.document.is_none() {
            self.armature.set_wring(joint, wring);
        } else if let Some(document) = &mut self.document {
            if !document.set_wring(self.armature.name(joint), wring) {
                return false;
            }
            if let Some(twin) = twin {
                document.also(|document| document.set_wring(&twin, wring));
            }
            let Some(armature) = document.build().armature else {
                return false;
            };
            self.armature = armature;
        }
        if let Some(grab) = &mut self.grab {
            grab.moved = true;
        }
        self.repose();
        true
    }

    /// Brings the body up to date with the joint in hand.
    fn carry_on(&mut self) {
        let Some(mut grab) = self.grab.take() else {
            return;
        };
        // Nothing holds the root, so moving it moves the whole creature.
        let (tool, follow) = match grab.tool {
            Tool::Pose if !grab.poses() => (Tool::Stretch, Follow::Limb),
            tool => (tool, grab.follow),
        };
        let before = &grab.before;
        if let Some(bud) = grab.bud {
            let (limbs, taper) = match self.growth {
                Growth::Pull => {
                    let joints = vec![grab.to];
                    (Some(vec![NewLimb { bud, joints }]), TAPER)
                }
                Growth::Draw => {
                    let limbs = drawn_limbs::strands(&grab, bud, self.drawn);
                    (limbs, self.drawn.tip)
                }
            };
            // A rope down the middle is not even, but has no twin either.
            let middle = before.armature.middle();
            let is_in_the_middle = |line: &drags::Line| {
                let reach = bud.radius * grab.thicker * self.drawn.reach();
                line.places().iter().all(|at| (at.x - middle).abs() < reach)
            };
            let is_uneven = self.growth == Growth::Draw
                && self.drawn.winds()
                && grab.line.as_ref().is_some_and(is_in_the_middle);
            let mirror = self.mirror && !is_uneven;
            let shape = limbs
                .and_then(|limbs| grow_limbs(self.document.as_mut(), &grab, &limbs, taper, mirror));
            if let Some(document) = &mut self.document
                && shape.is_none()
            {
                document.cancel();
            }
            grab.grown = shape.as_ref().map(|(_, tip)| *tip);
            // Not out of the body yet. Letting go now leaves it as it was.
            let body = shape.map_or_else(|| before.clone(), |(body, _)| body);
            self.pose = grab.pose.carried(&before.armature, &body.armature);
            self.set_body(body);
        } else if tool == Tool::Pose {
            self.pose_limb(&grab);
        } else {
            let radius = before.armature.joint_at_rest(grab.joint).radius * grab.thicker;
            if grab.to == grab.from && grab.thicker != 1.0 {
                // What grows from its sides stays on them.
                let (joint, before) = (grab.joint, before.armature.clone());
                let aspect = before.aspect(joint);
                self.grab = Some(grab);
                let shape = flesh_creature::Shape { radius, aspect };
                if self.set_shapes(&before, &[(joint, shape)], None) {
                    return;
                }
                let Some(held) = self.grab.take() else {
                    return;
                };
                grab = held;
            }
            let before = &grab.before;
            let (lead, mut to) = lead_of(&grab);
            if let Some(skin) = &grab.skin {
                let radius = before.armature.joint_at_rest(lead).radius;
                to = reshape::held_in(skin, radius, grab.from, to);
            }
            let others = match (grab.tool, follow) {
                (Tool::Stretch, Follow::Limb) if grab.to != grab.from => {
                    let is_mirrored = self.mirror && self.document.is_some();
                    if is_mirrored {
                        reshape::mirrored_neighbors(&before.armature, lead)
                    } else {
                        reshape::neighbors(&before.armature, lead)
                    }
                }
                _ => Vec::new(),
            };
            let to = aimed(&grab, lead, to, follow);
            if let Some(document) = &mut self.document {
                let radius = (grab.thicker != 1.0 && lead == grab.joint).then_some(radius);
                let stretched = stretch_file(
                    document,
                    (&before.armature, &grab.pose),
                    (lead, to),
                    radius,
                    follow,
                    self.mirror,
                );
                let Some(mut armature) = stretched else {
                    self.grab = Some(grab);
                    return;
                };
                let landed = place_of(&armature, &grab.pose, lead);
                let by = landed - place_of(&before.armature, &grab.pose, lead);
                let places = others.iter().map(|(joint, share)| {
                    let from = place_of(&before.armature, &grab.pose, *joint);
                    (*joint, from + by * *share)
                });
                // Some start on another one that moves, and go along with it. So they are put
                // where they belong after that, and the one in the hand last.
                for (joint, to) in places.chain([(lead, landed)]) {
                    if place_of(&armature, &grab.pose, joint).distance(to) < 1e-4 {
                        continue;
                    }
                    let moved = document.also(|document| {
                        let body = (&armature, &grab.pose);
                        stretch_file(document, body, (joint, to), None, follow, self.mirror)
                    });
                    armature = moved.unwrap_or(armature);
                }
                let shapes = reshape::filled([&before.armature, &armature], lead, &others);
                let mut named: Vec<(String, flesh_creature::Shape)> = Vec::new();
                for (joint, shape) in &shapes {
                    let name = before.armature.name(*joint);
                    let twin = before.armature.twin(name).filter(|_| self.mirror);
                    let names = twin.as_deref().into_iter().chain([name]);
                    for name in names {
                        // Of both sides of the body, the one that comes last counts.
                        named.retain(|(other, _)| other != name);
                        named.push((name.to_owned(), *shape));
                    }
                }
                let mut is_wider = document.also(|document| document.set_shape(&named));
                if !is_wider {
                    // One that cannot get wider does not hold up the others.
                    for shape in named.chunks(1) {
                        is_wider |= document.also(|document| document.set_shape(shape));
                    }
                }
                if is_wider && let Some(built) = document.build().armature {
                    armature = built;
                }
                self.armature = armature;
            } else {
                self.armature = before.armature.clone();
                self.armature.move_joint(&grab.pose, lead, to, follow);
                let landed = place_of(&self.armature, &grab.pose, lead);
                let by = landed - place_of(&before.armature, &grab.pose, lead);
                for (joint, share) in others {
                    let to = place_of(&before.armature, &grab.pose, joint) + by * share;
                    self.armature.move_joint(&grab.pose, joint, to, follow);
                }
                if place_of(&self.armature, &grab.pose, lead).distance(landed) > 1e-4 {
                    self.armature.move_joint(&grab.pose, lead, landed, follow);
                }
                self.armature.set_radius(grab.joint, radius);
            }
        }
        grab.moved = true;
        self.grab = Some(grab);
        self.repose();
    }

    pub(crate) fn set_body(&mut self, body: Body) {
        self.armature = body.armature;
        self.points = body.points;
    }

    /// Lets go of the joint in hand.
    pub fn drop_joint(&mut self) {
        self.drop_grab();
    }

    fn drop_grab(&mut self) {
        let Some(grab) = self.grab.take() else {
            return;
        };
        self.last_turn = None;
        let mut changed = match grab.bud {
            Some(_) => grab.grown.is_some(),
            None => grab.moved,
        };
        let posed = grab.poses();
        let mut is_rounded = false;
        if let Some(document) = &mut self.document
            && !posed
        {
            changed = grab.text != Some(document.text());
            is_rounded = document.release();
        }
        if changed {
            if posed {
                self.note_pose(grab.pose);
                return;
            }
            match grab.carved {
                Some(carved) => self.remember_bones(grab.before, grab.pose, carved),
                None => {
                    let change = Change::Shape(grab.before);
                    self.changes.push((self.strokes.len(), change));
                    self.undone.clear();
                }
            }
            if is_rounded {
                self.rebuild();
            }
        } else if grab.moved {
            // It ended up back where it was.
            self.pose = grab.pose;
            if let Some(carved) = grab.carved {
                self.strokes = carved;
            }
            self.set_body(grab.before);
            self.repose();
        }
    }

    /// Leaves a joint where the growing limb ends now, and goes on pulling from
    /// there. Does nothing if no limb is growing.
    pub fn plant(&mut self) {
        let growing = self.grab.as_ref().and_then(|g| Some((g.grown?, g.facing)));
        let Some((tip, facing)) = growing else {
            return;
        };
        self.drop_joint();
        let at = self.armature.joints(&self.pose);
        if let Some((_, from)) = at.into_iter().find(|(joint, _)| *joint == tip) {
            let mut grab = self.hold(tip, Tool::Grow, from, facing);
            grab.bud = Some(self.bud_at(tip));
            self.grab = Some(grab);
        }
    }

    /// Cuts off a joint and everything beyond it, with its scars. Returns false if it
    /// has to stay: the joint that the body starts from, or one that the creature's
    /// file inherits.
    pub fn delete(&mut self, handle: usize) -> bool {
        self.delete_from(self.handles[handle].joint)
    }

    /// The same for a joint, which has no handle if it is right on another one.
    pub fn delete_from(&mut self, joint: JointId) -> bool {
        if self.grab.is_some() {
            return false;
        }
        let before = self.body();
        let twin = self.other(before.armature.name(joint));
        let mut is_rounded = false;
        let body = if let Some(document) = &mut self.document {
            if !document.delete(before.armature.name(joint)) {
                document.cancel();
                return false;
            }
            if let Some(twin) = twin {
                document.also(|document| document.delete(&twin));
            }
            let built = document.build();
            let points = own_points(&built);
            let Some(armature) = built.armature else {
                document.cancel();
                return false;
            };
            is_rounded = document.release();
            Body { armature, points }
        } else {
            let mut armature = before.armature.clone();
            if !armature.remove(joint) {
                return false;
            }
            before.moved_to(armature)
        };
        let pose = self.pose.carried(&before.armature, &body.armature);
        let pose = std::mem::replace(&mut self.pose, pose);
        let strokes = self.strokes.clone();
        self.changes
            .push((self.strokes.len(), Change::Bones(before, pose, strokes)));
        self.undone.clear();
        // A new limb may get the name of this one, and should not move like it.
        self.fit_moves(|stance| {
            stance.rename(|name| body.armature.find(name).map(|_| name.to_owned()));
        });
        self.set_body(body);
        let rest = self.armature.compile_posed(&self.pose);
        let flesh = rest.expect("cutting joints off keeps an armature valid");
        for scar in self.strokes.iter_mut().flatten() {
            scar.prune(&flesh);
        }
        if is_rounded {
            self.rebuild();
        } else {
            self.repose();
        }
        true
    }

    /// Where a scar runs, whether it is in the clay or not.
    fn run_of(&self, stroke: usize, scar: usize) -> &Strand {
        let Some((Brush::Scar, _)) = self.strokes[stroke][scar].brush() else {
            return &self.strands[stroke][scar];
        };
        let wound = |scar: &Scar| match scar.brush() {
            Some((Brush::Scar, _)) => {
                let points = scar.points().to_vec();
                Scar::from_points(scar.width() / sculpt::WOUND, points).strand(self.flesh())
            }
            _ => Strand::default(),
        };
        let wounds = self.wounds.get_or_init(|| {
            let strokes = self.strokes.iter();
            strokes
                .map(|stroke| stroke.iter().map(wound).collect())
                .collect()
        });
        &wounds[stroke][scar]
    }

    /// The stroke under a ray, and which of its scars.
    fn scar_under(&self, origin: Vec3, ray: Vec3) -> Option<(usize, usize)> {
        let hit = self.seen().raycast(origin, ray)?;
        let away = |strand: &Strand| {
            let points = strand.points().iter();
            points
                .map(|point| point.position.distance(hit) / point.width)
                .fold(f32::INFINITY, f32::min)
        };
        let strokes = self.strands.iter().enumerate();
        let scars = strokes.flat_map(|(stroke, strands)| {
            let scars = 0..strands.len();
            scars.map(move |scar| ((stroke, scar), away(self.run_of(stroke, scar))))
        });
        let (nearest, _) = scars
            .filter(|(_, away)| *away < 2.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))?;
        Some(nearest)
    }

    /// Where the scar under a ray runs. Empty if there is none.
    pub fn scar_at(&self, origin: Vec3, ray: Vec3) -> Vec<Vec3> {
        let Some((stroke, scar)) = self.scar_under(origin, ray) else {
            return Vec::new();
        };
        let wiped = self.wiped(stroke, scar);
        let points = wiped.flat_map(|scar| self.run_of(stroke, scar).points());
        points.map(|point| point.position).collect()
    }

    /// Makes a change to the bones one step to undo, given what there was before.
    pub(crate) fn remember_bones(&mut self, body: Body, pose: Pose, strokes: Vec<Vec<Scar>>) {
        let change = Change::Bones(body, pose, strokes);
        self.changes.push((self.strokes.len(), change));
        self.undone.clear();
    }

    /// Wipes off the scar under a ray. Returns false if there is none.
    pub fn erase(&mut self, origin: Vec3, ray: Vec3) -> bool {
        let Some((stroke, scar)) = self.scar_under(origin, ray) else {
            return false;
        };
        let change = Change::Scars(self.strokes.clone());
        self.changes.push((self.strokes.len(), change));
        self.undone.clear();
        // Its place stays, because undo goes by the number of strokes.
        let wiped = self.wiped(stroke, scar);
        self.strokes[stroke].drain(wiped.clone());
        self.strands[stroke].drain(wiped);
        let clays = [&self.clay].into_iter().chain(&self.shells);
        if clays.into_iter().all(|clay| clay.holds(&self.strokes)) {
            self.settle();
        } else {
            self.repose();
        }
        true
    }

    /// Whether any joint is turned from rest, or a jaw or an eye opened or shut.
    pub fn is_posed(&self) -> bool {
        let still = self.resting.as_ref().filter(|_| self.stage.is_none());
        !still.unwrap_or(&self.pose).is_at_rest()
    }

    /// Turns every joint back to rest. Pins hold on to wherever they are then.
    pub fn relax(&mut self) {
        if self.stage.is_some() {
            self.pose = self.pose.relaxed();
            self.set_key();
            return self.repose();
        }
        self.finish_expression();
        self.stop_playing();
        if !self.is_posed() {
            return;
        }
        let relaxed = self.pose.relaxed();
        let pose = std::mem::replace(&mut self.pose, relaxed);
        self.changes.push((self.strokes.len(), Change::Pose(pose)));
        self.undone.clear();
        self.repose();
    }

    /// Whether there is a movement to [`play`](Self::play).
    pub fn can_play(&self) -> bool {
        self.is_posed() || self.hinge().is_some() || self.has_beats() || self.has_face()
    }

    fn has_beats(&self) -> bool {
        !self.armature.beats().is_empty()
    }

    /// Shows the creature on its way from rest, at 0, to its pose, at 1, with its beats
    /// going for so many seconds. One that is at rest and has no beats bends its hinge,
    /// if it has one, or else bites. Eyes blink. Nothing of this is saved.
    pub fn play(&mut self, amount: f32, seconds: f32) {
        let moves = self.is_posed() || self.has_beats();
        let flexes = !moves && self.hinge().is_some();
        let goal = self.resting.get_or_insert_with(|| self.pose.clone());
        if !flexes {
            let goal = goal.clone();
            let mut pose = goal.clone();
            for beat in self.armature.beats() {
                pose.hold(&beat.name, false);
            }
            pose.run(seconds);
            self.play_face(&mut pose, &goal, amount, seconds, !moves);
            for (name, sides) in goal.expressions() {
                pose.express_sides(name, sides.map(|share| share * amount));
            }
            for (joint, _) in self.armature.joints(&goal) {
                // What is locked stays the way it is posed.
                if !self.armature.is_locked(joint) {
                    pose.bend(joint, Quat::IDENTITY.slerp(goal.rotation(joint), amount));
                    pose.glide(joint, goal.glided(joint) * amount);
                }
                pose.stretch(joint, 1.0 + (goal.stretched(joint) - 1.0) * amount);
            }
            pose.shift(goal.shifted() * amount);
            let pose = self.planted(pose, &goal);
            self.pose = self.armature.closed(&pose, None);
            self.repose();
        } else {
            self.set_flex(amount);
        }
    }

    /// How loose the limb of a handle is, from 0 to 1.
    pub fn loose(&self, handle: usize) -> f32 {
        self.armature
            .joint_at_rest(self.handles[handle].joint)
            .loose
    }

    /// Makes the whole limb of a handle this loose. Returns false if the creature's file
    /// keeps it from changing. Finish with [`drop_joint`](Self::drop_joint).
    pub fn set_loose(&mut self, handle: usize, loose: f32) -> bool {
        let Handle { joint, position } = self.handles[handle];
        if self.grab.is_none() {
            self.grab = Some(self.hold(joint, Tool::Stretch, position, Vec3::Z));
        }
        let loose = (loose.clamp(0.0, 1.0) * 100.0).round() / 100.0;
        let twin = self.other(self.armature.name(joint));
        if let Some(document) = &mut self.document {
            if !document.set_loose(self.armature.name(joint), loose) {
                return false;
            }
            if let Some(twin) = twin {
                document.also(|document| document.set_loose(&twin, loose));
            }
            let Some(armature) = document.build().armature else {
                return false;
            };
            self.armature = armature;
        } else {
            self.armature.set_loose(joint, loose);
        }
        if let Some(grab) = &mut self.grab {
            grab.moved = true;
        }
        self.repose();
        true
    }

    /// How far the limb of a handle glides over the body, and the most that makes sense. `None`
    /// if there is nothing for it to glide over.
    pub fn glide(&self, handle: usize) -> Option<[f32; 2]> {
        let first = self.start_of_limb(handle)?;
        let radius = self.armature.ground_beneath(first)?;
        Some([self.armature.joint_at_rest(first).glide, GLIDE * radius])
    }

    /// The first joint of the limb that a handle is on, if it grows out of another.
    fn start_of_limb(&self, handle: usize) -> Option<JointId> {
        let mut joint = self.handles[handle].joint;
        while !self.armature.is_sprout(joint) {
            joint = self.armature.parent_of(joint)?;
        }
        Some(joint)
    }

    /// Around the places that the limb of a handle can glide to.
    pub fn glide_rim(&self, handle: usize) -> Vec<Vec3> {
        let first = self.start_of_limb(handle);
        first.map_or_else(Vec::new, |first| self.armature.glide_rim(&self.pose, first))
    }

    /// Lets the whole limb of a handle glide this far over the body, in meters. Returns false
    /// if the creature's file keeps it from changing. Finish with
    /// [`drop_joint`](Self::drop_joint).
    pub fn set_glide(&mut self, handle: usize, glide: f32) -> bool {
        let Some(joint) = self.start_of_limb(handle) else {
            return true;
        };
        if self.grab.is_none() {
            self.grab = Some(self.hold(joint, Tool::Stretch, Vec3::ZERO, Vec3::Z));
        }
        let glide = (glide.max(0.0) * 1e3).round() / 1e3;
        let twin = self.other(self.armature.name(joint));
        if let Some(document) = &mut self.document {
            if !document.set_glide(self.armature.name(joint), glide) {
                return false;
            }
            if let Some(twin) = twin {
                document.also(|document| document.set_glide(&twin, glide));
            }
            let Some(armature) = document.build().armature else {
                return false;
            };
            self.armature = armature;
        } else {
            self.armature.set_glide(joint, glide);
        }
        if let Some(grab) = &mut self.grab {
            grab.moved = true;
        }
        self.repose();
        true
    }

    /// Whether the limb of a handle stays out of the exported skeleton. `None` for the one
    /// that everything hangs from, which never does.
    pub fn is_secondary(&self, handle: usize) -> Option<bool> {
        let joint = self.handles.get(handle)?.joint;
        self.start_of_limb(handle)?;
        Some(self.armature.is_secondary(joint))
    }

    /// Keeps the whole limb of a handle out of the exported skeleton, or puts it back, in
    /// one step to undo. The other side goes along if the mirror is on. Returns false if the
    /// creature's file keeps it from changing.
    pub fn set_secondary(&mut self, handle: usize, is_secondary: bool) -> bool {
        let Some(first) = self.start_of_limb(handle) else {
            return true;
        };
        self.grab = Some(self.hold(first, Tool::Stretch, Vec3::ZERO, Vec3::Z));
        let joint = self.handles[handle].joint;
        let twin = self.other(self.armature.name(joint));
        let mut changed = true;
        if let Some(document) = &mut self.document {
            changed = document.set_secondary(self.armature.name(joint), is_secondary);
            if let Some(twin) = twin.filter(|_| changed) {
                document.also(|document| document.set_secondary(&twin, is_secondary));
            }
            if let Some(armature) = document.build().armature {
                self.armature = armature;
            }
        } else {
            for joint in self.limb_from(first) {
                self.armature.set_secondary(joint, is_secondary);
            }
        }
        if let Some(grab) = &mut self.grab {
            grab.moved = changed;
        }
        self.repose();
        self.drop_joint();
        changed
    }

    /// Lets loose limbs and plates swing after the body for so many seconds. Returns whether any of
    /// them still moves.
    pub fn sway(&mut self, seconds: f32) -> bool {
        let posing = self.grab.as_ref().filter(|grab| grab.tool == Tool::Pose);
        let held = posing.map(|grab| grab.joint);
        let is_moving = self
            .sway
            .advance(&self.armature, &self.pose, &self.flesh, held, seconds);
        // Playing puts it in the next pose anyway.
        let plays = self.stage.as_ref().is_none_or(|stage| stage.plays);
        if is_moving && (self.resting.is_none() || !plays) {
            self.repose();
        }
        is_moving
    }

    /// Puts what is loose back where it belongs, to work on it.
    pub fn steady(&mut self) {
        self.takes.hide();
        self.sway.stop();
        self.repose();
    }

    /// Goes back to the pose from before [`play`](Self::play) or [`stand`](Self::stand).
    pub fn stop_playing(&mut self) {
        self.stage = None;
        self.takes.step_down();
        self.weight.step_down();
        if self.takes.hide() {
            self.sway.stop();
        }
        if let Some(pose) = self.resting.take() {
            self.pose = pose;
            self.repose();
        }
    }

    /// Bends the first hinge when a creature without a pose is [played](Self::play).
    pub fn flex_when_played(&mut self) {
        self.flexes = true;
    }

    /// The hinge that the sample arm plays with. Other creatures show off their own poses.
    fn hinge(&self) -> Option<Hinge> {
        if !self.flexes {
            return None;
        }
        let mut joints = self.points.iter();
        joints.find_map(|joint| self.armature.hinge(*joint))
    }

    /// The angle of the hinge from rest.
    pub fn bend(&self) -> f32 {
        self.hinge().map_or(0.0, |hinge| {
            let pose = self.armature.settled(&self.pose);
            hinge.angle(pose.rotation(hinge.joint))
        })
    }

    /// Bends the hinge to an angle from rest, as far as it goes. Does nothing to
    /// a creature without one.
    pub fn set_bend(&mut self, angle: f32) {
        let Some(hinge) = self.hinge() else {
            return;
        };
        let [open, closed] = hinge.range;
        let turn = Quat::from_axis_angle(hinge.axis, angle.clamp(open, closed));
        self.pose.bend(hinge.joint, turn);
        self.repose();
    }

    /// Turns a joint from rest, as far as its limits allow. The rotation is as in
    /// [`Pose::bend`]. Returns how it is turned then, or `None` if there is no such joint.
    pub fn turn_joint(&mut self, joint: &str, turn: Quat) -> Option<Quat> {
        let joint = self.armature.find(joint)?;
        self.pose.bend(joint, turn);
        let turned = self.armature.settled(&self.pose).rotation(joint);
        self.pose.bend(joint, turned);
        self.repose();
        Some(turned)
    }

    /// Brings everything up to date with the body and its pose.
    pub(crate) fn repose(&mut self) {
        self.stood = None;
        self.muscle_found.take();
        self.limb_root.take();
        self.wear_pads();
        self.flesh = self
            .armature
            .compile_swaying(&self.pose, &self.sway)
            .expect("moving joints keeps an armature valid");
        let pose = self.sway.pose(&self.armature, &self.pose);
        if self.is_in_bones() {
            self.flesh = self.armature.compile_bones(&pose, &self.flesh);
        }
        self.shown = self.find_shown(&pose);
        self.dose_strokes();
        self.isolate_again();
        self.wear_clay();
        // In a move, the hand gets hold of the pose, and not of what swings after it.
        self.handles = match self.shows_take() {
            true => self.find_handles(&self.pose),
            false => self.find_handles(&pose),
        };
        self.strands = self.strokes.iter().map(|s| self.trace(s)).collect();
        self.settle();
        self.comb();
        self.take_ripple();
    }

    /// Bends the hinge to a point in its range: 0 is open and 1 is closed.
    pub fn set_flex(&mut self, amount: f32) {
        if let Some(hinge) = self.hinge() {
            let [open, closed] = hinge.range;
            self.set_bend(open + (closed - open) * amount);
        }
    }

    /// Where the hinge is in its range: 0 is open and 1 is closed.
    pub fn flex(&self) -> f32 {
        self.hinge().map_or(0.0, |hinge| {
            let [open, closed] = hinge.range;
            (self.bend() - open) / (closed - open)
        })
    }

    /// How wide the next stroke is.
    pub fn brush(&self) -> f32 {
        self.brush
    }

    pub fn set_brush(&mut self, width: f32) {
        let [narrow, wide] = Self::BRUSHES;
        self.brush = width.clamp(narrow, wide);
    }

    /// Works the body out again from the creature's file and its sliders.
    fn rebuild(&mut self) {
        let Some(built) = self.document.as_ref().map(Document::build) else {
            return;
        };
        let points = own_points(&built);
        if let Some(armature) = built.armature {
            self.pose = self.pose.carried(&self.armature, &armature);
            self.set_body(Body { armature, points });
            self.repose();
        }
    }

    /// Whether [`undo`](Self::undo) would do anything.
    pub fn can_undo(&self) -> bool {
        let [changes, strokes] = self.floor();
        self.changes.len() > changes || self.strokes.len() > strokes
    }

    /// How many changes and strokes there are to take back.
    pub fn edits(&self) -> [usize; 2] {
        [self.changes.len(), self.strokes.len()]
    }

    /// Whether [`redo`](Self::redo) would do anything.
    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }

    /// Puts the brush down. Returns false if the ray misses the flesh.
    pub fn press(&mut self, origin: Vec3, ray: Vec3) -> bool {
        let Some(hit) = self.seen().raycast(origin, ray) else {
            return false;
        };
        self.strokes.push(Vec::new());
        self.strands.push(Vec::new());
        self.land(hit);
        true
    }

    /// Drags the brush to where a ray meets the flesh. Call it every few pixels
    /// of pointer travel, so the scar follows the surface in between.
    pub fn drag(&mut self, origin: Vec3, ray: Vec3) {
        if self.strokes.is_empty() {
            return;
        }
        let Some(hit) = self.seen().raycast(origin, ray) else {
            self.lift();
            return;
        };
        match self.touch {
            // A leap means the brush slid past an edge onto something behind it.
            Some((last, tip)) if last.distance(hit) < 4.0 * self.brush => {
                // Trailing behind the pointer takes the shake out of the hand.
                let tip = tip.lerp(hit, 0.35);
                self.touch = Some((hit, tip));
                self.draw_to(tip);
            }
            Some(_) => {
                self.lift();
                self.land(hit);
            }
            None => self.land(hit),
        }
    }

    /// Finishes the stroke. One that never left its first spot leaves no scar.
    pub fn release(&mut self) {
        self.lift();
        self.reflection.clear();
        let twins = self.strokes.last().map(|stroke| self.twin_scars(stroke));
        if let Some(mut stroke) = self.strokes.pop() {
            stroke.retain(Scar::is_visible);
            stroke.extend(twins.into_iter().flatten());
            if !stroke.is_empty() {
                self.onto_layer(&mut stroke);
                self.strokes.push(stroke);
                self.dose_strokes();
                self.undone.clear();
            }
        }
        self.strands = self.strokes.iter().map(|s| self.trace(s)).collect();
        self.settle();
    }

    pub(crate) fn take_undone(&mut self) -> Vec<Edit> {
        std::mem::take(&mut self.undone)
    }

    pub(crate) fn put_undone(&mut self, undone: Vec<Edit>) {
        self.undone = undone;
    }

    /// Makes one step of all edits since there were this many.
    pub(crate) fn bundle_edits(&mut self, from: [usize; 2]) {
        let to = self.edits();
        let is_before = |end: &[usize; 2]| end[0] <= from[0] && end[1] <= from[1];
        self.transactions
            .retain(|(_, end, is_undone)| !is_undone && is_before(end));
        self.transactions.push((from, to, false));
    }

    /// Something was done since those were undone, so they cannot come back.
    fn forget_transactions(&mut self) {
        if self.undone.is_empty() {
            self.transactions.retain(|(.., is_undone)| !is_undone);
        }
    }

    /// Takes back the latest scar or pull on a joint since the creature was opened, or all
    /// that a plugin did in one go.
    pub fn undo(&mut self) {
        self.forget_transactions();
        let now = self.edits();
        let mut all = self.transactions.iter_mut();
        let whole = all.find(|(_, to, is_undone)| *to == now && !is_undone);
        let Some((from, _, is_undone)) = whole else {
            return self.undo_one();
        };
        *is_undone = true;
        let from = *from;
        while self.edits() != from && self.can_undo() {
            self.undo_one();
        }
    }

    /// Repeats what was undone last, like [`undo`](Self::undo).
    pub fn redo(&mut self) {
        self.forget_transactions();
        let now = self.edits();
        let mut all = self.transactions.iter_mut();
        let whole = all.find(|(from, _, is_undone)| *from == now && *is_undone);
        let Some((_, to, is_undone)) = whole else {
            return self.redo_one();
        };
        *is_undone = false;
        let to = *to;
        while self.edits() != to && self.can_redo() {
            self.redo_one();
        }
    }

    /// Grows a limb as one step to undo, and returns the name of its tip.
    pub(crate) fn grow_at(&mut self, shoot: &flesh_creature::Shoot<'_>) -> Option<String> {
        self.drop_joint();
        let (body, pose, strokes) = (self.body(), self.pose.clone(), self.strokes.clone());
        let document = self.document.as_mut()?;
        let Some(tip) = document.grow(shoot) else {
            document.cancel();
            return None;
        };
        document.release();
        self.remember_bones(body, pose, strokes);
        self.rebuild();
        Some(tip)
    }

    fn undo_one(&mut self) {
        // A pull with as many strokes before it as there are now came last.
        let strokes = self.strokes.len();
        let [first, opened] = self.floor();
        let latest = self.changes.get(first..).and_then(|new| new.last());
        let is_change = latest.is_some_and(|(then, _)| *then == strokes);
        if let Some((_, before)) = self.changes.pop_if(|_| is_change) {
            let reshaped = before.reshapes();
            // Where the sliders stand tells how much of the strokes shows.
            if let Some(document) = self.document.as_mut().filter(|_| reshaped) {
                document.undo();
            }
            let after = self.swap(before);
            self.undone.push(Edit::Change(Box::new(after)));
            if reshaped {
                self.rebuild();
            }
        } else if strokes > opened
            && let Some(stroke) = self.strokes.pop()
        {
            self.pick_mask_of(&stroke);
            self.undone.push(Edit::Stroke(stroke));
            while self.is_bundled(self.strokes.len())
                && let Some(stroke) = self.strokes.pop()
            {
                self.undone.push(Edit::Stroke(stroke));
            }
            self.repose();
            let strokes = self.strokes.len();
            let latest = self.changes.get(first..).and_then(|new| new.last());
            if matches!(latest, Some((then, Change::FirstMask(_))) if *then == strokes) {
                self.undo_one();
            }
        }
        self.find_stroke_again();
    }

    fn redo_one(&mut self) {
        match self.undone.pop() {
            Some(Edit::Stroke(stroke)) => {
                self.pick_mask_of(&stroke);
                self.strokes.push(stroke);
                while self.is_bundled(self.strokes.len())
                    && let Some(Edit::Stroke(stroke)) =
                        self.undone.pop_if(|edit| matches!(edit, Edit::Stroke(_)))
                {
                    self.strokes.push(stroke);
                }
                self.repose();
            }
            Some(Edit::Change(after)) => {
                let reshaped = after.reshapes();
                if let Some(document) = self.document.as_mut().filter(|_| reshaped) {
                    document.redo();
                }
                let before = self.swap(*after);
                self.changes.push((self.strokes.len(), before));
                if reshaped {
                    self.rebuild();
                }
                let is_first_mask = matches!(self.changes.last(), Some((_, Change::FirstMask(_))));
                if is_first_mask && matches!(self.undone.last(), Some(Edit::Stroke(_))) {
                    self.redo_one();
                }
            }
            None => {}
        }
        self.find_stroke_again();
    }

    /// Puts back an earlier or later body or pose, and returns the current one.
    fn swap(&mut self, change: Change) -> Change {
        let replaced = match change {
            Change::Shape(body) => {
                let old = self.body();
                self.pose = self.pose.carried(&old.armature, &body.armature);
                self.set_body(body);
                Change::Shape(old)
            }
            Change::Bones(body, pose, strokes) => {
                let old = self.body();
                self.set_body(body);
                Change::Bones(
                    old,
                    std::mem::replace(&mut self.pose, pose),
                    std::mem::replace(&mut self.strokes, strokes),
                )
            }
            Change::Pose(pose) => Change::Pose(std::mem::replace(&mut self.pose, pose)),
            Change::Moves(moves) => Change::Moves(std::mem::replace(&mut self.moves, moves)),
            Change::WithMoves(change, moves) => {
                let moves = std::mem::replace(&mut self.moves, moves);
                Change::WithMoves(Box::new(self.swap(*change)), moves)
            }
            Change::Scars(strokes) => Change::Scars(std::mem::replace(&mut self.strokes, strokes)),
            Change::Stroke(index, stroke) => {
                Change::Stroke(index, std::mem::replace(&mut self.strokes[index], stroke))
            }
            Change::Masks(labels, strokes) => Change::Masks(
                self.swap_labels(labels),
                std::mem::replace(&mut self.strokes, strokes),
            ),
            Change::FirstMask(labels) => Change::FirstMask(self.swap_labels(labels)),
            Change::Floor(floor) => Change::Floor(std::mem::replace(&mut self.standing.set, floor)),
            Change::Mirror(is_on) => Change::Mirror(std::mem::replace(&mut self.mirror, is_on)),
            Change::Slider(whole) => Change::Slider(Box::new(self.swap_whole(*whole))),
            Change::Reread(other) => Change::Reread(Box::new(self.swap_file(*other))),
        };
        self.repose();
        replaced
    }

    fn land(&mut self, hit: Vec3) {
        self.touch = Some((hit, hit));
        self.begin(hit);
    }

    /// Starts another scar in the same stroke.
    fn begin(&mut self, hit: Vec3) {
        let mut scar = Scar::new(self.brush);
        scar.push(self.flesh(), hit);
        if let Some(stroke) = self.strokes.last_mut() {
            stroke.push(scar);
        }
        self.retrace();
    }

    /// Lets the tip catch up with the pointer and leaves the surface.
    fn lift(&mut self) {
        let Some((hit, tip)) = self.touch.take() else {
            return;
        };
        let steps = (tip.distance(hit) / Scar::spacing(self.brush)).ceil();
        for i in 1..=steps as usize {
            self.draw_to(tip.lerp(hit, i as f32 / steps));
        }
    }

    fn draw_to(&mut self, p: Vec3) {
        let spacing = Scar::spacing(self.brush);
        let flesh = self.shown.as_ref().unwrap_or(&self.flesh);
        let (Some(stroke), Some(strands)) = (self.strokes.last_mut(), self.strands.last()) else {
            return;
        };
        let end = strands
            .last()
            .and_then(|strand| strand.points().last())
            .map(|point| point.position);
        if let (Some(scar), Some(end)) = (stroke.last_mut(), end)
            && end.distance(p) >= spacing
        {
            if scar.push(flesh, p) {
                self.retrace();
            } else {
                // From the skin onto a plate, or back.
                self.begin(p);
            }
        }
    }

    fn find_handles(&self, pose: &Pose) -> Vec<Handle> {
        let joints = self.armature.joints(pose);
        let places = joints.clone();
        let joints_at = |joint: JointId| {
            let found = places.iter().find(|(other, _)| *other == joint);
            found.map_or(Vec3::INFINITY, |(_, at)| *at)
        };
        let shown = self.document.as_ref().and_then(|document| document.shown());
        let shows =
            |joint| shown.is_none_or(|shown| shown.find(self.armature.name(joint)).is_some());
        joints
            .into_iter()
            .filter(|(joint, _)| self.points.contains(joint) && shows(*joint))
            // A limb that starts in a joint would put a second marker on it. If only one of the
            // two bends, that is the one to show.
            .filter(|(joint, at)| {
                let bends = |limb: &JointId| {
                    self.points.contains(limb)
                        && shows(*limb)
                        && joints_at(*limb).distance(*at) < 1e-4
                        && self.gives_way_to(*joint, *limb)
                };
                if self.armature.sprouts_on(*joint).any(|limb| bends(&limb)) {
                    return false;
                }
                let parent = self.armature.parent_of(*joint);
                let hidden = parent.filter(|_| self.armature.is_sprout(*joint));
                !hidden.is_some_and(|parent| {
                    !self.gives_way_to(parent, *joint)
                        && self.points.contains(&parent)
                        && joints_at(parent).distance(*at) < 1e-4
                })
            })
            .map(|(joint, position)| Handle { joint, position })
            .collect()
    }

    fn trace(&self, stroke: &[Scar]) -> Vec<Strand> {
        let strand = |scar: &Scar| match scar.brush() {
            // It is in the clay.
            Some(_) => Strand::default(),
            // It is in the skin.
            None if self.is_in_bones() && self.plate_of(scar).is_none() => Strand::default(),
            None => scar.strand(self.flesh()),
        };
        stroke.iter().map(strand).collect()
    }

    /// Updates the scar being painted, leaving the others alone.
    fn retrace(&mut self) {
        let flesh = self.shown.as_ref().unwrap_or(&self.flesh);
        let (Some(stroke), Some(strands)) = (self.strokes.last(), self.strands.last_mut()) else {
            return;
        };
        if let Some(scar) = stroke.last() {
            strands.truncate(stroke.len() - 1);
            strands.push(scar.strand(flesh));
        }
        if self.mirror {
            self.reflect(&self.strokes[self.strokes.len() - 1].clone());
        }
        self.settle();
    }

    fn settle(&mut self) {
        self.courses.take();
        self.wounds.take();
        let strokes = self.strokes.iter().zip(&self.strands);
        let scars = strokes.flat_map(|(stroke, strands)| stroke.iter().zip(strands));
        let scars = scars.filter(|(scar, _)| scar.brush().is_none());
        self.scars = ScarRelief::new(
            scars
                .map(|(_, strand)| strand)
                .chain(self.sketch())
                .chain(self.reflection()),
        );
    }
}

impl Grab {
    /// Where a ray meets the plane that the joint slides in.
    fn under(&self, origin: Vec3, ray: Vec3) -> Option<Vec3> {
        let t = (self.from - origin).dot(self.facing) / ray.dot(self.facing);
        (t.is_finite() && t > 0.0).then(|| origin + ray * t)
    }
}

impl Body {
    /// The same body with a changed armature. Joints are matched by name.
    fn moved_to(&self, armature: Armature) -> Self {
        let find = |joint: JointId| armature.find(self.armature.name(joint));
        let points = self.points.iter().filter_map(|joint| find(*joint));
        Self {
            points: points.collect(),
            armature,
        }
    }
}

/// The points an artist placed, not the bones that fill in the curves.
pub(crate) fn own_points(body: &flesh_creature::Body) -> Vec<JointId> {
    let Some(armature) = &body.armature else {
        return Vec::new();
    };
    let names = body.points.iter().map(|point| &point.joint);
    names.filter_map(|name| armature.find(name)).collect()
}

/// Whether the camera sees the creature more from the side than from the front or above.
fn is_sideways(facing: Vec3) -> bool {
    facing.x.abs() > std::f32::consts::FRAC_1_SQRT_2
}

/// Whether a joint is not the end of a limb, which only gets longer.
fn joint_is_inside(body: &Armature, joint: JointId) -> bool {
    body.is_in_middle(joint) && (joint == Armature::ROOT || !body.is_tip(joint))
}

/// Shortens the way out to the skin, so that something this thick starts inside of it.
fn inside(way: Vec3, radius: f32) -> Vec3 {
    way.clamp_length_max((way.length() - radius).max(0.0))
}

/// What became of a new limb.
enum Grown {
    /// It is in the creature's file, and this is its last joint.
    Written(String),
    Made(Box<Body>, JointId),
}

/// Grows all limbs of one drag, and finds the last joint of the first one.
fn grow_limbs(
    mut document: Option<&mut Document>,
    grab: &Grab,
    limbs: &[NewLimb],
    taper: f32,
    mirror: bool,
) -> Option<(Body, JointId)> {
    let mut body = grab.before.clone();
    let mut tip = None;
    let mut written = None;
    for (i, limb) in limbs.iter().enumerate() {
        let grown = match &mut document {
            Some(document) if i > 0 => document
                .also(|document| grow_limb(Some(document), &body, grab, limb, taper, mirror)),
            Some(document) => grow_limb(Some(document), &body, grab, limb, taper, mirror),
            None => grow_limb(None, &body, grab, limb, taper, mirror),
        };
        match grown? {
            Grown::Written(name) => written = written.or(Some(name)),
            Grown::Made(grown, end) => {
                body = *grown;
                tip = tip.or(Some(end));
            }
        }
    }
    if let (Some(document), Some(name)) = (document, written) {
        let built = document.build();
        let points = own_points(&built);
        let armature = built.armature?;
        tip = armature.find(&name);
        body = Body { armature, points };
    }
    Some((body, tip?))
}

/// The body with a limb that reaches from the bud to where the pointer is, and the
/// joint at its end. `None` while that is still inside the body.
fn grow_limb(
    document: Option<&mut Document>,
    before: &Body,
    grab: &Grab,
    limb: &NewLimb,
    taper: f32,
    mirror: bool,
) -> Option<Grown> {
    let (bud, along) = (limb.bud, &limb.joints);
    let old = &before.armature;
    // A limb that carries on keeps its thickness where it is.
    let base = bud.radius * if bud.extend { 1.0 } else { grab.thicker };
    let radius = (bud.radius * taper * grab.thicker).max(THICKNESS[0]);
    let softness = base * LIMB_SOFTNESS;
    let to = *along.last()?;
    let buried = grab.flesh.distance(to).value < -radius;

    // A number that no limb has yet.
    let new = (1..)
        .find(|i| {
            [0, 1]
                .iter()
                .all(|j| old.find(&format!("limb{i}.{j}")).is_none())
        })
        .expect("there is always a higher number");
    // Sprout first, because the limb is posed with the bone it comes out of.
    let mut armature = old.clone();
    let pose = &grab.pose;
    let start = if bud.extend {
        bud.from
    } else {
        let at = old.joint_at_rest(bud.from).position;
        let at = bud
            .toward
            .map_or(at, |(next, t)| at.lerp(old.joint_at_rest(next).position, t));
        let at = bud.base.map_or(at, |p| old.rest_beyond(pose, bud.from, p));
        let name = format!("limb{new}.0");
        armature.sprout(bud.from, bud.toward, name, Joint::new(at, base, softness))
    };
    let base_at = armature.joint_at_rest(start).position;
    let tip = armature.rest_beyond(pose, start, to);
    let mut places = armature.joints(pose).into_iter();
    let mut last = places.find(|(joint, _)| *joint == start)?.1;
    let steps = along
        .iter()
        .map(|at| at.distance(std::mem::replace(&mut last, *at)));
    let steps: Vec<_> = steps.collect();
    let long = steps.iter().sum::<f32>().max(1e-6);
    let mut so_far = 0.0;
    let through = along[..along.len() - 1].iter().zip(&steps);
    let through = through.map(|(at, step)| {
        so_far += step / long;
        let radius = base + (radius - base) * so_far;
        (armature.rest_beyond(pose, start, *at), radius)
    });
    let through: Vec<_> = through.collect();
    let middle = old.middle();
    let flat = through
        .iter()
        .map(|(at, radius)| (at.with_x(middle), *radius));
    let flat: Vec<_> = flat.collect();

    if let Some(document) = document {
        if buried {
            document.cancel();
            return None;
        }
        let shoot = Shoot {
            from: old.name(bud.from),
            toward: bud.toward.map(|(next, t)| (old.name(next), t)),
            extend: bud.extend,
            base: base_at,
            through: &through,
            tip,
            radii: [base, radius],
            softness,
            called: Called::Alone,
        };
        let (shoot, twin) = match mirror {
            true => shoot_and_twin(old, shoot, &flat),
            false => (shoot, None),
        };
        let grown = document.grow(&shoot)?;
        if let Some(twin) = twin {
            document.also(|document| twin.grow(document, &shoot, &grown));
        }
        return Some(Grown::Written(grown));
    }
    if buried {
        return None;
    }
    let name = match old.name(bud.from).rsplit_once('.') {
        Some((limb, i)) if bud.extend => i.parse().ok().map(|i: usize| (limb.to_owned(), i + 1)),
        _ => None,
    };
    let (limb, first) = name.unwrap_or_else(|| (format!("limb{new}"), 1));
    // Carries on in the shape that the limb had where it ended.
    let last = armature.bone(start).unwrap_or_default();
    let bone = Bone {
        sections: [last.sections[1], CrossSection::ROUND],
        ..last
    };
    let further = Bone {
        sections: [CrossSection::ROUND; 2],
        ..bone.clone()
    };
    let mut bone = Some(bone);
    let mut grown = start;
    let mut points = Vec::new();
    for (i, (at, radius)) in through.iter().chain([&(tip, radius)]).enumerate() {
        let name = format!("{limb}.{}", first + i);
        let joint = Joint::new(*at, *radius, softness);
        let bone = bone.take().unwrap_or_else(|| further.clone());
        grown = armature.grow(grown, name, joint, bone);
        points.push(grown);
    }
    let mut body = before.clone();
    body.armature = armature;
    if !bud.extend {
        body.points.push(start);
    }
    body.points.extend(points);
    Some(Grown::Made(Box::new(body), grown))
}

/// Where the twin of a new piece of limb goes.
struct TwinShoot {
    from: Arc<str>,
    toward: Option<(Arc<str>, f32)>,
    base: Vec3,
    through: Vec<(Vec3, f32)>,
    tip: Vec3,
}

impl TwinShoot {
    fn grow(&self, document: &mut Document, first: &Shoot<'_>, grown: &str) {
        document.grow(&Shoot {
            from: &self.from,
            toward: self.toward.as_ref().map(|(next, t)| (&**next, *t)),
            base: self.base,
            through: &self.through,
            tip: self.tip,
            called: Called::TwinOf(grown),
            ..*first
        });
    }
}

/// Gives a new piece of limb a twin on the other side. One that comes out of the middle
/// of the body and stays there has none, and is put right in the middle, on `flat`.
fn shoot_and_twin<'a>(
    body: &Armature,
    mut shoot: Shoot<'a>,
    flat: &'a [(Vec3, f32)],
) -> (Shoot<'a>, Option<TwinShoot>) {
    let alone = (shoot, None);
    let Some(from) = body.twin(shoot.from) else {
        return alone;
    };
    let toward = match shoot.toward {
        None => None,
        Some((next, t)) => match body.twin(next) {
            Some(next) => Some((next, t)),
            None => return alone,
        },
    };
    let middle = body.middle();
    if *from == *shoot.from {
        let off = |at: Vec3| (at.x - middle).abs();
        let mut on_the_way = shoot.through.iter();
        let stays = off(shoot.base) < shoot.radii[0]
            && off(shoot.tip) < shoot.radii[1]
            && on_the_way.all(|(at, radius)| off(*at) < *radius);
        if stays || shoot.extend && shoot.through.is_empty() {
            shoot.base.x = middle;
            shoot.tip.x = middle;
            shoot.through = flat;
            return (shoot, None);
        }
        // What is drawn to the side from the end of a tail makes a pair there.
        shoot.extend = false;
    }
    let side = Side::of(shoot.from).unwrap_or(Side::at(shoot.tip.x - middle));
    shoot.called = Called::On(side);
    // From where it is on the bone, so that it fits a lopsided body too.
    let place = |from: &str, toward: Option<(&str, f32)>| {
        let at = |joint: &str| Some(body.joint_at_rest(body.find(joint)?).position);
        let start = at(from)?;
        Some(match toward {
            Some((next, t)) if !shoot.extend => start.lerp(at(next)?, t),
            _ => start,
        })
    };
    let twin_place = place(&from, toward.as_ref().map(|(next, t)| (&**next, *t)));
    let (Some(here), Some(there)) = (place(shoot.from, shoot.toward), twin_place) else {
        return alone;
    };
    let twin = TwinShoot {
        from,
        toward,
        base: there + mirrored(shoot.base - here),
        through: shoot
            .through
            .iter()
            .map(|(at, radius)| (there + mirrored(*at - here), *radius))
            .collect(),
        tip: there + mirrored(shoot.tip - here),
    };
    (shoot, Some(twin))
}

/// Where a joint is in a pose.
fn place_of(body: &Armature, pose: &Pose, joint: JointId) -> Vec3 {
    let mut joints = body.joints(pose).into_iter();
    let place = joints.find(|(other, _)| *other == joint);
    place.map_or_else(|| body.joint_at_rest(joint).position, |(_, at)| at)
}

/// The joint to move for the one in the hand, and where to. What starts at another joint
/// brings that along.
fn lead_of(grab: &Grab) -> (JointId, Vec3) {
    let before = &grab.before.armature;
    if grab.to == grab.from {
        return (grab.joint, grab.to);
    }
    let lead = reshape::attached(before, grab.joint);
    let at = before.joints(&grab.pose);
    let place = |joint: JointId| at.iter().find(|(other, _)| *other == joint);
    let start = place(lead).map_or(grab.from, |(_, at)| *at);
    match lead == grab.joint {
        true => (lead, grab.to),
        false => (lead, start + grab.to - grab.from),
    }
}

/// Where to ask for a joint so that it ends up at `to`. A limb that gets another shape can
/// bend in another way, because its limits go along with it.
fn aimed(grab: &Grab, lead: JointId, to: Vec3, follow: Follow) -> Vec3 {
    let mut goal = to;
    let mut best = (to, f32::INFINITY);
    for _ in 0..8 {
        let mut body = grab.before.armature.clone();
        body.move_joint(&grab.pose, lead, goal, follow);
        let mut joints = body.joints(&grab.pose).into_iter();
        let Some((_, at)) = joints.find(|(joint, _)| *joint == lead) else {
            break;
        };
        let missed = to - at;
        if missed.length() < best.1 {
            best = (goal, missed.length());
        }
        if missed.length() < 1e-5 {
            break;
        }
        goal += missed;
    }
    best.0
}

/// Pulls a point in the creature's file so that it gets to where the pointer is in
/// the pose, and makes it `radius` thick.
fn stretch_file(
    document: &mut Document,
    (before, pose): (&Armature, &Pose),
    (joint, mut to): (JointId, Vec3),
    radius: Option<f32>,
    follow: Follow,
    mirror: bool,
) -> Option<Armature> {
    let name = before.name(joint);
    if mirror && before.is_in_middle(joint) {
        to = held_in_middle(before, pose, joint, to);
    }
    let mut goal = before.rest_position(pose, joint, to);
    let mut armature = None;
    let mut last = None;
    // Bent curves change shape along the way, so see where the point lands and
    // correct. At rest the first try is right.
    for _ in 0..4 {
        if !document.drag(name, goal, follow == Follow::Limb) {
            // The file is back to how it was before, so that goes to the last place again.
            if let Some(last) = last {
                document.drag(name, last, follow == Follow::Limb);
            }
            break;
        }
        last = Some(goal);
        let built = document.build().armature?;
        let mut joints = built.joints(pose).into_iter();
        let (_, landed) = joints.find(|(other, _)| *other == joint)?;
        let missed = to - landed;
        goal += built.rest_position(pose, joint, to) - built.rest_position(pose, joint, landed);
        armature = Some(built);
        if missed.length() < 3e-4 {
            break;
        }
    }
    if radius.is_some_and(|radius| document.set_radius(name, radius)) {
        armature = document.build().armature;
    }
    let after = armature?;
    let bodies = [before, &after];
    if mirror && stretch_twin(document, bodies, joint, radius, follow == Follow::Limb) {
        return document.build().armature;
    }
    Some(after)
}

#[cfg(test)]
mod claws;
#[cfg(test)]
mod tests {
    use super::*;
    use crate::clawed_arm;

    /// Drags in a straight line across the image, in window heights from its
    /// center.
    fn stroke(studio: &mut Studio, from: [f32; 2], to: [f32; 2]) -> bool {
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        let ray = |t: f32| {
            camera.ray(
                from[0] + (to[0] - from[0]) * t,
                from[1] + (to[1] - from[1]) * t,
            )
        };
        if !studio.press(camera.eye(), ray(0.0)) {
            return false;
        }
        for i in 1..=100 {
            studio.drag(camera.eye(), ray(i as f32 / 100.0));
        }
        studio.release();
        true
    }

    fn studio() -> Studio {
        let arm = clawed_arm();
        Studio::new(arm)
    }

    /// A stroke that runs through the elbow in the opening view.
    fn over_the_elbow(studio: &mut Studio) -> bool {
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        let [x, y] = camera.locate(Vec3::new(-0.06, -0.10, 0.0));
        stroke(studio, [x - 0.07, y + 0.035], [x + 0.07, y + 0.035])
    }

    #[test]
    fn a_drag_leaves_a_scar_that_survives_bending() {
        let mut studio = studio();
        assert!(over_the_elbow(&mut studio));
        let painted = studio.scars().points().len();
        assert!(painted > 15, "{painted} points");
        for flex in [0.0, 0.3, 0.7, 1.0] {
            studio.set_flex(flex);
            let widest = studio.strands[0][0]
                .points()
                .windows(2)
                .map(|link| link[0].position.distance(link[1].position))
                .fold(0.0, f32::max);
            assert!(widest < 0.012, "{widest} apart at {flex}");
        }
    }

    #[test]
    fn undo_and_redo_go_stroke_by_stroke() {
        let mut studio = studio();
        assert!(over_the_elbow(&mut studio));
        let scars = studio.scars().points().to_vec();
        studio.undo();
        assert!(studio.scars().points().is_empty());
        studio.undo();
        studio.redo();
        assert_eq!(studio.scars().points(), scars);
        studio.redo();
        assert_eq!(studio.scars().points(), scars);
    }

    #[test]
    fn clicks_and_misses_leave_nothing() {
        let mut studio = studio();
        assert!(!stroke(&mut studio, [-0.49, 0.49], [0.0, 0.0]));
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        let [x, y] = camera.locate(Vec3::new(-0.06, -0.10, 0.0));
        assert!(studio.press(camera.eye(), camera.ray(x, y)));
        studio.release();
        assert!(studio.scars().points().is_empty());
        assert!(studio.strokes.is_empty());
    }

    fn handle(studio: &Studio, name: &str) -> usize {
        let joint = studio.armature.find(name).unwrap();
        studio
            .handles()
            .iter()
            .position(|h| h.joint == joint)
            .unwrap()
    }

    /// Drags a joint across the image, in window heights.
    fn haul(studio: &mut Studio, name: &str, by: [f32; 2], follow: Follow) {
        haul_in(studio, name, by, follow, Tool::Stretch);
    }

    /// Pulls a joint without stretching anything.
    fn swing(studio: &mut Studio, name: &str, by: [f32; 2]) {
        haul_in(studio, name, by, Follow::Limb, Tool::Pose);
    }

    fn haul_in(studio: &mut Studio, name: &str, by: [f32; 2], follow: Follow, tool: Tool) {
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        let grabbed = handle(studio, name);
        let [x, y] = camera.locate(studio.handles()[grabbed].position);
        // Nobody hits the exact middle.
        let [x, y] = [x + 0.004, y - 0.003];
        assert_eq!(studio.handle_near(&camera, [x, y], 0.013), Some(grabbed));
        studio.grab(grabbed, &camera, camera.ray(x, y), tool);
        for i in 1..=10 {
            let t = i as f32 / 10.0;
            let ray = camera.ray(x + by[0] * t, y + by[1] * t);
            studio.pull(camera.eye(), ray, follow);
        }
        studio.drop_joint();
    }

    #[test]
    fn a_grabbed_joint_stays_under_the_pointer() {
        for (flex, follow) in [(0.3, Follow::Limb), (1.0, Follow::Nothing)] {
            let mut studio = studio();
            studio.set_flex(flex);
            let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
            let wrist = handle(&studio, "wrist");
            let from = camera.locate(studio.handles()[wrist].position);
            haul(&mut studio, "wrist", [0.1, 0.07], follow);
            let to = camera.locate(studio.handles()[wrist].position);
            assert!((to[0] - from[0] - 0.1).abs() < 1e-4, "{from:?} {to:?}");
            assert!((to[1] - from[1] - 0.07).abs() < 1e-4, "{from:?} {to:?}");
        }
    }

    #[test]
    fn a_scar_holds_together_when_its_joint_moves() {
        let mut studio = studio();
        assert!(over_the_elbow(&mut studio));
        haul(&mut studio, "elbow", [0.0, -0.08], Follow::Nothing);
        let points = studio.strands[0][0].points();
        assert!(points.len() > 15);
        for link in points.windows(2) {
            assert!(link[0].position.distance(link[1].position) < 0.012);
        }
        for point in points {
            assert!(studio.flesh().distance(point.position).value.abs() < 1e-3);
        }
    }

    #[test]
    fn undo_takes_back_scars_and_moves_in_order() {
        let mut studio = studio();
        let look = |studio: &Studio| (studio.handles().to_vec(), studio.scars().points().to_vec());
        let mut history = vec![look(&studio)];
        haul(&mut studio, "thumb.tip", [-0.02, 0.0], Follow::Limb);
        history.push(look(&studio));
        assert!(over_the_elbow(&mut studio));
        history.push(look(&studio));
        haul(&mut studio, "elbow", [0.0, -0.05], Follow::Limb);
        history.push(look(&studio));
        haul(&mut studio, "index.tip", [0.05, 0.05], Follow::Limb);
        history.push(look(&studio));
        swing(&mut studio, "wrist", [0.0, 0.1]);
        history.push(look(&studio));
        haul(&mut studio, "wrist", [0.0, 0.1], Follow::Nothing);
        history.push(look(&studio));
        for past in history.iter().rev().skip(1) {
            studio.undo();
            assert!(look(&studio) == *past);
        }
        for next in &history[1..] {
            studio.redo();
            assert!(look(&studio) == *next);
        }
    }

    #[test]
    fn a_click_on_a_joint_changes_nothing() {
        let mut studio = studio();
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        studio.grab(3, &camera, camera.ray(0.0, 0.0), Tool::Stretch);
        studio.drop_joint();
        assert!(studio.changes.is_empty());
    }

    #[test]
    fn moving_a_point_of_a_creature_changes_its_file() {
        let source = STALKER;
        let path = file("moving", source);
        // The shape alone, without what is below it.
        let read = || {
            let text = std::fs::read_to_string(&path).unwrap();
            let shape = text.split("\ncarving {").next().unwrap_or_default();
            shape.to_owned()
        };
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert!(studio.handles().len() < studio.armature.joints(&Pose::default()).len());
        assert!(over_the_middle(&mut studio));

        let name = studio.armature.name(studio.points[1]).to_owned();
        let look = |studio: &Studio| (studio.handles().to_vec(), studio.scars().points().to_vec());
        let before = look(&studio);
        haul(&mut studio, &name, [0.06, 0.02], Follow::Limb);
        let after = look(&studio);
        studio.save().unwrap();
        let edited = read();
        assert!(before != after && edited != source);
        studio.save().unwrap();
        let reopened = Studio::open(Document::open(&path).unwrap()).unwrap();
        for (a, b) in reopened.handles().iter().zip(studio.handles()) {
            assert!(a.position.distance(b.position) < 1e-5);
        }

        // A pose is not part of the body, so that text stays as it is.
        let top = studio
            .armature
            .name(*studio.points.last().unwrap())
            .to_owned();
        swing(&mut studio, &top, [0.12, -0.05]);
        let posed = look(&studio);
        studio.save().unwrap();
        assert!(posed != after && read() == edited);
        // A bent creature still stretches to where the pointer is.
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        let from = camera.locate(studio.handles()[1].position);
        haul(&mut studio, &name, [0.04, 0.03], Follow::Limb);
        let to = camera.locate(studio.handles()[1].position);
        assert!((to[0] - from[0] - 0.04).hypot(to[1] - from[1] - 0.03) < 1e-3);
        studio.save().unwrap();
        assert!(read() != edited);
        studio.undo();
        studio.save().unwrap();
        assert!(look(&studio) == posed && read() == edited);
        studio.undo();
        studio.save().unwrap();
        assert!(look(&studio) == after && read() == edited);

        studio.undo();
        studio.save().unwrap();
        assert!(look(&studio) == before && read() == source);
        studio.redo();
        studio.save().unwrap();
        assert!(look(&studio) == after && read() == edited);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    fn over_the_middle(studio: &mut Studio) -> bool {
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        let [a, b] = [1, 2].map(|i| camera.locate(studio.handles()[i].position));
        let mix = |t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
        stroke(studio, mix(0.2), mix(0.8))
    }

    /// Pulls a limb out of the flesh over a point, across the image.
    fn sprout(studio: &mut Studio, at: Vec3, by: [f32; 2], camera: &OrbitCamera) {
        let [x, y] = camera.locate(at);
        assert!(studio.grab_flesh(camera, camera.ray(x, y)));
        tow(studio, [x, y], by, camera);
    }

    fn tow(studio: &mut Studio, [x, y]: [f32; 2], by: [f32; 2], camera: &OrbitCamera) {
        for i in 1..=10 {
            let t = i as f32 / 10.0;
            let ray = camera.ray(x + by[0] * t, y + by[1] * t);
            studio.pull(camera.eye(), ray, Follow::Limb);
        }
    }

    fn everything(studio: &Studio) -> (Vec<Handle>, Vec<flesh_kernel::ScarPoint>, Vec<[f32; 2]>) {
        let parts = studio.flesh().parts().iter();
        (
            studio.handles().to_vec(),
            studio.scars().points().to_vec(),
            parts.map(|part| part.posed.radii()).collect(),
        )
    }

    #[test]
    fn a_limb_grows_out_of_the_demo_and_keeps_growing() {
        let mut studio = studio();
        studio.set_flex(0.8);
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        let mut history = vec![everything(&studio)];
        let place = |studio: &Studio, name: &str| studio.handles()[handle(studio, name)].position;
        let middle = place(&studio, "elbow").lerp(place(&studio, "forearm"), 0.7);
        sprout(&mut studio, middle, [0.2, -0.1], &camera);
        let from = camera.locate(middle);
        let tip = camera.locate(place(&studio, "limb1.1"));
        assert!((tip[0] - from[0] - 0.2).abs() < 1e-3, "{tip:?} {from:?}");
        assert_eq!(studio.held(), Some(handle(&studio, "limb1.1")));

        // A joint dropped on the way, then a thicker end.
        studio.plant();
        history.push(everything(&studio));
        tow(&mut studio, tip, [0.0, 0.15], &camera);
        let radius = |studio: &Studio, name: &str| {
            let joint = studio.armature.find(name).unwrap();
            studio.armature.joint_at_rest(joint).radius
        };
        let [thin, base] = ["limb1.2", "limb1.1"].map(|name| radius(&studio, name));
        studio.thicken(1.5);
        assert!((radius(&studio, "limb1.2") / thin - 1.5).abs() < 1e-3);
        assert_eq!(radius(&studio, "limb1.1"), base);
        studio.drop_joint();
        history.push(everything(&studio));

        // The elbow still bends, and the limb goes along.
        let wrist = place(&studio, "wrist");
        let tip = place(&studio, "limb1.2");
        studio.set_flex(0.2);
        assert!(place(&studio, "wrist").distance(wrist) > 0.05);
        assert!(place(&studio, "limb1.2").distance(tip) > 0.05);
        studio.set_flex(0.8);

        // A scar on the new limb goes when the limb does, and comes back with it.
        let [a, b] = ["limb1.1", "limb1.2"].map(|name| camera.locate(place(&studio, name)));
        let mix = |t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
        assert!(studio.press(camera.eye(), camera.ray(mix(0.3)[0], mix(0.3)[1])));
        for i in 30..70 {
            let [x, y] = mix(i as f32 / 100.0);
            studio.drag(camera.eye(), camera.ray(x, y));
        }
        studio.release();
        assert!(studio.scars().points().len() > 5);
        history.push(everything(&studio));
        assert!(studio.delete(handle(&studio, "limb1.2")));
        assert!(studio.scars().points().is_empty());
        assert_eq!(studio.handles().len(), history[1].0.len());
        history.push(everything(&studio));
        // A new limb in the same place does not get the old scars.
        let tip = handle(&studio, "limb1.1");
        let at = camera.locate(studio.handles()[tip].position);
        studio.grab(tip, &camera, camera.ray(at[0], at[1]), Tool::Grow);
        tow(&mut studio, at, [0.0, 0.15], &camera);
        studio.drop_joint();
        assert!(studio.armature.find("limb1.2").is_some());
        assert!(studio.scars().points().is_empty());
        history.push(everything(&studio));

        for past in history.iter().rev().skip(1) {
            studio.undo();
            assert!(everything(&studio) == *past);
        }
        for next in &history[1..] {
            studio.redo();
            assert!(everything(&studio) == *next);
        }
    }

    #[test]
    fn a_limb_that_never_leaves_the_body_is_not_there() {
        let mut studio = studio();
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        let before = everything(&studio);
        let biceps = studio.handles()[handle(&studio, "biceps")].position;
        sprout(&mut studio, biceps, [0.005, 0.0], &camera);
        studio.drop_joint();
        assert!(everything(&studio) == before);
        assert!(studio.changes.is_empty());
        // The end of a finger gets longer instead of growing a finger of its own.
        let tip = studio.handles()[handle(&studio, "middle.tip")].position;
        let last = studio.handles()[handle(&studio, "middle.last")].position;
        sprout(&mut studio, tip.lerp(last, 0.02), [0.05, 0.1], &camera);
        studio.drop_joint();
        assert_eq!(studio.handles().len(), before.0.len() + 1);
    }

    #[test]
    fn deleting_the_elbow_leaves_a_stump() {
        let mut studio = studio();
        studio.set_flex(1.0);
        let before = everything(&studio);
        assert!(!studio.delete(handle(&studio, "shoulder")));
        assert!(studio.delete(handle(&studio, "elbow")));
        assert_eq!(studio.handles().len(), 2);
        studio.set_flex(0.0);
        studio.undo();
        assert!(everything(&studio) == before);
    }

    #[test]
    fn a_ball_grows_into_a_saved_monster() {
        let path = file("monster", "");
        let mut studio = Studio::open(Document::create(&path).unwrap()).unwrap();
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        camera.zoom(-1.3);
        let look = |studio: &Studio| (studio.handles().to_vec(), studio.contents());
        sprout(&mut studio, Vec3::Y * 0.05, [0.0, 0.3], &camera);
        studio.plant();
        // The ball is still there.
        assert!(studio.flesh().distance(Vec3::X * 0.14).value < 0.0);
        let neck = |studio: &Studio, name: &str| studio.handles()[handle(studio, name)].position;
        let from = camera.locate(neck(&studio, "limb.1"));
        tow(&mut studio, from, [0.1, 0.1], &camera);
        studio.drop_joint();
        // An arm out of the neck, in a pose, and then more neck: later joints in the
        // file must not get the pose of earlier ones.
        let [a, b] = ["limb.0", "limb.1"].map(|name| neck(&studio, name));
        sprout(&mut studio, a.lerp(b, 0.7), [0.3, 0.0], &camera);
        studio.plant();
        let elbow = camera.locate(studio.handles()[handle(&studio, "limb2.1")].position);
        tow(&mut studio, elbow, [0.1, -0.2], &camera);
        studio.drop_joint();
        swing(&mut studio, "limb2.2", [-0.02, 0.05]);
        studio.save().unwrap();
        assert_same(&studio, &reopen(&path));
        let hand = studio.handles()[handle(&studio, "limb2.2")].position;
        let before = look(&studio);
        let head = handle(&studio, "limb.2");
        let at = camera.locate(studio.handles()[head].position);
        studio.grab(head, &camera, camera.ray(at[0], at[1]), Tool::Grow);
        tow(&mut studio, at, [0.1, 0.0], &camera);
        studio.drop_joint();
        assert!(studio.armature.find("limb.3").is_some());
        let now = studio.handles()[handle(&studio, "limb2.2")].position;
        assert!(now.distance(hand) < 1e-4, "{now} {hand}");

        // What is on disk is what is on the table.
        studio.save().unwrap();
        let saved = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert_eq!(saved.handles().len(), studio.handles().len());
        for (joint, at) in saved.armature.joints(&Pose::default()) {
            let same = studio.armature.find(saved.armature.name(joint)).unwrap();
            assert!(studio.armature.joint_at_rest(same).position.distance(at) < 1e-5);
        }
        studio.undo();
        assert!(look(&studio) == before);
        // Cutting the neck takes the arm on it.
        assert!(studio.delete(handle(&studio, "limb.1")));
        assert_eq!(studio.handles().len(), 1);
        studio.undo();
        assert!(look(&studio) == before);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    /// A creature's file in a folder of its own.
    fn file(name: &str, source: &str) -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!("studio-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir(&folder).unwrap();
        let path = folder.join("beast.flesh");
        if !source.is_empty() {
            std::fs::write(&path, source).unwrap();
        }
        path
    }

    fn reopen(path: &std::path::Path) -> Studio {
        let document = Document::open(path).unwrap();
        assert_eq!(document.carving_notices(), []);
        let studio = Studio::open(document).unwrap();
        assert!(!studio.is_unsaved());
        studio
    }

    /// Closing and opening the creature must not change how it looks.
    #[track_caller]
    fn assert_same(a: &Studio, b: &Studio) {
        assert_eq!(a.handles().len(), b.handles().len());
        for (a, b) in a.handles().iter().zip(b.handles()) {
            let apart = a.position.distance(b.position);
            assert!(apart < 5e-4, "joints {apart} apart");
        }
        let [a, b] = [a, b].map(|studio| studio.scars().points());
        assert_eq!(a.len(), b.len());
        for (a, b) in a.iter().zip(b) {
            let apart = a.position.distance(b.position);
            assert!(apart < 5e-4, "scars {apart} apart");
            assert!((a.width - b.width).abs() < 1e-5);
        }
    }

    const STALKER: &str = include_str!("../../flesh-syntax/tests/fixtures/gaunt_stalker.flesh");

    #[test]
    fn scars_and_poses_are_there_after_reopening() {
        let path = file("reopen", STALKER);
        let block = || {
            let text = std::fs::read_to_string(&path).unwrap();
            let (_, block) = text.split_once("\ncarving {").unwrap();
            block.to_owned()
        };
        let read = || block().trim_end_matches("}\n").to_owned();
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert!(over_the_middle(&mut studio));
        assert!(studio.scars().points().len() > 5);
        studio.save().unwrap();
        let scarred = read();
        studio.save().unwrap();
        assert_same(&studio, &reopen(&path));
        let top = studio
            .armature
            .name(*studio.points.last().unwrap())
            .to_owned();
        swing(&mut studio, &top, [0.12, -0.05]);
        studio.save().unwrap();
        let posed = read();
        // A pose is new lines, and leaves the scars alone.
        let kept: Vec<_> = posed
            .lines()
            .filter(|l| !l.starts_with("  turn "))
            .collect();
        assert_eq!(kept, scarred.lines().collect::<Vec<_>>());
        assert!(posed != scarred);
        studio.save().unwrap();
        assert_same(&studio, &reopen(&path));
        let middle = studio.armature.name(studio.points[1]).to_owned();
        haul(&mut studio, &middle, [0.06, 0.02], Follow::Limb);
        studio.save().unwrap();
        assert_same(&studio, &reopen(&path));

        // Every step back and forth is saved as well.
        studio.undo();
        studio.save().unwrap();
        assert_eq!(read(), posed);
        studio.undo();
        studio.save().unwrap();
        assert_eq!(read(), scarred);
        studio.undo();
        studio.save().unwrap();
        assert!(reopen(&path).scars().points().is_empty());
        for _ in 0..3 {
            studio.redo();
        }
        studio.save().unwrap();
        assert_same(&studio, &reopen(&path));

        // Undo does not reach what was there on opening, and writes nothing new.
        studio.save().unwrap();
        let last = read();
        studio.save().unwrap();
        let mut studio = reopen(&path);
        let opened = everything(&studio);
        studio.undo();
        assert!(everything(&studio) == opened);
        assert!(over_the_middle(&mut studio));
        studio.save().unwrap();
        assert!(read().starts_with(&last));
        studio.undo();
        studio.undo();
        studio.save().unwrap();
        assert!(everything(&studio) == opened && read() == last);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_scar_from_another_day_can_be_wiped_off() {
        let path = file("erase", STALKER);
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert!(over_the_middle(&mut studio));
        studio.save().unwrap();
        let mut studio = reopen(&path);
        let before = everything(&studio);
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        let scar = studio.scars().points()[3].position;
        let ray = (scar - camera.eye()).normalize();
        let [_, up, _] = camera.axes();
        assert!(!studio.erase(camera.eye(), up));
        assert!(studio.erase(camera.eye(), ray));
        assert!(!studio.erase(camera.eye(), ray));
        assert!(studio.scars().points().is_empty());
        studio.save().unwrap();
        assert!(reopen(&path).scars().points().is_empty());
        studio.undo();
        assert!(everything(&studio) == before);
        studio.save().unwrap();
        assert_same(&studio, &reopen(&path));
        studio.redo();
        studio.save().unwrap();
        assert!(reopen(&path).scars().points().is_empty());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_scar_on_a_new_ball_saves_the_ball_too() {
        let path = file("ball", "");
        let mut studio = Studio::open(Document::create(&path).unwrap()).unwrap();
        // Looking is not doing.
        studio.undo();
        assert!(!path.exists());
        assert!(stroke(&mut studio, [-0.1, 0.0], [0.1, 0.05]));
        assert!(studio.scars().points().len() > 5);
        studio.save().unwrap();
        assert_same(&studio, &reopen(&path));
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn any_flesh_of_a_limb_leads_to_its_joints() {
        let studio = studio();
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        let place = |name: &str| studio.handles()[handle(&studio, name)].position;
        let near_elbow = place("elbow").lerp(place("forearm"), 0.3);
        let [x, y] = camera.locate(near_elbow);
        let under = |outward| studio.handle_under(camera.eye(), camera.ray(x, y), outward);
        assert_eq!(under(false), Some(handle(&studio, "elbow")));
        // A cut there leaves the elbow.
        assert_eq!(under(true), Some(handle(&studio, "forearm")));
        assert_eq!(studio.beyond(handle(&studio, "ring.middle")).len(), 3);
        assert!(studio.beyond(handle(&studio, "shoulder")).is_empty());
        let miss = camera.ray(-0.49, 0.49);
        assert_eq!(studio.handle_under(camera.eye(), miss, false), None);
    }

    #[test]
    fn thickness_is_one_step_to_undo() {
        let path = file("thickness", STALKER);
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        let before = everything(&studio);
        let thickness = studio.thickness(1);
        for factor in [1.1, 1.4, 1.3] {
            studio.set_thickness(1, thickness * factor);
        }
        studio.drop_joint();
        assert!((studio.thickness(1) / thickness - 1.3).abs() < 0.01);
        studio.save().unwrap();
        assert!((reopen(&path).thickness(1) / thickness - 1.3).abs() < 0.01);
        studio.undo();
        assert!(everything(&studio) == before && !studio.can_undo());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn tone_jams_a_joint_and_is_saved() {
        let path = file("tone", "");
        let mut studio = Studio::open(Document::create(&path).unwrap()).unwrap();
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        camera.zoom(-1.3);
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        sprout(&mut studio, Vec3::X * 0.05, [0.3, 0.0], &camera);
        studio.plant();
        let elbow = camera.locate(studio.handles()[handle(&studio, "limb.1")].position);
        tow(&mut studio, elbow, [0.25, 0.0], &camera);
        studio.drop_joint();
        let [elbow, wrist] = ["limb.1", "limb.2"].map(|name| handle(&studio, name));
        assert_eq!([elbow, wrist].map(|h| studio.folding(h)), [Some(elbow); 2]);
        assert_eq!(studio.folding(0), None);
        assert_eq!(studio.tone(elbow), 0.5);

        // Pulling the wrist bends the elbow, so that is what the slider is for next.
        let from = camera.locate(studio.handles()[wrist].position);
        let ray = |t: f32| camera.ray(from[0] - 0.1 * t, from[1] + 0.1 * t);
        studio.grab(wrist, &camera, ray(0.0), Tool::Pose);
        assert_eq!(studio.most_bent(), None);
        studio.pull(camera.eye(), ray(1.0), Follow::Limb);
        assert_eq!(studio.most_bent(), Some(elbow));
        studio.drop_joint();
        studio.undo();

        // Fold it, then firm it up. It opens by itself, and goes back when it softens.
        swing(&mut studio, "limb.2", [-0.42, 0.1]);
        let folded = everything(&studio);
        for tone in [0.6, 0.8, 1.0] {
            assert!(studio.set_tone(elbow, tone));
        }
        studio.drop_joint();
        let moved = |studio: &Studio| {
            let now = studio.handles()[wrist].position;
            now.distance(folded.0[wrist].position)
        };
        assert!(moved(&studio) > 0.02, "{}", moved(&studio));
        studio.save().unwrap();
        assert_same(&studio, &reopen(&path));
        studio.save().unwrap();
        assert_eq!(reopen(&path).tone(elbow), 1.0);
        studio.undo();
        assert!(everything(&studio) == folded);
        studio.save().unwrap();
        assert!(!std::fs::read_to_string(&path).unwrap().contains("tone"));
        studio.redo();
        assert!(moved(&studio) > 0.02);

        // The next joint of the limb starts out like the last, and cutting it off
        // leaves the elbow's tone alone.
        assert!(studio.delete(wrist));
        assert_eq!(studio.tone(elbow), 1.0);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn dragging_the_skin_makes_the_creature_plumper_in_its_file() {
        let path = file("fat", "");
        let mut studio = Studio::open(Document::create(&path).unwrap()).unwrap();
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        let ray = |x: f32| camera.ray(x, 0.0);
        let (eye, thin) = (camera.eye(), everything(&studio));

        // A click does nothing, and neither does a press beside it.
        assert!(!studio.press_fat(&camera, ray(0.9)));
        assert!(studio.press_fat(&camera, ray(0.1)));
        assert!(studio.pull_fat(eye, ray(0.1)));
        studio.release_fat();
        assert!(!studio.can_undo());

        assert!(studio.press_fat(&camera, ray(0.1)));
        for x in [0.15, 0.6, 0.25] {
            assert!(studio.pull_fat(eye, ray(x)));
        }
        studio.release_fat();
        let fat = studio.fat();
        assert!(fat > 0.1 && fat < 1.0, "{fat}");
        studio.save().unwrap();
        assert_eq!(reopen(&path).fat(), fat);
        studio.save().unwrap();
        assert_same(&studio, &reopen(&path));

        // The slider goes the other way, and each is one step to undo.
        for fat in [0.0, -0.5, -0.8] {
            assert!(studio.set_fat(fat));
        }
        studio.release_fat();
        studio.save().unwrap();
        assert_eq!(reopen(&path).fat(), -0.8);
        studio.undo();
        assert_eq!(studio.fat(), fat);
        studio.undo();
        assert_eq!(studio.fat(), 0.0);
        assert!(everything(&studio) == thin);
        studio.save().unwrap();
        assert!(!std::fs::read_to_string(&path).unwrap().contains("fat"));
        studio.redo();
        studio.save().unwrap();
        assert_eq!(reopen(&path).fat(), fat);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_firm_elbow_stops_the_demo_arm() {
        let mut studio = studio();
        let elbow = handle(&studio, "elbow");
        studio.set_flex(1.0);
        let closed = studio.bend();
        assert!(studio.set_tone(elbow, 1.0));
        studio.drop_joint();
        assert!(studio.bend() < closed - 0.1, "{} {closed}", studio.bend());
        studio.undo();
        assert!((studio.bend() - closed).abs() < 1e-4);
    }

    #[test]
    fn playing_changes_nothing() {
        let path = file("playing", STALKER);
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert!(!studio.can_play());
        let rest = everything(&studio);
        let top = studio.handle_name(studio.handles().len() - 1).to_owned();
        swing(&mut studio, &top, [0.12, -0.05]);
        let posed = everything(&studio);
        studio.play(0.0, 0.0);
        assert_eq!(studio.handles().len(), rest.0.len());
        for (a, b) in studio.handles().iter().zip(&rest.0) {
            assert!(a.position.distance(b.position) < 1e-5);
        }
        studio.play(0.5, 1.0);
        assert!(everything(&studio) != posed);
        studio.stop_playing();
        assert!(everything(&studio) == posed);
        studio.relax();
        assert!(everything(&studio) == rest && !studio.is_posed());
        studio.undo();
        assert!(everything(&studio) == posed);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_copy_leaves_the_first_one_alone() {
        let path = file("copy", STALKER);
        let mut studio = Studio::open(Document::open(&path).unwrap()).unwrap();
        assert!(over_the_middle(&mut studio));
        studio.save().unwrap();
        let first = everything(&reopen(&path));
        let copy = path.with_file_name("copy.flesh");
        // Whatever was there gives way.
        std::fs::write(&copy, "junk").unwrap();
        std::fs::write(copy.with_extension("carve"), "junk").unwrap();
        studio.save_as(&copy).unwrap();
        studio.save().unwrap();
        assert_same(&studio, &reopen(&copy));
        let middle = studio.handle_name(1).to_owned();
        haul(&mut studio, &middle, [0.06, 0.02], Follow::Limb);
        studio.save().unwrap();
        assert_same(&studio, &reopen(&copy));
        studio.save().unwrap();
        assert!(everything(&reopen(&path)) == first);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    /// Pulls on the flesh halfway between two joints, across the image.
    fn flex_between(studio: &mut Studio, joints: [&str; 2], by: [f32; 2], camera: &OrbitCamera) {
        let [a, b] = joints.map(|name| studio.handles()[handle(studio, name)].position);
        let [x, y] = camera.locate(a.lerp(b, 0.6));
        assert!(studio.press_muscle(camera, camera.ray(x, y)));
        for i in 0..=10 {
            let t = i as f32 / 10.0;
            studio.pull_muscle(camera.eye(), camera.ray(x + by[0] * t, y + by[1] * t));
        }
        studio.release_muscle();
    }

    #[test]
    fn a_limb_that_was_grown_gets_a_muscle() {
        let path = file("muscle", "");
        let mut studio = Studio::open(Document::create(&path).unwrap()).unwrap();
        let mut camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        camera.zoom(-1.3);
        (camera.yaw, camera.pitch) = (0.0, 0.0);
        sprout(&mut studio, Vec3::X * 0.05, [0.35, 0.0], &camera);
        studio.plant();
        let elbow = camera.locate(studio.handles()[handle(&studio, "limb.1")].position);
        tow(&mut studio, elbow, [0.1, 0.2], &camera);
        studio.drop_joint();
        // A hand on the forearm, to see that things stay where they are attached.
        let place = |studio: &Studio, name: &str| studio.handles()[handle(studio, name)].position;
        let arm = [place(&studio, "limb.0"), place(&studio, "limb.1")];
        sprout(&mut studio, arm[0].lerp(arm[1], 0.8), [0.0, -0.2], &camera);
        studio.drop_joint();
        let [a, b] = [0.45, 0.75].map(|t| camera.locate(arm[0].lerp(arm[1], t)));
        assert!(studio.press(camera.eye(), camera.ray(a[0], a[1] + 0.02)));
        for i in 0..60 {
            let t = i as f32 / 60.0;
            let ray = camera.ray(a[0] + (b[0] - a[0]) * t, a[1] + 0.02);
            studio.drag(camera.eye(), ray);
        }
        studio.release();
        let slim = everything(&studio);
        studio.save().unwrap();
        let source = std::fs::read_to_string(&path).unwrap();
        assert!(slim.1.len() > 5);

        flex_between(&mut studio, ["limb.0", "limb.1"], [0.0, 0.05], &camera);
        let size = |studio: &Studio| studio.document.as_ref().unwrap().muscle("limb.1").unwrap();
        assert!(size(&studio) > 1.2, "{}", size(&studio));
        assert_eq!(studio.handles().len(), slim.0.len());
        for (now, then) in studio.handles().iter().zip(&slim.0) {
            assert!(now.position.distance(then.position) < 1e-5);
        }
        for (now, then) in studio.scars().points().iter().zip(&slim.1) {
            assert!(studio.flesh().distance(now.position).value.abs() < 2e-3);
            assert!(now.position.distance(then.position) < 0.08);
        }
        studio.save().unwrap();
        assert_same(&studio, &reopen(&path));

        // Closing the arm makes it swell, and the hand comes along.
        let thickest = |studio: &Studio| {
            let muscles = studio.flesh().parts().iter().filter(|part| part.is_muscle);
            muscles
                .flat_map(|part| part.posed.radii())
                .fold(0.0, f32::max)
        };
        let open = thickest(&studio);
        let big = everything(&studio);
        swing(&mut studio, "limb.2", [-0.12, 0.05]);
        assert!(thickest(&studio) > 1.05 * open);
        studio.save().unwrap();
        assert_same(&studio, &reopen(&path));
        studio.undo();
        assert!(everything(&studio) == big);
        studio.undo();
        assert!(everything(&studio) == slim);
        studio.save().unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
        studio.redo();
        assert!(everything(&studio) == big);

        // Pushing it back in takes it off.
        flex_between(&mut studio, ["limb.0", "limb.1"], [0.0, -0.05], &camera);
        flex_between(&mut studio, ["limb.0", "limb.1"], [0.0, -0.05], &camera);
        if size(&studio) == 0.0 {
            assert_eq!(studio.flesh().parts().len(), slim.2.len());
        }
        flex_between(&mut studio, ["limb.1", "limb.2"], [0.0, 0.0], &camera);
        // A click makes none. The dial does.
        let forearm = |studio: &Studio| studio.document.as_ref().unwrap().muscle("limb.2");
        assert_eq!(forearm(&studio), Some(0.0));
        let end = handle(&studio, "limb.2");
        assert_eq!(studio.limb_muscle_dial(end).unwrap().value, 0.0);
        for size in [0.9, 1.1, 1.25] {
            studio.set_limb_muscle(end, size);
        }
        studio.release_muscle();
        assert_eq!(forearm(&studio), Some(1.25));
        let end = handle(&studio, "limb.2");
        assert_eq!(studio.limb_muscle_dial(end).unwrap().value, 1.25);
        studio.undo();
        assert_eq!(studio.limb_muscle_dial(end).unwrap().value, 0.0);
        studio.redo();
        // A joint that is cut off takes its muscle along.
        assert!(studio.delete(handle(&studio, "limb.2")));
        studio.save().unwrap();
        assert!(!std::fs::read_to_string(&path).unwrap().contains("1.25"));
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn muscles_of_the_demo_arm_can_grow_too() {
        let mut studio = studio();
        let camera = OrbitCamera::framing(studio.flesh().bounding_sphere());
        let before = everything(&studio);
        flex_between(&mut studio, ["shoulder", "elbow"], [-0.03, -0.04], &camera);
        assert!(everything(&studio) != before);
        studio.undo();
        assert!(everything(&studio) == before);
    }

    #[test]
    fn unsaved_work_comes_back_as_it_was() {
        let path = file("restored", STALKER);
        let mut studio = reopen(&path);
        assert_eq!(studio.unsaved(), None);
        assert!(over_the_middle(&mut studio));
        let top = *studio.points.last().unwrap();
        let top = studio.armature.name(top).to_owned();
        swing(&mut studio, &top, [0.12, -0.05]);
        assert!(studio.set_fat(0.5));
        studio.drop_joint();
        let draft = studio.unsaved().unwrap();
        let restored = || Studio::restore(&path, draft.clone()).unwrap().unwrap();
        let mut back = restored();
        assert_same(&back, &studio);
        assert_eq!(back.unsaved().as_ref(), Some(&draft));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), STALKER);

        // Once saved it is like any other, and an older one does not write over that.
        back.save().unwrap();
        assert_eq!(back.unsaved(), None);
        assert_same(&reopen(&path), &studio);
        swing(&mut back, &top, [-0.05, 0.0]);
        back.save().unwrap();
        assert!(restored().save().is_err());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn nothing_is_written_until_it_is_saved() {
        let path = file("choice", STALKER);
        let is_untouched = || std::fs::read_to_string(&path).unwrap() == STALKER;
        let mut studio = reopen(&path);
        let clean = everything(&studio);
        let name = studio.armature.name(studio.points[1]).to_owned();
        let top = studio
            .armature
            .name(*studio.points.last().unwrap())
            .to_owned();
        let mut steps = 0;
        let mut done = |studio: &Studio| {
            steps += 1;
            assert!(studio.is_unsaved(), "step {steps}");
            assert!(is_untouched(), "step {steps}");
        };
        assert!(over_the_middle(&mut studio));
        done(&studio);
        swing(&mut studio, &top, [0.12, -0.05]);
        done(&studio);
        haul(&mut studio, &name, [0.06, 0.02], Follow::Limb);
        done(&studio);
        assert!(studio.set_fat(0.5));
        studio.drop_joint();
        done(&studio);
        let end = handle(&studio, &top);
        assert!(studio.delete(end));
        done(&studio);
        studio.relax();
        done(&studio);

        // Playing is not posing, so it makes no difference to what is saved.
        let contents = studio.contents();
        studio.play(0.5, 1.0);
        assert_eq!(studio.contents(), contents);
        studio.stop_playing();

        while studio.can_undo() {
            studio.undo();
        }
        assert!(everything(&studio) == clean);
        assert!(!studio.is_unsaved() && is_untouched());
        studio.set_mirror(true);
        assert!(studio.is_unsaved() && is_untouched());
        studio.redo();
        studio.save().unwrap();
        assert!(!studio.is_unsaved() && !is_untouched());
        assert_same(&studio, &reopen(&path));
        // Undo goes back past the save, on the table only.
        let saved = std::fs::read_to_string(&path).unwrap();
        studio.undo();
        assert!(studio.is_unsaved());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), saved);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
