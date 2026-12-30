use std::{
    collections::{HashMap, HashSet},
    error::Error,
    fmt,
    sync::Arc,
};

use glam::{Quat, Vec2, Vec3};

use crate::{
    Beat, CrossSection, Expression, Eye, Field, Flow, Fold, Form, Head, Hide, Miter, Pad, Part,
    Plate, PosedHead, PosedPlate, PosedTug, Root, Rooting, Sac, Shaped, Side, Strap, Sway,
    TaperedCapsule, Tie, Tug, Turning, Web, WebPanel,
    beat::Rhythm,
    capsule::square_front,
    contact::{Anatomy, Limb as Piece, Mount},
    fat::Fat,
    memo::{Digest, Key, Memo},
    one_skin::Resting,
    plate::{Bed, Cover, Seat},
    side::twin_name,
    snug::Skeleton,
    solid::{Run, Stop as Joined},
    strap::{JointBend, RootSeat, StrapBed, bow, bunching, fuller, shortened},
    tie::Place,
    tug::{Footing, shared},
    web::Stop,
    wring::twist_about,
};

/// Where plates and eyes lie on the resting skin, and the flesh that they lie on if it is not
/// all of it.
static PLATE_BEDS: Memo<(Option<Arc<Field>>, Bed), 1024> = Memo::new();
/// The flesh that belongs to a limb. See [`Armature::alone`].
static ALONE: Memo<Option<Arc<Field>>, 64> = Memo::new();
static EYE_BEDS: Memo<[Vec3; 2], 1024> = Memo::new();

/// A control point: a ball of clay that bones grow out of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Joint {
    pub position: Vec3,
    pub radius: f32,
    /// How broadly the bones that leave this joint melt into the body. Zero is a
    /// hard crease. The more a joint folds, the less of it applies.
    pub softness: f32,
    /// How firm the flesh is that folds here, from 0 to 1. The firmer it is, the less
    /// it squashes. Beyond [`TONE`](Self::TONE) it also stops the bend, sooner where
    /// the limb is thick and short.
    pub tone: f32,
    /// How much what is beyond it lags behind and swings when it is moved, from 0 for
    /// fixed to 1. See [`Sway`].
    pub loose: f32,
    /// How deep the skin creases where it bends, from 0 for smooth to 1.
    pub crease: f32,
    /// How much plumper the flesh is around here than the whole creature, or bonier
    /// below zero. See [`Armature::set_fat`].
    pub fat: f32,
    /// Which way it turns, and how far.
    pub turning: Turning,
    /// How far the limb that starts here can glide over the body it grows from, in meters.
    /// See [`Armature::set_glide`].
    pub glide: f32,
    /// How much of its twist wrings the limb before it, from 0 to 1. A hand turns over
    /// because the whole forearm does, up to the elbow. At 0 all of that is right at the
    /// joint.
    pub wring: f32,
    /// How thick the hard bone inside of the flesh is here, as a share of that. `None` is as
    /// thick as usual. See [`Armature::core`].
    pub core: Option<f32>,
    /// How wide that bone is for its depth.
    pub core_aspect: f32,
}

impl Joint {
    /// The tone of flesh that nobody has made softer or firmer.
    pub const TONE: f32 = 0.5;

    /// A joint of ordinary tone.
    pub const fn new(position: Vec3, radius: f32, softness: f32) -> Self {
        Self {
            position,
            radius,
            softness,
            tone: Self::TONE,
            loose: 0.0,
            crease: 0.0,
            fat: 0.0,
            turning: Turning::Free,
            glide: 0.0,
            wring: 1.0,
            core: None,
            core_aspect: 1.0,
        }
    }
}

/// The flesh between a joint and its parent.
#[derive(Clone, Debug, PartialEq)]
pub struct Bone {
    /// Which way the section's front faces.
    pub front: Vec3,
    /// Sections at the parent's end and at the joint's own end.
    pub sections: [CrossSection; 2],
    /// Whether the thickness levels off at both ends instead of changing evenly along the
    /// bone. Bones that do this meet without a ring, whatever their sections are.
    pub is_level: bool,
    /// How much the flesh thins when the bone is stretched and thickens when it
    /// is squashed. 0 is rigid, 1 keeps its volume, more exaggerates.
    pub elasticity: f32,
    /// Which way it leaves the straight line between its joints at its start and at its end:
    /// to the side and to the front, per unit along. It stays one bone, and what hangs on it
    /// comes along.
    pub bow: [Vec2; 2],
    /// Whether it goes over into the bones of its limb before and after it as one smooth
    /// curve.
    pub is_curved: bool,
    /// The shape of the flesh, if it has one beyond its sections.
    pub shaped: Option<Shaped>,
    /// How solid it is. At 0 it is flesh. Above that it is a hard piece of its own that lies
    /// in the skin like a [`Plate`], together with the solid bones that follow it. The
    /// more solid, the less the joints within it bend, down to not at all at 1.
    pub solid: f32,
    /// What a solid one is like. That of the first bone goes for the whole piece.
    pub form: Form,
    /// Whether it only helps to shape the body. It holds flesh and muscles and moves like
    /// any other, but stays out of the exported skeleton.
    pub is_secondary: bool,
}

impl Default for Bone {
    fn default() -> Self {
        Self {
            front: Vec3::Z,
            sections: [CrossSection::ROUND; 2],
            is_level: false,
            elasticity: 0.0,
            bow: [Vec2::ZERO; 2],
            is_curved: false,
            shaped: None,
            solid: 0.0,
            form: Form::default(),
            is_secondary: false,
        }
    }
}

/// Handle to a joint. Only meaningful for the armature that returned it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JointId(pub(crate) usize);

/// How thick a bone is next to the flesh around it from where on it can show through that.
const THICK: f32 = 0.85;

/// How far a knee bends, in radians. A plate that sinks into it has sunk all the way then.
const DEEP_BEND: f32 = 2.4;

/// The bulk of a muscled limb is a muscle on each side of a thinner core. All of
/// these are relative to the limb's radius.
const CORE: f32 = 0.55;
/// How thick the muscle and the one behind it are, and how far from the bone.
const FRONT: [f32; 2] = [0.75, 0.42];
const BACK: [f32; 2] = [0.66, 0.38];
/// How far a muscle rises as it doubles in thickness.
const MUSCLE_RISE: f32 = 0.35;
/// How far from the bone a muscle pulls at a joint that it ends at, relative to how thick
/// the joint is. More than in life, or a bent wrist would hardly show in the forearm.
const LEVER: f32 = 2.5;
/// How broadly a muscle melts into its limb, relative to the limb's radius. Low
/// enough to leave a groove around it.
const MUSCLE_SOFTNESS: f32 = 0.15;
/// Softness left in a joint that is folded flat, as a fraction.
const FOLDED_SOFTNESS: f32 = 0.1;

/// How far flesh rises beside the crease of a joint that is folded shut, and how
/// far from the crease, relative to the thickness of the flesh that meets there.
const ROLL_HEIGHT: f32 = 0.35;
const ROLL_WIDTH: f32 = 0.62;
/// How far around the limb the rolls go, on the same scale. Much more than this is a cuff.
const ROLL_REACH: f32 = 1.7;
/// How much of that is left in the softest and the firmest flesh.
const ROLL_SOFT: f32 = 1.8;
const ROLL_FIRM: f32 = 0.25;
/// How close the sides of a joint get in the firmest flesh, as the sine of half the
/// angle between them: relative to how thick the limb is for its length, and at least
/// and at most.
const FIRM_STOP: f32 = 3.5;
const FIRM_STOPS: [f32; 2] = [0.5, 0.87];

/// How far along a limb to look which way it leaves the body, relative to its radius.
const START: f32 = 0.3;

/// A plate that faces sideways more than this is the mirror image of one on the other
/// side.
const LEFT: f32 = 0.1;

/// Turns a joint partway along a limb into the belly of a muscle.
#[derive(Clone, Copy)]
struct Muscle {
    /// The joint after the belly. The belly rides the line from its parent to here.
    next: usize,
    /// Where the muscle pulls: `next`, or a joint beyond it.
    insertion: usize,
    bulge: f32,
}

/// Where a limb comes out of the side of the body, instead of out of a joint.
#[derive(Clone, Copy)]
pub(crate) struct Sprout {
    /// The far end of the bone it rides on, which starts at the parent. `None` if
    /// it stays with the parent alone.
    pub(crate) next: Option<usize>,
    /// How far along that bone it is, from 0 to 1.
    pub(crate) t: f32,
}

#[derive(Clone)]
struct Limb {
    name: Arc<str>,
    parent: usize,
    depth: usize,
    joint: Joint,
    bone: Bone,
    muscle: Option<Muscle>,
    sprout: Option<Sprout>,
}

/// A tree of named joints. It starts as a single ball of clay at the root.
///
/// A bone goes by the name of the joint it leads to.
#[derive(Clone)]
pub struct Armature {
    root_name: Arc<str>,
    root: Joint,
    /// `limbs[i]` holds joint `i + 1`; joint 0 is the root.
    limbs: Vec<Limb>,
    plates: Vec<Plate>,
    straps: Vec<Strap>,
    webs: Vec<Web>,
    heads: Vec<Head>,
    eyes: Vec<Eye>,
    hides: Vec<Hide>,
    pub(crate) expressions: Vec<Expression>,
    pub(crate) tugs: Vec<Tug>,
    /// What holds its skin out from inside.
    pub(crate) sacs: Vec<Sac>,
    pub(crate) ties: Vec<Tie>,
    pub(crate) beats: Vec<Beat>,
    fuses: Vec<[Arc<str>; 2]>,
    pub(crate) bonds: Vec<[Arc<str>; 2]>,
    fat: Fat,
    jiggle: f32,
    squish: f32,
    tight: f32,
    /// Fat that is painted on.
    pads: Arc<[Pad]>,
    /// Parts and joints that are exported in a layer of their own, with its name.
    layers: Vec<[Arc<str>; 2]>,
    /// Kept from the last time it was compiled.
    resting: Resting,
    /// Limbs whose bones come in segments, and how long each is next to the others.
    pub(crate) segments: Vec<(Arc<str>, Vec<f32>)>,
}

/// What happens to the joints beyond one that moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Follow {
    /// They come along, so moving a wrist brings the hand.
    Limb,
    /// They stay put, and only the bones that touch the joint change.
    Nothing,
}

/// How an armature's joints are turned and its bones stretched. Starts at rest.
#[derive(Clone, Debug, Default)]
pub struct Pose {
    /// Indexed by joint. Joints past the end are at rest.
    joints: Vec<(Quat, f32)>,
    /// How far limbs have glided over the body, by their first joint. See
    /// [`glide`](Self::glide).
    glides: Vec<(JointId, Vec2)>,
    /// How far the jaws of heads and the lids of eyes are open, by name. The rest are as
    /// they are at rest.
    openings: Vec<(Arc<str>, f32)>,
    /// How much of each [`Expression`] there is on the left and on the right, from 0 to 1.
    /// The rest are not there.
    pub(crate) expressions: Vec<(Arc<str>, [f32; 2])>,
    /// The one whose joints and openings are the ones of this pose, while it is being made.
    pub(crate) shaping: Option<Arc<str>>,
    /// How far the root has moved, and all of the body with it.
    shift: Vec3,
    /// Joints that have been forced past their limits. They turn any way until they heal.
    broken: Vec<JointId>,
    /// Joints that stay where they are in the world while others are pulled.
    pins: Vec<JointId>,
    pub(crate) rhythm: Rhythm,
}

impl Pose {
    /// Turns everything beyond `joint` about it. The rotation is relative to rest
    /// and rides along with the joints before it.
    pub fn bend(&mut self, joint: JointId, rotation: Quat) -> &mut Self {
        self.slot(joint).0 = rotation;
        self
    }

    /// Sets the length of the bone leading to `joint`, relative to rest.
    pub fn stretch(&mut self, joint: JointId, factor: f32) -> &mut Self {
        self.slot(joint).1 = factor;
        self
    }

    /// How long the bone leading to `joint` is, relative to rest.
    pub fn stretched(&self, joint: JointId) -> f32 {
        self.at(joint.0).1
    }

    /// Moves the whole body this far from where it is at rest.
    pub fn shift(&mut self, by: Vec3) -> &mut Self {
        self.shift = by;
        self
    }

    /// How far the whole body has moved.
    pub fn shifted(&self) -> Vec3 {
        self.shift
    }

    /// Lets a joint turn past its limits, or holds it to them again.
    pub fn set_broken(&mut self, joint: JointId, is_broken: bool) -> &mut Self {
        self.broken.retain(|other| *other != joint);
        if is_broken {
            self.broken.push(joint);
        }
        self
    }

    /// Whether a joint has been forced past its limits.
    pub fn is_broken(&self, joint: JointId) -> bool {
        self.broken.contains(&joint)
    }

    /// Keeps a joint where it is while others are [pulled](Armature::reach), or lets it go.
    pub fn set_pin(&mut self, joint: JointId, is_pinned: bool) -> &mut Self {
        self.pins.retain(|other| *other != joint);
        if is_pinned {
            self.pins.push(joint);
        }
        self
    }

    pub fn is_pinned(&self, joint: JointId) -> bool {
        self.pins.contains(&joint)
    }

    /// The joints that stay put.
    pub fn pins(&self) -> &[JointId] {
        &self.pins
    }

    /// Whether the body is as it was shaped. Pins do not change that.
    pub fn is_at_rest(&self) -> bool {
        self.shift == Vec3::ZERO
            && self.glides.is_empty()
            && self.openings.is_empty()
            && self.expressions.is_empty()
            && self
                .joints
                .iter()
                .all(|joint| *joint == (Quat::IDENTITY, 1.0))
    }

    /// Everything back at rest, with the same joints pinned.
    pub fn relaxed(&self) -> Self {
        Self {
            pins: self.pins.clone(),
            ..Self::default()
        }
    }

    /// Glides a limb over the body it grows from, in meters over the skin: along the bone
    /// beneath, and around it. Only goes as far as the [limb can](Armature::set_glide).
    pub fn glide(&mut self, joint: JointId, by: Vec2) -> &mut Self {
        self.glides.retain(|(other, _)| *other != joint);
        if by != Vec2::ZERO && by.is_finite() {
            self.glides.push((joint, by));
        }
        self
    }

    /// How far a limb has glided, by its first joint.
    pub fn glided(&self, joint: JointId) -> Vec2 {
        let mut glides = self.glides.iter();
        let glided = glides.find(|(other, _)| *other == joint);
        glided.map_or(Vec2::ZERO, |(_, by)| *by)
    }

    fn slot(&mut self, joint: JointId) -> &mut (Quat, f32) {
        if self.joints.len() <= joint.0 {
            self.joints.resize(joint.0 + 1, (Quat::IDENTITY, 1.0));
        }
        &mut self.joints[joint.0]
    }

    /// How a joint is turned, relative to rest.
    pub fn rotation(&self, joint: JointId) -> Quat {
        self.at(joint.0).0
    }

    /// Opens the jaw of a head, in radians, or all lids of an eye, from 0 to 1. `None` puts
    /// them back to rest. `eye.lid1` is only the first lid, and `eye.look_front` and
    /// `eye.look_up` turn the ball, in radians.
    pub fn open(&mut self, name: &str, to: Option<f32>) -> &mut Self {
        self.openings.retain(|(other, _)| **other != *name);
        if let Some(to) = to.filter(|to| to.is_finite()) {
            self.openings.push((name.into(), to));
        }
        self
    }

    /// How far a jaw or an eye is open in this pose, if it is not at rest.
    pub fn opening(&self, name: &str) -> Option<f32> {
        let mut openings = self.openings.iter();
        openings
            .find(|(other, _)| **other == *name)
            .map(|(_, to)| *to)
    }

    /// Makes a face, or whatever else an [`Expression`] is: not at all at 0, and fully at 1.
    pub fn express(&mut self, name: &str, share: f32) -> &mut Self {
        self.express_sides(name, [share; 2])
    }

    /// The same for the left and the right side on their own, so that it can wink.
    pub fn express_sides(&mut self, name: &str, shares: [f32; 2]) -> &mut Self {
        let shares = shares.map(|share| if share > 0.0 { share.min(1.0) } else { 0.0 });
        let mut own = self.expressions.iter_mut();
        // They add up in this order, so that it must not change.
        match own.find(|(other, _)| **other == *name) {
            Some((_, own)) => *own = shares,
            None => self.expressions.push((name.into(), shares)),
        }
        self.expressions.retain(|(_, shares)| *shares != [0.0; 2]);
        self
    }

    /// How much of an expression there is on the left and on the right, from 0 to 1.
    pub fn expressed(&self, name: &str) -> [f32; 2] {
        let mut all = self.expressions.iter();
        all.find(|(other, _)| **other == *name)
            .map_or([0.0; 2], |(_, shares)| *shares)
    }

    /// Takes the joints and openings of this pose for those of an expression, which is all
    /// there then, or stops that. It lets the artist make one by posing.
    pub fn shape(&mut self, name: Option<&str>) -> &mut Self {
        self.shaping = name.map(Arc::from);
        name.map(|name| self.express(name, 1.0));
        self
    }

    /// The expression that this pose is for, if it is for making one.
    pub fn shaped(&self) -> Option<&Arc<str>> {
        self.shaping.as_ref()
    }

    /// Every expression that is there.
    pub fn expressions(&self) -> &[(Arc<str>, [f32; 2])] {
        &self.expressions
    }

    /// All jaws and eyes that are not at rest.
    pub fn openings(&self) -> &[(Arc<str>, f32)] {
        &self.openings
    }

    /// Lets the beats go for so many seconds from rest.
    pub fn run(&mut self, seconds: f32) -> &mut Self {
        self.rhythm.seconds = seconds;
        self
    }

    /// Holds a beat where it is fullest, or lets it go.
    pub fn hold(&mut self, beat: &str, is_held: bool) -> &mut Self {
        self.rhythm.held.retain(|held| &**held != beat);
        if is_held {
            self.rhythm.held.push(beat.into());
        }
        self
    }

    /// How full a beat is, from 0 to 1.
    pub fn fullness(&self, beat: &Beat) -> f32 {
        self.rhythm.of(beat, 0.0)
    }

    pub fn is_held(&self, beat: &str) -> bool {
        self.rhythm.held.iter().any(|held| &**held == beat)
    }

    /// The same pose for a changed armature. Joints are matched by name, and new
    /// ones are at rest.
    pub fn carried(&self, from: &Armature, to: &Armature) -> Self {
        self.carried_over(from, to, |name| Some(name.to_owned()))
    }

    /// The same, where joints have new names. `None` is for one that is gone.
    pub fn carried_over(
        &self,
        from: &Armature,
        to: &Armature,
        rename: impl Fn(&str) -> Option<String>,
    ) -> Self {
        let mut pose = Self {
            rhythm: self.rhythm.clone(),
            openings: self.openings.clone(),
            expressions: self.expressions.clone(),
            shaping: self.shaping.clone(),
            shift: self.shift,
            ..Self::default()
        };
        let carry = |joints: &[JointId]| -> Vec<JointId> {
            let joints = joints.iter().filter(|joint| joint.0 <= from.limbs.len());
            let names = joints.filter_map(|joint| rename(from.name(*joint)));
            names.filter_map(|name| to.find(&name)).collect()
        };
        pose.broken = carry(&self.broken);
        pose.pins = carry(&self.pins);
        pose.openings.retain(|(name, _)| to.opens(name));
        pose.expressions
            .retain(|(name, _)| to.expression(name).is_some());
        pose.shaping = pose.shaping.filter(|name| to.expression(name).is_some());
        for (index, turn) in self.joints.iter().enumerate().take(from.limbs.len() + 1) {
            let name = rename(from.name(JointId(index)));
            if let Some(joint) = name.and_then(|name| to.find(&name)) {
                *pose.slot(joint) = *turn;
            }
        }
        for (joint, by) in &self.glides {
            let name = (joint.0 <= from.limbs.len()).then(|| rename(from.name(*joint)));
            if let Some(joint) = name.flatten().and_then(|name| to.find(&name)) {
                pose.glide(joint, *by);
            }
        }
        pose
    }

    fn at(&self, index: usize) -> (Quat, f32) {
        self.joints
            .get(index)
            .copied()
            .unwrap_or((Quat::IDENTITY, 1.0))
    }
}

impl Armature {
    /// Whether there is a head with a mouth or an eye by this name.
    pub fn opens(&self, name: &str) -> bool {
        let mut heads = self.heads.iter();
        heads.any(|head| *head.name == *name && head.mouth.is_some())
            || self.eyes.iter().any(|eye| eye.opens(name))
    }

    pub const ROOT: JointId = JointId(0);

    pub fn new(name: impl Into<Arc<str>>, root: Joint) -> Self {
        Self {
            root_name: name.into(),
            root,
            limbs: Vec::new(),
            plates: Vec::new(),
            straps: Vec::new(),
            webs: Vec::new(),
            heads: Vec::new(),
            eyes: Vec::new(),
            hides: Vec::new(),
            expressions: Vec::new(),
            tugs: Vec::new(),
            sacs: Vec::new(),
            ties: Vec::new(),
            beats: Vec::new(),
            fuses: Vec::new(),
            bonds: Vec::new(),
            fat: Fat::default(),
            jiggle: 0.0,
            squish: Self::SQUISH,
            tight: 0.0,
            pads: Arc::new([]),
            layers: Vec::new(),
            resting: Resting::default(),
            segments: Vec::new(),
        }
    }

    /// Drags a new joint out of `parent`.
    ///
    /// # Panics
    ///
    /// If `parent` belongs to another armature and does not exist here.
    pub fn grow(
        &mut self,
        parent: JointId,
        name: impl Into<Arc<str>>,
        joint: Joint,
        bone: Bone,
    ) -> JointId {
        let depth = match parent.0 {
            0 => 1,
            i => self.limbs[i - 1].depth + 1,
        };
        self.limbs.push(Limb {
            name: name.into(),
            parent: parent.0,
            depth,
            joint,
            bone,
            muscle: None,
            sprout: None,
        });
        JointId(self.limbs.len())
    }

    /// Starts a limb partway along a bone: `t` of the way from `parent` to `next`,
    /// or at `parent` itself without a `next`. The limb then grows from the joint
    /// this returns, and keeps its place on the bone when the body changes.
    ///
    /// The joint may sit off the bone. Flesh of the joint's own thickness connects
    /// the two.
    ///
    /// # Panics
    ///
    /// If `next` does not grow from `parent`.
    pub fn sprout(
        &mut self,
        parent: JointId,
        next: Option<(JointId, f32)>,
        name: impl Into<Arc<str>>,
        joint: Joint,
    ) -> JointId {
        if let Some((next, _)) = next {
            assert!(
                self.parent(next.0) == Some(parent.0),
                "a limb must ride on a single bone"
            );
        }
        let id = self.grow(parent, name, joint, Bone::default());
        self.limbs[id.0 - 1].sprout = Some(Sprout {
            next: next.map(|(next, _)| next.0),
            t: next.map_or(0.0, |(_, t)| t),
        });
        id
    }

    /// Whether a limb [sprouts](Self::sprout) from this joint.
    pub fn is_sprout(&self, joint: JointId) -> bool {
        self.sprout_at(joint.0).is_some()
    }

    /// The first joints of the limbs that [sprout](Self::sprout) from a joint, or from a bone
    /// that starts there.
    pub fn sprouts_on(&self, joint: JointId) -> impl Iterator<Item = JointId> {
        let limbs = (1..).zip(&self.limbs);
        let limbs = limbs.filter(move |(_, limb)| limb.parent == joint.0 && limb.sprout.is_some());
        limbs.map(|(index, _)| JointId(index))
    }

    /// The ends of the bone that a limb [sprouts](Self::sprout) from.
    pub fn bone_under(&self, joint: JointId) -> [Option<JointId>; 2] {
        let Some(sprout) = self.sprout_at(joint.0) else {
            return [None; 2];
        };
        [self.parent_of(joint), sprout.next.map(JointId)]
    }

    /// Where the bone to a joint starts at rest. For the root, that is where it is.
    pub fn start_of_bone(&self, joint: JointId) -> Vec3 {
        match joint.0 {
            0 => self.root.position,
            index => self.anchor(index),
        }
    }

    pub(crate) fn sprout_at(&self, index: usize) -> Option<Sprout> {
        self.limbs[..].get(index.checked_sub(1)?)?.sprout
    }

    /// Where the bone to a joint starts at rest: at its parent, or on the bone that
    /// it sprouts from. The root has none, so that is where the root is.
    ///
    /// # Panics
    ///
    /// If `joint` belongs to another armature and does not exist here.
    pub fn start_of(&self, joint: JointId) -> Vec3 {
        match joint.0 {
            0 => self.joint(0).1.position,
            index => self.anchor(index),
        }
    }

    /// The same for the place in the list of a joint that is not the root.
    pub(crate) fn anchor(&self, index: usize) -> Vec3 {
        let limb = &self.limbs[index - 1];
        let parent = self.joint(limb.parent).1.position;
        match limb.sprout {
            Some(Sprout {
                next: Some(next),
                t,
            }) => self.place_on(JointId(next), t),
            _ => parent,
        }
    }

    /// Removes a joint and everything that grows from it. A limb that has nothing
    /// left but the place it sprouted from goes too. The other joints keep their
    /// names but not their ids. Returns false for the root, which has to stay.
    ///
    /// # Panics
    ///
    /// If `joint` belongs to another armature and does not exist here.
    pub fn remove(&mut self, joint: JointId) -> bool {
        let mut first = joint.0;
        while let Some(parent) = self.parent(first)
            && self.sprout_at(parent).is_some()
            && self.limbs.iter().filter(|l| l.parent == parent).count() == 1
        {
            first = parent;
        }
        if first == 0 {
            return false;
        }
        // Where each joint goes, or `None` if it goes away.
        let mut places = vec![Some(0)];
        let mut kept = 0;
        for (index, limb) in (1..).zip(&self.limbs) {
            let ridden = limb.sprout.and_then(|sprout| sprout.next);
            let stays = index != first
                && places[limb.parent].is_some()
                && ridden.is_none_or(|next| places[next].is_some());
            kept += usize::from(stays);
            places.push(stays.then_some(kept));
        }
        let whole = (!self.webs.is_empty()).then(|| self.clone());
        let mut index = 0;
        self.limbs.retain_mut(|limb| {
            index += 1;
            if places[index].is_none() {
                return false;
            }
            limb.parent = places[limb.parent].expect("it stays, so its parent does");
            if let Some(sprout) = &mut limb.sprout {
                sprout.next = sprout.next.and_then(|next| places[next]);
            }
            // A muscle that loses its far end pulls on what is left.
            limb.muscle = limb.muscle.and_then(|muscle| {
                let next = places[muscle.next]?;
                Some(Muscle {
                    next,
                    insertion: places[muscle.insertion].unwrap_or(next),
                    ..muscle
                })
            });
            true
        });
        let mut plates = std::mem::take(&mut self.plates);
        plates.retain(|plate| self.find(&plate.home).is_some());
        self.plates = plates;
        let mut heads = std::mem::take(&mut self.heads);
        heads.retain(|head| self.find(&head.home).is_some());
        self.heads = heads;
        let mut eyes = std::mem::take(&mut self.eyes);
        eyes.retain(|eye| self.find(&eye.home).is_some());
        self.eyes = eyes;
        let mut tugs = std::mem::take(&mut self.tugs);
        tugs.retain(|tug| self.find(&tug.home).is_some());
        self.tugs = tugs;
        let mut sacs = std::mem::take(&mut self.sacs);
        sacs.retain(|sac| self.find(&sac.home).is_some());
        self.sacs = sacs;
        let mut straps = std::mem::take(&mut self.straps);
        straps.retain(|strap| strap.ends.iter().all(|end| self.find(&end.home).is_some()));
        self.straps = straps;
        if let Some(whole) = whole {
            let webs = whole.webs.iter();
            self.webs = webs.filter_map(|web| web.kept(&whole, self)).collect();
        }
        let mut fuses = std::mem::take(&mut self.fuses);
        fuses.retain(|pair| pair.iter().all(|limb| self.has_limb(limb)));
        self.fuses = fuses;
        self.prune_bonds();
        self.prune_ties();
        true
    }

    /// # Panics
    ///
    /// If `joint` belongs to another armature and does not exist here.
    pub fn joint_at_rest(&self, joint: JointId) -> Joint {
        *self.joint(joint.0).1
    }

    /// Makes the flesh at a joint thicker or thinner.
    ///
    /// # Panics
    ///
    /// If `joint` belongs to another armature and does not exist here.
    pub fn set_radius(&mut self, joint: JointId, radius: f32) {
        match joint.0 {
            0 => self.root.radius = radius,
            i => self.limbs[i - 1].joint.radius = radius,
        }
    }

    /// How bony or plump the creature is, from -1 to 1. At 0 its flesh is as thick as
    /// its joints say.
    pub fn fat(&self) -> f32 {
        self.fat.0
    }

    /// Makes the whole creature bonier or plumper. The joints stay where they are, and
    /// keep the radius they were given.
    pub fn set_fat(&mut self, fat: f32) {
        self.fat = Fat(fat.clamp(-1.0, 1.0));
    }

    /// How loose the flesh of the creature is, from 0 for solid meat to 1 for a waterbed. See
    /// [`Skin`](crate::Skin).
    pub fn jiggle(&self) -> f32 {
        self.jiggle
    }

    pub fn set_jiggle(&mut self, jiggle: f32) {
        self.jiggle = jiggle.clamp(0.0, 1.0);
    }

    /// How much flesh gives way where a creature has nothing to say about it.
    pub const SQUISH: f32 = 0.5;

    /// How much the flesh gives way where it meets the floor, from 0 for not at all to 1. See
    /// [`Press`](crate::Press).
    pub fn squish(&self) -> f32 {
        self.squish
    }

    pub fn set_squish(&mut self, squish: f32) {
        self.squish = squish.clamp(0.0, 1.0);
    }

    /// How tight the skin is.
    pub fn tight(&self) -> f32 {
        self.tight
    }

    /// Pulls the skin tight over bones and muscles, from 0 for the shape that the flesh was
    /// given to 1. It only shows with [clay](crate::Clay) that follows it.
    pub fn set_tight(&mut self, tight: f32) {
        self.tight = tight.clamp(0.0, 1.0);
    }

    /// Fat that is painted on.
    pub fn pads(&self) -> &[Pad] {
        &self.pads
    }

    /// Paints fat on. A later one decides how loose the flesh is where two overlap. Like tight
    /// skin it only shows with [clay](crate::Clay) that follows it.
    pub fn set_pads(&mut self, pads: Vec<Pad>) {
        self.pads = pads.into();
    }

    /// Whether any of the flesh can swing.
    pub fn is_loose(&self) -> bool {
        self.jiggle > 0.0 || self.pads.iter().any(|pad| pad.kind.loose > 0.0)
    }

    /// Makes the flesh around a joint plumper or bonier than the rest of the creature. See
    /// [`Joint::fat`].
    ///
    /// # Panics
    ///
    /// If `joint` belongs to another armature and does not exist here.
    pub fn set_fat_at(&mut self, joint: JointId, fat: f32) {
        match joint.0 {
            0 => self.root.fat = fat,
            i => self.limbs[i - 1].joint.fat = fat,
        }
    }

    /// What there is at a joint, with that of the whole creature.
    fn fat_at(&self, index: usize) -> Fat {
        Fat((self.fat.0 + self.joint(index).1.fat).clamp(-1.0, 1.0))
    }

    /// What there is halfway along a bone.
    fn fat_between(&self, a: usize, b: usize) -> Fat {
        Fat(0.5 * (self.fat_at(a).0 + self.fat_at(b).0))
    }

    /// Makes the flesh at a joint softer or firmer. See [`Joint::tone`].
    ///
    /// # Panics
    ///
    /// If `joint` belongs to another armature and does not exist here.
    pub fn set_tone(&mut self, joint: JointId, tone: f32) {
        match joint.0 {
            0 => self.root.tone = tone,
            i => self.limbs[i - 1].joint.tone = tone,
        }
    }

    /// Creases the skin where a joint bends it. See [`Joint::crease`].
    ///
    /// # Panics
    ///
    /// If `joint` belongs to another armature and does not exist here.
    pub fn set_crease(&mut self, joint: JointId, crease: f32) {
        self.joint_mut(joint).crease = crease;
    }

    /// Locks a joint, limits it or lets it go. See [`Turning`].
    ///
    /// # Panics
    ///
    /// If `joint` belongs to another armature and does not exist here.
    pub fn set_turning(&mut self, joint: JointId, turning: Turning) {
        self.joint_mut(joint).turning = turning.tidy();
    }

    pub(crate) fn joint_mut(&mut self, joint: JointId) -> &mut Joint {
        match joint.0 {
            0 => &mut self.root,
            i => &mut self.limbs[i - 1].joint,
        }
    }

    /// Makes the limb that a joint is in this loose, from where it leaves the body to its
    /// end. Limbs that sprout from it stay as they are. See [`Joint::loose`].
    pub fn set_loose(&mut self, joint: JointId, loose: f32) {
        let mut base = joint.0;
        while base > 0 && self.limbs[base - 1].sprout.is_none() {
            base = self.limbs[base - 1].parent;
        }
        let mut is_in = vec![false; self.limbs.len() + 1];
        is_in[base] = true;
        for index in 1..is_in.len() {
            let limb = &self.limbs[index - 1];
            is_in[index] |= limb.sprout.is_none() && is_in[limb.parent];
        }
        let limbs = self.limbs.iter_mut().map(|limb| &mut limb.joint);
        let joints = std::iter::once(&mut self.root).chain(limbs);
        for (joint, _) in joints.zip(is_in).filter(|(_, is_in)| *is_in) {
            joint.loose = loose;
        }
    }

    /// The far ends of the bones that turn with a joint.
    pub(crate) fn ends_beyond(&self, joint: usize) -> impl Iterator<Item = usize> {
        let limbs = (1..).zip(&self.limbs);
        let limbs = limbs.filter(move |(_, limb)| limb.parent == joint && limb.sprout.is_none());
        // A belly lies on its bone, so it is no end.
        limbs.map(|(index, limb)| limb.muscle.map_or(index, |muscle| muscle.next))
    }

    /// How many joints there are besides the root.
    pub(crate) fn count_limbs(&self) -> usize {
        self.limbs.len()
    }

    /// Whether anything grows from a joint, limbs on its side included.
    pub(crate) fn has_beyond(&self, joint: usize) -> bool {
        self.limbs.iter().any(|limb| limb.parent == joint)
    }

    /// Whether flesh can fold at a joint, so that its [tone](Joint::tone) matters. It
    /// needs a bone on both sides.
    pub fn folds(&self, joint: JointId) -> bool {
        joint.0 > 0 && !self.is_belly(joint) && !self.is_sprout(joint) && self.children(joint.0) > 0
    }

    /// The pose as the body can take it. Limits and firm flesh stop some joints short.
    ///
    /// Everything that takes a pose allows for this by itself.
    pub fn settled(&self, pose: &Pose) -> Pose {
        let mut settled = pose.clone();
        for (index, (bend, _)) in settled.joints.iter_mut().enumerate() {
            if index <= self.limbs.len() && !pose.is_broken(JointId(index)) {
                *bend = self.held(index, *bend);
            }
        }
        for (joint, by) in &mut settled.glides {
            if joint.0 <= self.limbs.len() {
                *by = self.glide_held(joint.0, *by);
            }
        }
        settled
    }

    /// Whether the bone to a joint is solid. One with a muscle on it never is.
    pub fn is_solid(&self, joint: JointId) -> bool {
        joint.0.checked_sub(1).is_some_and(|i| {
            let limb = &self.limbs[i];
            limb.bone.solid > 0.0
                && limb.muscle.is_none()
                && !(limb.parent > 0 && self.is_next(limb.parent, joint.0))
        })
    }

    /// Changes how solid the bone to a joint is, and what it is like. Nothing happens to
    /// the root, which has none.
    ///
    /// # Panics
    ///
    /// If `joint` belongs to another armature and does not exist here.
    pub fn set_solid(&mut self, joint: JointId, solid: f32, form: Form) {
        if joint.0 > 0 {
            let bone = &mut self.limbs[joint.0 - 1].bone;
            (bone.solid, bone.form) = (solid, form);
        }
    }

    /// Whether the bone to a joint stays out of the exported skeleton. See
    /// [`Bone::is_secondary`]. What grows from it does not have to. The root always counts
    /// as primary.
    pub fn is_secondary(&self, joint: JointId) -> bool {
        joint.0 > 0 && self.limbs[joint.0 - 1].bone.is_secondary
    }

    /// Changes that. Nothing happens to the root.
    ///
    /// # Panics
    ///
    /// If `joint` belongs to another armature and does not exist here.
    pub fn set_secondary(&mut self, joint: JointId, is_secondary: bool) {
        if joint.0 > 0 {
            self.limbs[joint.0 - 1].bone.is_secondary = is_secondary;
        }
    }

    /// The layer that a joint, plate or head is exported in, if someone chose one.
    pub fn export_layer(&self, name: &str) -> Option<&str> {
        let layer = self.layers.iter().find(|[part, _]| **part == *name);
        layer.map(|[_, layer]| &**layer)
    }

    /// Chooses the layer that a joint, plate or head is exported in.
    pub fn set_export_layer(&mut self, name: &str, layer: Option<&str>) {
        self.layers.retain(|[part, _]| **part != *name);
        if let Some(layer) = layer {
            self.layers.push([name.into(), layer.into()]);
        }
    }

    /// How much of a turn a joint takes, from 0 to 1. Those within a solid piece resist,
    /// but a whole one can turn where it sprouts from the body.
    pub(crate) fn give_in(&self, index: usize) -> f32 {
        if !self.is_solid(JointId(index)) || self.sprout_at(index).is_some() {
            return 1.0;
        }
        1.0 - self.limbs[index - 1].bone.solid
    }

    /// How far a pose stretches the bone to a joint. Solid ones keep their length.
    fn stretch_at(&self, index: usize, pose: &Pose) -> f32 {
        if self.is_solid(JointId(index)) {
            return 1.0;
        }
        // Both halves of a muscle's bone are as long as the outer one says.
        let half = self.after_belly(JointId(index));
        pose.at(half.map_or(index, |next| next.0)).1
    }

    /// The first joint of the solid piece that a joint is in, if it is in one. The piece
    /// goes by its name in [`Field::plates`].
    pub fn solid_root(&self, joint: JointId) -> Option<JointId> {
        self.solid_root_by(joint, |before| self.solid_after(before))
    }

    /// The same if it is known which joint comes after each in a solid piece.
    fn solid_root_by(
        &self,
        joint: JointId,
        after: impl Fn(usize) -> Option<usize>,
    ) -> Option<JointId> {
        let mut first = self.is_solid(joint).then_some(joint)?;
        while self.sprout_at(first.0).is_none()
            && let Some(before) = self.parent_of(first)
            && self.is_solid(before)
            && after(before.0) == Some(first.0)
        {
            first = before;
        }
        Some(first)
    }

    /// The joint after this one in the same solid piece.
    fn solid_after(&self, index: usize) -> Option<usize> {
        (1..=self.limbs.len()).find(|next| {
            let limb = &self.limbs[next - 1];
            limb.parent == index && limb.sprout.is_none() && self.is_solid(JointId(*next))
        })
    }

    /// The same for all joints. Asking for one after the other takes long with hundreds.
    fn all_solid_after(&self) -> Vec<Option<usize>> {
        let mut after = vec![None; self.limbs.len() + 1];
        for (next, limb) in (1..).zip(&self.limbs) {
            let after = &mut after[limb.parent];
            if after.is_none() && limb.sprout.is_none() && self.is_solid(JointId(next)) {
                *after = Some(next);
            }
        }
        after
    }

    /// The joints of the solid piece that starts with this one, in order.
    pub fn solid_piece(&self, first: JointId) -> Vec<JointId> {
        let next = |joint: &JointId| self.solid_after(joint.0).map(JointId);
        std::iter::successors(Some(first), next).collect()
    }

    /// The joint that a solid piece turns with, which is where it leaves the flesh.
    fn pivot(&self, first: JointId) -> usize {
        match self.sprout_at(first.0) {
            Some(_) => first.0,
            None => self.limbs[first.0 - 1].parent,
        }
    }

    /// The solid bones, in the pose that puts the joints in these places.
    fn solid_limbs(&self, frames: &[(Vec3, Quat)]) -> Vec<PosedPlate> {
        let joints = (1..=self.limbs.len()).map(JointId);
        let after = self.all_solid_after();
        let root = |joint| self.solid_root_by(joint, |before| after[before]);
        let firsts = joints.filter(|joint| root(*joint) == Some(*joint));
        let limbs = firsts.map(|first| {
            let limb = &self.limbs[first.0 - 1];
            let next = |joint: &JointId| after[joint.0].map(JointId);
            let bones: Vec<_> = std::iter::successors(Some(first), next).collect();
            let pivot = self.pivot(first);
            let (to, turn) = frames[pivot];
            let start = self.anchor(first.0);
            // What sprouts is as thick as itself where it starts, and what carries on a
            // finger is as thick there as the artist made its first joint.
            let root = Joined {
                rest: start,
                radius: limb.joint.radius,
                posed: to + turn * (start - self.joint(pivot).1.position),
                turn,
            };
            let stops = bones.iter().map(|joint| {
                let (_, at_rest) = self.joint(joint.0);
                let (posed, turn) = frames[joint.0];
                Joined {
                    rest: at_rest.position,
                    radius: at_rest.radius,
                    posed,
                    turn,
                }
            });
            // The first bone of what sprouts is only a stub.
            let has_stub = limb.sprout.is_some();
            let shown = bones.get(usize::from(has_stub)).unwrap_or(&first);
            let shown = &self.limbs[shown.0 - 1].bone;
            let run = Run {
                form: limb.bone.form,
                stops: std::iter::once(root).chain(stops).collect(),
                has_stub,
                front: shown.front,
                section: shown.sections[1],
            };
            run.placed(limb.name.clone())
        });
        limbs.collect()
    }

    /// The place of a solid bone at rest, and the joint that it turns with. It has no flesh
    /// of its own that would tell.
    fn solid_bone(&self, name: &str) -> Option<(TaperedCapsule, usize)> {
        let joint = self.find(name)?;
        let pivot = self.pivot(self.solid_root(joint)?);
        let limb = &self.limbs[joint.0 - 1];
        let (to, radius) = (limb.joint.position, limb.joint.radius);
        let round = [CrossSection::ROUND; 2];
        let from = self.anchor(joint.0);
        let bone = TaperedCapsule::new(from, to, radius, radius, limb.bone.front, round);
        Some((bone, pivot))
    }

    /// Whether the root is a ball of its own, because no flesh grows from it.
    pub(crate) fn is_ball(&self) -> bool {
        let mut limbs = (1..).zip(&self.limbs);
        !limbs.any(|(index, limb)| {
            limb.parent == 0 && limb.sprout.is_none() && !self.is_solid(JointId(index))
        })
    }

    /// The nearest turn that the limits of a joint and its flesh allow.
    pub(crate) fn held(&self, index: usize, bend: Quat) -> Quat {
        let joint = JointId(index);
        let bend = match self.give_in(index) {
            1.0 => bend,
            give => Quat::IDENTITY.slerp(bend, give),
        };
        let mut held = self.limited(joint, bend);
        // Firm flesh pushes straight back, which may not be the way that the joint turns.
        for _ in 0..8 {
            let next = self.limited(joint, self.firm(index, held));
            if next.angle_between(held) < 1e-5 {
                break;
            }
            held = next;
        }
        held
    }

    /// The same in a pose, where a broken joint has no limits.
    pub(crate) fn held_in(&self, pose: &Pose, index: usize, bend: Quat) -> Quat {
        if pose.is_broken(JointId(index)) {
            bend
        } else {
            self.held(index, bend)
        }
    }

    /// Opens a joint again as far as its flesh is too firm to bend.
    fn firm(&self, index: usize, bend: Quat) -> Quat {
        let joint = *self.joint(index).1;
        let firm = (2.0 * (joint.tone - Joint::TONE)).max(0.0).sqrt();
        if firm <= 0.0 || bend == Quat::IDENTITY || !self.folds(JointId(index)) {
            return bend;
        }
        // Muscles count as part of the bone they lie on.
        let place = |i: usize| self.joint(i).1.position - joint.position;
        let before = self.limbs[index - 1].parent;
        let (back, thick) = if self.is_belly(JointId(before)) {
            let start = self.limbs[before - 1].parent;
            (place(start), self.joint(before).1.radius)
        } else {
            (place(before), 0.0)
        };
        let Some(up) = back.try_normalize() else {
            return bend;
        };
        let mut held = bend;
        // Opening one side of a fork can close another. Go round until it settles.
        for _ in 0..4 {
            let last = held;
            for (child, limb) in (1..).zip(&self.limbs) {
                if limb.parent != index || limb.sprout.is_some() {
                    continue;
                }
                let (ahead, muscle) = match limb.muscle {
                    Some(muscle) => (place(muscle.next), limb.joint.radius),
                    None => (place(child), 0.0),
                };
                let Some(out) = ahead.try_normalize() else {
                    continue;
                };
                let thick = thick.max(muscle).max(joint.radius);
                let [least, most] = FIRM_STOPS;
                let length = back.length().min(ahead.length());
                let half = (FIRM_STOP * thick / length).clamp(least, most).asin();
                // A limb that is made folded can stay that way.
                let stop = (2.0 * half * firm).min(out.angle_between(up));
                let now = held * out;
                let short = stop - now.angle_between(up);
                if short > 1e-6 {
                    let axis = up.cross(now).try_normalize();
                    let axis = axis.or_else(|| up.cross(out).try_normalize());
                    let axis = axis.unwrap_or_else(|| up.any_orthonormal_vector());
                    held = (Quat::from_axis_angle(axis, short) * held).normalize();
                }
            }
            if held == last {
                break;
            }
        }
        held
    }

    /// How wide the flesh at a joint is for its depth. See [`CrossSection::aspect`].
    ///
    /// # Panics
    ///
    /// If `joint` belongs to another armature and does not exist here.
    pub fn aspect(&self, joint: JointId) -> f32 {
        self.section(joint.0).aspect
    }

    /// Makes the flesh at a joint wide and flat above 1, or deep and narrow below, on
    /// the bones on both sides. A root that nothing grows from stays a ball.
    ///
    /// # Panics
    ///
    /// If `joint` belongs to another armature and does not exist here.
    pub fn set_aspect(&mut self, joint: JointId, aspect: f32) {
        if joint.0 > 0 {
            let bone = &mut self.limbs[joint.0 - 1].bone;
            bone.sections[1].aspect = aspect;
            bone.is_level = true;
        }
        for limb in &mut self.limbs {
            if limb.parent == joint.0 && limb.sprout.is_none() {
                limb.bone.sections[0].aspect = aspect;
                limb.bone.is_level = true;
            }
        }
    }

    /// The section at a joint, as the bones beyond it start.
    fn section(&self, index: usize) -> CrossSection {
        let mut beyond = self.limbs.iter();
        let beyond = beyond.find(|limb| limb.parent == index && limb.sprout.is_none());
        match beyond {
            Some(limb) => limb.bone.sections[0],
            None if index > 0 => self.limbs[index - 1].bone.sections[1],
            None => CrossSection::ROUND,
        }
    }

    /// Where limbs on the side of the body have to start at rest to keep their place on
    /// it, now that it is thicker, wider or deeper than it was in `before`. Only those
    /// that have to move are listed.
    ///
    /// `before` must have the same joints in the same places.
    pub fn reseated(&self, before: &Self) -> Vec<(JointId, Vec3)> {
        // Half of the width and depth.
        let girth = |body: &Self, index: usize| {
            let flat = body.section(index).aspect.sqrt();
            let radius = body.joint(index).1.radius;
            Vec2::new(radius * flat, radius / flat)
        };
        let seats = (1..).zip(&self.limbs).filter_map(|(index, limb)| {
            let Sprout { next, t } = limb.sprout?;
            let ends = [limb.parent, next.unwrap_or(limb.parent)];
            let across = |body: &Self| girth(body, ends[0]).lerp(girth(body, ends[1]), t);
            let grown = across(self) / across(before);
            // The bone it sits on, or one that meets the joint it sits on. A ball has none.
            let beyond = || {
                let mut limbs = (1..).zip(&self.limbs);
                limbs.find(|(_, l)| l.parent == limb.parent && l.sprout.is_none())
            };
            let bone = next
                .or_else(|| beyond().map(|(index, _)| index))
                .unwrap_or(limb.parent);
            let off = limb.joint.position - self.anchor(index);
            let shift = if bone == 0 {
                off * (grown.x - 1.0)
            } else {
                let leads = &self.limbs[bone - 1];
                let axis = (leads.joint.position - self.anchor(bone)).try_normalize()?;
                let front = square_front(leads.bone.front, axis);
                let side = axis.cross(front);
                side * (off.dot(side) * (grown.x - 1.0))
                    + front * (off.dot(front) * (grown.y - 1.0))
            };
            (shift.length() > 1e-5).then(|| (JointId(index), limb.joint.position + shift))
        });
        seats.collect()
    }

    /// Where limbs that sit on the skin of a head, such as ears and horns, have to start at
    /// rest to stay on it, now that it has another shape than in `before`. Only those that
    /// have to move are listed.
    ///
    /// `before` must have the same joints, all of them in the same places except for the end of
    /// the bone inside the head and what goes along with that.
    pub fn reseated_on(
        &self,
        head: &str,
        before: &Self,
        flow: Option<&Flow>,
    ) -> Vec<(JointId, Vec3)> {
        let find = |body: &Self| body.heads.iter().find(|own| *own.name == *head).cloned();
        let (Some(was), Some(now)) = (find(before), find(self)) else {
            return Vec::new();
        };
        let Some(home) = self.find(&was.home) else {
            return Vec::new();
        };
        // One can also start at the other end of the bone inside the head, as a nose may.
        let root = self.parent_of(home).map(|root| root.0);
        let inside: Vec<usize> = std::iter::successors(Some(home), |joint| self.parent_of(*joint))
            .map(|joint| joint.0)
            .collect();
        let sits = |index: usize, limb: &Limb| {
            let next = limb.sprout.and_then(|sprout| sprout.next);
            let is_on = match next {
                Some(next) => next == home.0,
                None => limb.parent == home.0 || Some(limb.parent) == root,
            };
            is_on && !inside.contains(&index)
        };
        let on_it = || {
            (1..)
                .zip(&self.limbs)
                .filter(|(index, limb)| sits(*index, limb))
        };
        if on_it().next().is_none() {
            return Vec::new();
        }
        let place = |body: &Self| {
            let field = body.compile().ok()?;
            let head = field.heads().iter().find(|own| *own.name == *head);
            head.map(|head| head.rest)
        };
        let (Some(there), Some(here)) = (place(before), place(self)) else {
            return Vec::new();
        };
        let long = |body: &Self| {
            body.start_of_bone(home)
                .distance(body.joint(home.0).1.position)
        };
        let bone = long(self) / long(before).max(1e-6);
        let to = |index: usize| {
            let place = before.limbs.get(index - 1)?.joint.position;
            let to = was.carried_place(&now, bone, flow, there.inside(place))?;
            Some((JointId(index), here.outside(to)))
        };
        let moves = |(joint, to): &(JointId, Vec3)| {
            to.distance(self.limbs[joint.0 - 1].joint.position) > 1e-5
        };
        let seats = on_it().flat_map(|(index, _)| {
            // What lies on the skin all along goes with it joint by joint, such as a nose.
            // What stands on it only starts somewhere else, such as a horn.
            let next = |joint: &usize| {
                let mut limbs = (1..).zip(&self.limbs);
                let next = limbs.find(|(_, limb)| limb.parent == *joint && limb.sprout.is_none());
                next.map(|(index, _)| index)
            };
            let joints: Vec<usize> = std::iter::successors(Some(index), next).collect();
            let all: Option<Vec<_>> = joints.iter().map(|joint| to(*joint)).collect();
            let seats = match all {
                Some(all) if all.len() > 1 && all.iter().any(moves) => all,
                _ => to(index).filter(moves).into_iter().collect(),
            };
            seats.into_iter()
        });
        seats.collect()
    }

    /// The eyes on a head as they are once they went along with its skin, which slid as `flow`
    /// says since `before`. Only those that have to move are listed.
    pub fn eyes_on(&self, head: &str, before: &Self, flow: Option<&Flow>) -> Vec<Eye> {
        let Some(flow) = flow.filter(|flow| flow.slides()) else {
            return Vec::new();
        };
        let (Ok(was), Ok(now)) = (before.compile(), self.compile()) else {
            return Vec::new();
        };
        let find = |field: &Field| field.heads().iter().find(|own| *own.name == *head).cloned();
        let (Some(there), Some(here)) = (find(&was), find(&now)) else {
            return Vec::new();
        };
        let eyes = before.eyes.iter().filter(|eye| eye.home == there.home);
        let moved = eyes.filter_map(|eye| {
            let center = was.eyes().iter().find(|own| own.name == eye.name)?.center;
            let q = there.inside(center);
            let around = q.x.abs().atan2(q.y) / std::f32::consts::PI;
            let [along, turned] = flow.to([q.z, around]);
            if (along - q.z).abs().max((turned - around).abs()) < 1e-4 {
                return None;
            }
            let away = q.truncate().length() * here.map.skin(along, turned)
                / there.map.skin(q.z, around).max(1e-4);
            let (sin, cos) = (turned * std::f32::consts::PI).sin_cos();
            let q = Vec3::new(away * sin * q.x.signum(), away * cos, along);
            eye.moved_to(&now, here.posed.outside(q))
        });
        moved.collect()
    }

    /// Pairs of limbs that melt together wherever they meet, by the first part of their
    /// joints' names: `arm` for `arm.0` and `arm.1`. All other flesh that is not
    /// connected only touches. A limb can be fused with itself, too.
    pub fn fuses(&self) -> &[[Arc<str>; 2]] {
        &self.fuses
    }

    /// Fuses two limbs, or lets them come apart again.
    pub fn set_fused(&mut self, a: &str, b: &str, is_fused: bool) {
        self.fuses
            .retain(|[x, y]| !(**x == *a && **y == *b || **x == *b && **y == *a));
        if is_fused {
            self.fuses.push([a.into(), b.into()]);
        }
    }

    pub fn is_fused(&self, a: &str, b: &str) -> bool {
        let is_it = |[x, y]: &[Arc<str>; 2]| **x == *a && **y == *b || **x == *b && **y == *a;
        self.fuses.iter().any(is_it)
    }

    /// Whether any joint has a name that starts with this, as `arm.0` does with `arm`.
    pub fn has_limb(&self, limb: &str) -> bool {
        self.joint_of(limb).is_some()
    }

    fn joint_of(&self, limb: &str) -> Option<&str> {
        let mut names = (0..=self.limbs.len()).map(|index| &**self.joint(index).0);
        names.find(|name| name.split('.').next() == Some(limb))
    }

    /// The same two limbs on the other side of the body. `None` if they are the same ones,
    /// or if one of them has no twin.
    pub fn twin_fuse(&self, [a, b]: [&str; 2]) -> Option<[Arc<str>; 2]> {
        let twin = |limb: &str| -> Option<Arc<str>> {
            match twin_name(limb) {
                Some(twin) => self.has_limb(&twin).then(|| twin.into()),
                None => self.twin(self.joint_of(limb)?).map(|_| limb.into()),
            }
        };
        let [x, y] = [twin(a)?, twin(b)?];
        let is_same = *x == *a && *y == *b || *x == *b && *y == *a;
        (!is_same).then_some([x, y])
    }

    /// The bone that leads to a joint. The root has none.
    pub fn bone(&self, joint: JointId) -> Option<Bone> {
        Some(self.limbs.get(joint.0.checked_sub(1)?)?.bone.clone())
    }

    pub(crate) fn limb_bone_mut(&mut self, joint: JointId) -> &mut Bone {
        &mut self.limbs[joint.0 - 1].bone
    }

    /// The bone that leads to a joint that is not the root.
    pub(crate) fn bone_at(&self, index: usize) -> &Bone {
        &self.limbs[index - 1].bone
    }

    /// The joint that a joint grows from. The root has none.
    pub fn parent_of(&self, joint: JointId) -> Option<JointId> {
        self.parent(joint.0).map(JointId)
    }

    /// Lets limbs that root inside of the flesh melt into it, and hides what connects them
    /// to the bone they sit on. `parts` are the bones, each with how deep in the tree it is
    /// and which joint it ends at.
    fn root_limbs(&self, parts: &mut [(usize, usize, Part)]) {
        let find = |parts: &[(usize, usize, Part)], index: usize| {
            parts.iter().position(|(_, owner, _)| *owner == index)
        };
        for (hip, limb) in (1..).zip(&self.limbs) {
            if limb.sprout.is_none() {
                continue;
            }
            let Some(stub) = find(parts, hip) else {
                continue;
            };
            // The bones before and after the joint it is tied to.
            let is_host = |index: usize| {
                let goes_on = |other: &Limb| other.parent == limb.parent && other.sprout.is_none();
                index == limb.parent || index > 0 && goes_on(&self.limbs[index - 1])
            };
            let is_buried = |parts: &[(usize, usize, Part)], root: Vec3| {
                let mut hosts = parts.iter().filter(|(_, index, _)| is_host(*index));
                hosts.any(|(.., part)| part.rest.distance(root).value < 0.0)
            };
            let root = parts[stub].2.rest.end();
            // Only one, or the others would melt into it once more where they start.
            let first = (1..).zip(&self.limbs).find_map(|(index, next)| {
                let is_first = next.parent == hip && next.sprout.is_none();
                is_first.then(|| find(parts, index)).flatten()
            });
            let Some(first) = first else {
                continue;
            };
            if is_buried(parts, root) {
                parts[stub].2.rooting = Rooting::Hidden;
                parts[first].2.rooting = Rooting::Melts;
            }
        }
    }

    /// Whether a limb ends here. Limbs that sprout from the joint's side do not
    /// count.
    pub fn is_tip(&self, joint: JointId) -> bool {
        self.children(joint.0) == 0
    }

    /// Makes `belly` the middle of a muscle that runs from its parent to
    /// `insertion`.
    ///
    /// The belly keeps its place between the joints on either side when one of
    /// them moves. When a pose brings the ends of the muscle closer, the belly
    /// slides toward its parent, thickens, and rises off the bone. The muscle lies
    /// on the side of the limb that the insertion bends toward.
    ///
    /// `bulge` sets how much it thickens: 0 is not at all, 1 keeps its volume,
    /// more exaggerates.
    ///
    /// A pose cannot turn the belly itself, and stretches both halves of its bone by as much
    /// as the one beyond it.
    ///
    /// # Panics
    ///
    /// If `insertion` is not beyond `belly`.
    pub fn add_muscle(&mut self, belly: JointId, insertion: JointId, bulge: f32) {
        let mut next = insertion.0;
        while next > belly.0 && self.limbs[next - 1].parent != belly.0 {
            next = self.limbs[next - 1].parent;
        }
        assert!(
            belly.0 > 0 && next > belly.0,
            "a muscle must end beyond its belly"
        );
        self.limbs[belly.0 - 1].muscle = Some(Muscle {
            next,
            insertion: insertion.0,
            bulge,
        });
    }

    /// Whether a joint is the belly of a muscle, which goes where the muscle pulls
    /// it and never bends.
    pub fn is_belly(&self, joint: JointId) -> bool {
        joint.0 > 0 && self.limbs[joint.0 - 1].muscle.is_some()
    }

    /// The far end of the bone that a belly lies on. `None` if it is not one.
    pub(crate) fn after_belly(&self, joint: JointId) -> Option<JointId> {
        let muscle = self.limbs.get(joint.0.checked_sub(1)?)?.muscle?;
        Some(JointId(muscle.next))
    }

    pub fn find(&self, name: &str) -> Option<JointId> {
        if *self.root_name == *name {
            return Some(Self::ROOT);
        }
        let index = self.limbs.iter().position(|limb| *limb.name == *name)?;
        Some(JointId(index + 1))
    }

    /// # Panics
    ///
    /// If `joint` belongs to another armature and does not exist here.
    pub fn name(&self, joint: JointId) -> &str {
        self.joint(joint.0).0
    }

    /// Every joint and where it ends up in a pose. Parents come before the joints
    /// grown from them.
    pub fn joints(&self, pose: &Pose) -> Vec<(JointId, Vec3)> {
        (0..)
            .map(JointId)
            .zip(self.flex(&self.frames(pose)).into_iter().map(|(at, _)| at))
            .collect()
    }

    /// Reshapes the body at rest so that `joint` ends up at `to` in the given
    /// pose.
    ///
    /// The bellies of muscles on either side come along partway.
    ///
    /// Bones that change direction carry their sections along by the shortest
    /// turn. A long drag should therefore start over from the same armature each
    /// time, or a joint led around in a circle comes back twisted.
    ///
    /// # Panics
    ///
    /// If `joint` belongs to another armature and does not exist here.
    pub fn move_joint(&mut self, pose: &Pose, joint: JointId, to: Vec3, follow: Follow) {
        let start = self.clone();
        let frames = self.frames(pose);
        let mut goal = to + frames[joint.0].0 - self.flex(&frames)[joint.0].0;
        // A flexed belly does not travel as far as its place at rest does. See
        // where it lands, and correct. Every other joint lands the first time.
        for _ in 0..24 {
            *self = start.clone();
            self.shift_joint(pose, joint, goal, follow);
            if joint.0 == 0 || self.limbs[joint.0 - 1].muscle.is_none() {
                break;
            }
            let missed = to - self.flex(&self.frames(pose))[joint.0].0;
            if missed.length() < 1e-6 {
                break;
            }
            goal += missed;
        }
    }

    fn shift_joint(&mut self, pose: &Pose, joint: JointId, to: Vec3, follow: Follow) {
        let frames = self.frames(pose);
        let (from, turn) = frames[joint.0];
        let to_rest =
            |turn: Quat, index: usize| turn.inverse() * (to - from) / self.stretch_at(index, pose);
        // How far each joint moves at rest, for those that hang off this one.
        let mut shifts: Vec<Option<Vec3>> = vec![None; frames.len()];
        let shift = self.rest_position(pose, joint, to) - self.joint(joint.0).1.position;
        shifts[joint.0] = Some(shift);
        for (index, limb) in (1..).zip(&self.limbs) {
            if let Some(parent) = shifts[limb.parent] {
                shifts[index] = Some(match follow {
                    // Staying put in a pose can take a move at rest.
                    Follow::Nothing if limb.parent == joint.0 => shift - to_rest(turn, index),
                    _ => parent,
                });
            }
        }

        let before: Vec<Vec3> = (0..frames.len())
            .map(|i| self.joint(i).1.position)
            .collect();
        let mut after: Vec<Vec3> = before
            .iter()
            .zip(shifts)
            .map(|(position, shift)| position + shift.unwrap_or(Vec3::ZERO))
            .collect();
        for (index, limb) in (1..).zip(&self.limbs) {
            if let Some(muscle) = limb.muscle
                && index != joint.0
            {
                let ends = |at: &[Vec3]| [at[limb.parent], at[muscle.next]];
                after[index] = carry(before[index], ends(&before), ends(&after));
            }
        }
        // Limbs that sprout from the side of a bone go where it goes.
        let mut rides = vec![false; after.len()];
        for (index, limb) in (1..).zip(&self.limbs) {
            if index == joint.0 || !(limb.sprout.is_some() || rides[limb.parent]) {
                continue;
            }
            let moved = |i: usize| after[i] - before[i];
            let shift = match limb.sprout {
                Some(Sprout {
                    next: Some(next),
                    t,
                }) => moved(limb.parent).lerp(moved(next), t),
                // The rest of a limb on a joint that moves alone has stayed put.
                Some(_) if limb.parent == joint.0 && follow == Follow::Nothing => {
                    after[index] = before[index] + moved(limb.parent);
                    continue;
                }
                _ => moved(limb.parent),
            };
            after[index] = before[index] + shift;
            rides[index] = true;
        }
        self.root.position = after[0];
        for (index, limb) in (1..).zip(&mut self.limbs) {
            limb.joint.position = after[index];
            let old = before[index] - before[limb.parent];
            let new = after[index] - after[limb.parent];
            if old != new
                && let (Some(old), Some(new)) = (old.try_normalize(), new.try_normalize())
            {
                let front = square_front(limb.bone.front, old);
                limb.bone.front = Quat::from_rotation_arc(old, new) * front;
            }
        }
    }

    /// Where `joint` has to be at rest to end up at `to` in the given pose.
    ///
    /// # Panics
    ///
    /// If `joint` belongs to another armature and does not exist here.
    pub fn rest_position(&self, pose: &Pose, joint: JointId, to: Vec3) -> Vec3 {
        let frames = self.frames(pose);
        let turn = self.parent(joint.0).map_or(Quat::IDENTITY, |i| frames[i].1);
        let turn = turn * self.wrung_under(joint.0, &self.wrings_under(pose));
        let stretch = if joint.0 == 0 {
            1.0
        } else {
            self.stretch_at(joint.0, pose)
        };
        let shift = turn.inverse() * (to - frames[joint.0].0) / stretch;
        self.joint(joint.0).1.position + shift
    }

    /// Where a joint that grows from `joint` has to be at rest to be at `to` in the
    /// given pose.
    ///
    /// # Panics
    ///
    /// If `joint` belongs to another armature and does not exist here.
    pub fn rest_beyond(&self, pose: &Pose, joint: JointId, to: Vec3) -> Vec3 {
        let (from, turn) = self.frames(pose)[joint.0];
        self.joint(joint.0).1.position + turn.inverse() * (to - from)
    }

    pub(crate) fn parent(&self, index: usize) -> Option<usize> {
        Some(self.limbs[index.checked_sub(1)?].parent)
    }

    /// How many bones grow from a joint. Limbs that sprout from the side of the body
    /// do not make it a fork.
    pub(crate) fn joints_count(&self) -> usize {
        self.limbs.len() + 1
    }

    pub(crate) fn children(&self, index: usize) -> usize {
        self.limbs
            .iter()
            .filter(|limb| limb.parent == index && limb.sprout.is_none())
            .count()
    }

    /// Where each joint ends up, and how everything beyond it is turned.
    pub(crate) fn frames(&self, pose: &Pose) -> Vec<(Vec3, Quat)> {
        if !pose.expressions.is_empty() {
            return self.frames(&self.expressed(pose));
        }
        // A parent always comes before the joints grown from it.
        let mut frames = vec![(self.root.position + pose.shift, pose.at(0).0)];
        let wrings = self.wrings_under(pose);
        for (index, limb) in (1..).zip(&self.limbs) {
            let bend = pose.at(index).0;
            let stretch = self.stretch_at(index, pose);
            let (_, parent) = self.joint(limb.parent);
            let (from, turn) = frames[limb.parent];
            // A limb on the side of a bone goes around with the flesh there.
            let turn = turn * self.wrung_under(index, &wrings);
            let along = self.posed_anchor(index, pose) - parent.position;
            let bone = limb.joint.position - self.anchor(index);
            let bend = self.held_in(pose, index, bend);
            let (along, bone, tilt) = match self.glided(index, pose) {
                Some(glided) => (along + glided.along, glided.bone, glided.tilt),
                None => (along, bone, Quat::IDENTITY),
            };
            frames.push((from + turn * (along + bone * stretch), turn * tilt * bend));
        }
        frames
    }

    /// How a shaped bone goes over into the bones before and after it that share its
    /// contour. Straight at the ends of the limb.
    pub(crate) fn miter(&self, index: usize) -> Miter {
        let own = &self.limbs[index - 1];
        let Some(shaped) = &own.bone.shaped else {
            return Miter::default();
        };
        let way = |index: usize| self.bone_way(index);
        let axis = way(index);
        let shares = |other: usize| {
            let other = self.limbs[other - 1].bone.shaped.as_ref();
            other.filter(|other| Arc::ptr_eq(&other.contour, &shaped.contour))
        };
        let before = Some(own.parent).filter(|before| {
            let is_joint = own.sprout.is_none() && *before > 0;
            is_joint && shares(*before).is_some_and(|other| other.span[1] == shaped.span[0])
        });
        let after = (index + 1..=self.limbs.len()).find(|after| {
            let limb = &self.limbs[after - 1];
            let is_joint = limb.parent == index && limb.sprout.is_none();
            is_joint && shares(*after).is_some_and(|other| other.span[0] == shaped.span[1])
        });
        // Halfway between the two bones, wherever they point.
        let next = [before, after];
        let ways = [0, 1].map(|end| self.leaving(index, end, next[end]));
        let length = |index: usize| self.joint(index).1.position.distance(self.anchor(index));
        let pace = |next: usize| length(index) / length(next).max(1e-6);
        let paces = [before, after].map(|next| next.map_or(1.0, pace));
        let radii = [own.parent, index].map(|joint| self.joint(joint).1.radius);
        let wide = shaped.contour.most_in(shaped.span) * radii[0].max(radii[1]);
        Miter::new(axis, ways, own.bone.front)
            .eased(wide / length(index).max(1e-6))
            .paced(paces)
    }

    /// How thick the stub is that connects a limb to the body, relative to the start of the
    /// limb. It stays inside one with a shape.
    fn stub(&self, index: usize) -> f32 {
        let is_stub = self.limbs[index - 1].sprout.is_some();
        let first = self.limbs.iter().find(|limb| limb.parent == index);
        let shape = first.and_then(|limb| limb.bone.shaped.as_ref());
        shape
            .filter(|_| is_stub)
            .map_or(1.0, |shape| shape.contour.thinnest_start().min(1.0))
    }

    /// Like [`anchor`](Self::anchor), with the bone it is on stretched but not
    /// turned.
    fn posed_anchor(&self, index: usize, pose: &Pose) -> Vec3 {
        let limb = &self.limbs[index - 1];
        let stretch = limb
            .sprout
            .and_then(|sprout| sprout.next)
            .map_or(1.0, |next| self.stretch_at(next, pose));
        let parent = self.joint(limb.parent).1.position;
        parent + (self.anchor(index) - parent) * stretch
    }

    /// Where the bone of a limb that sprouts from the body starts in a pose.
    pub(crate) fn posed_start(
        &self,
        index: usize,
        pose: &Pose,
        frames: &[(Vec3, Quat)],
        wrings: &[[f32; 2]],
    ) -> Vec3 {
        let parent = self.limbs[index - 1].parent;
        let (joint, turn) = frames[parent];
        let turn = turn * self.wrung_under(index, wrings);
        let glided = self.glided(index, pose);
        let along = glided.map_or(Vec3::ZERO, |glided| glided.along);
        joint + turn * (self.posed_anchor(index, pose) + along - self.joint(parent).1.position)
    }

    /// Where each joint ends up once the muscles have pulled, and how much thicker
    /// that makes each muscle.
    ///
    /// A muscle that pulls on a joint beyond its bone goes by how far that is. One that
    /// ends at its bone still has tendons that cross the joint there, so it gives way as
    /// that bends away from it.
    pub(crate) fn flex(&self, frames: &[(Vec3, Quat)]) -> Vec<(Vec3, f32)> {
        let mut flexed: Vec<_> = frames.iter().map(|(at, _)| (*at, 1.0)).collect();
        for (index, limb) in (1..).zip(&self.limbs) {
            let Some(muscle) = limb.muscle else {
                continue;
            };
            let at_rest = |i| self.joint(i).1.position;
            let rest = at_rest(muscle.insertion).distance(at_rest(limb.parent));
            let (origin, turn) = frames[limb.parent];
            let [belly, next, insertion] =
                [index, muscle.next, muscle.insertion].map(|i| frames[i].0);
            let bone = next - origin;
            if bone.length_squared() == 0.0 || rest == 0.0 {
                continue;
            }
            let mut length = insertion.distance(origin) / rest;
            if muscle.insertion == muscle.next {
                let (bend, _) = self.wound(index, muscle, frames);
                length += LEVER * self.joint(muscle.next).1.radius * bend / rest;
            }
            let length = length.clamp(0.5, 2.0);
            let tone = self.joint(muscle.next).1.tone;
            let swell = fuller(length, muscle.bulge * bunching(tone));
            let t = (belly - origin).dot(bone) / bone.length_squared();
            let slide = (t * shortened(length)).min(t.max(0.9)) - t;
            let lift = turn * self.muscle_side(index, muscle) * limb.joint.radius;
            flexed[index] = (
                belly + bone * slide + lift * MUSCLE_RISE * (swell - 1.0),
                swell,
            );
        }
        flexed
    }

    /// How fast the flesh of a level bone thickens where it starts and ends, so that it goes
    /// on from one bone into the next without a step or a ring.
    fn flow(&self, index: usize) -> [f32; 2] {
        let taper = |i: usize| {
            let (_, joint) = self.joint(i);
            let limb = &self.limbs[i - 1];
            let start = match limb.sprout {
                Some(_) => joint.radius,
                None => self.joint(limb.parent).1.radius,
            };
            let bone = joint.position - self.anchor(i);
            let length = bone.length().max(1e-6);
            ((joint.radius - start) / length, bone / length)
        };
        // Level on top of a bulge, and never steeper than either side is.
        let through = |(a, into): (f32, Vec3), (b, out): (f32, Vec3)| {
            let is_even = a * b > 0.0 && into.dot(out) > 0.5;
            let slope = if is_even { 2.0 * a * b / (a + b) } else { 0.0 };
            slope.clamp(-0.5, 0.5)
        };
        let own = taper(index);
        let before = self.runs_on_from(index).map(|before| {
            let (slope, way) = taper(before);
            // Two bones that leave the root point away from each other.
            match self.grown_from(index) == self.grown_from(before) {
                true => (-slope, -way),
                false => (slope, way),
            }
        });
        [
            before.map_or(0.0, |before| through(before, own)),
            self.level_after(index, index)
                .map_or(0.0, |after| through(own, taper(after))),
        ]
    }

    /// The only level bone that starts at a joint, besides `not`.
    fn level_after(&self, joint: usize, not: usize) -> Option<usize> {
        let limbs = (1..).zip(&self.limbs).filter(|(i, limb)| {
            let is_next = limb.sprout.is_none() && limb.bone.is_level;
            *i != not && is_next && self.grown_from(*i) == joint
        });
        let mut limbs = limbs.map(|(i, _)| i);
        // Where it forks there is no telling which one it goes on into.
        limbs.next().filter(|_| limbs.next().is_none())
    }

    /// The joint that a bone starts at. If its limb goes on from the end of another one that
    /// is just as thick, that is the joint there.
    fn grown_from(&self, index: usize) -> usize {
        let mut start = self.limbs[index - 1].parent;
        while self.goes_on(start) {
            start = self.limbs[start - 1].parent;
        }
        start
    }

    /// Whether a limb that sprouts at this joint goes on from where another one ends, with
    /// level flesh that is just as thick.
    fn goes_on(&self, index: usize) -> bool {
        let Some(Sprout { next: None, .. }) = self.sprout_at(index) else {
            return false;
        };
        let (_, joint) = self.joint(index);
        let (_, host) = self.joint(self.limbs[index - 1].parent);
        let is_level = |limb: &Limb| limb.sprout.is_none() && limb.bone.is_level;
        joint.position.distance(host.position) < 1e-5
            && (joint.radius - host.radius).abs() < 0.1 * host.radius
            && self
                .limbs
                .iter()
                .any(|limb| limb.parent == index && is_level(limb))
    }

    /// The level bone that a level bone goes on from as one piece of flesh. From the root,
    /// that is the other one of two.
    fn runs_on_from(&self, index: usize) -> Option<usize> {
        let limb = &self.limbs[index - 1];
        if limb.sprout.is_some() || !limb.bone.is_level {
            return None;
        }
        let before = self.grown_from(index);
        if before == 0 {
            return self.level_after(0, index);
        }
        let is_whole = self.limbs[before - 1].bone.is_level;
        (is_whole && self.level_after(before, index).is_none()).then_some(before)
    }

    /// How much room each bone has for flesh to swell or sink between its joints. See
    /// [`Fat::room`].
    fn rooms(&self) -> Vec<f32> {
        let mut rooms = vec![0.0; self.limbs.len() + 1];
        for (index, limb) in (1..).zip(&self.limbs) {
            // The place a limb sprouts from is only a ball of flesh.
            if limb.sprout.is_none() && !self.is_solid(JointId(index)) {
                let (_, parent) = self.joint(limb.parent);
                let length = parent.position.distance(limb.joint.position);
                rooms[index] = Fat::room(length, [parent.radius, limb.joint.radius]);
            }
        }
        // A belly divides a bone that has plenty.
        for (index, limb) in (1..).zip(&self.limbs) {
            if let Some(muscle) = limb.muscle {
                rooms[index] = 1.0;
                rooms[muscle.next] = 1.0;
            }
        }
        rooms
    }

    /// The same bones with joints that are as thick as the fat makes them. The belly of
    /// a muscle gets the thickness of the muscle.
    fn fattened(&self, rooms: &[f32]) -> Self {
        let mut widest = rooms.to_vec();
        for (index, limb) in (1..).zip(&self.limbs) {
            widest[limb.parent] = widest[limb.parent].max(rooms[index]);
        }
        let mut fattened = self.clone();
        let change = |joint: &mut Joint, by: f32| {
            joint.radius *= by;
            // In proportion, or the steps of a curve start to show.
            joint.softness *= by;
        };
        change(&mut fattened.root, self.fat_at(0).joint(widest[0]));
        for (index, limb) in (1..).zip(&mut fattened.limbs) {
            let fat = self.fat_at(index);
            let by = match limb.muscle {
                Some(_) => fat.muscle(),
                None => fat.joint(widest[index]),
            };
            change(&mut limb.joint, by);
        }
        fattened
    }

    /// Radii and slopes of the bones that a muscle covers, by joint.
    fn cores(&self) -> Vec<Option<([f32; 2], [f32; 2])>> {
        let mut cores = vec![None; self.limbs.len() + 1];
        for (index, limb) in (1..).zip(&self.limbs) {
            let Some(muscle) = limb.muscle else {
                continue;
            };
            let [from, at, to] = [limb.parent, index, muscle.next].map(|i| self.joint(i).1);
            // The muscle has grown or shrunk already, and the core goes its own way.
            let fat = self.fat_at(index);
            let thin = at.radius / fat.muscle() * CORE * fat.core();
            let slope =
                |a: f32, b: f32, length: f32| if length > 0.0 { (b - a) / length } else { 0.0 };
            let before = slope(from.radius, thin, from.position.distance(at.position));
            let after = slope(thin, to.radius, at.position.distance(to.position));
            // Level at the far ends, to meet the round caps. Level too where the core
            // is thinnest or thickest. Otherwise the harmonic mean, which never
            // overshoots.
            let middle = if before * after > 0.0 {
                2.0 * before * after / (before + after)
            } else {
                0.0
            };
            cores[index] = Some(([from.radius, thin], [0.0, middle]));
            cores[muscle.next] = Some(([thin, to.radius], [middle, 0.0]));
        }
        cores
    }

    /// Which side of the limb a muscle lies on, at rest: the one its insertion
    /// bends toward, or the front of a straight limb.
    fn muscle_side(&self, belly: usize, muscle: Muscle) -> Vec3 {
        let limb = &self.limbs[belly - 1];
        let at = |i| self.joint(i).1.position;
        let origin = at(limb.parent);
        let axis = (at(muscle.next) - origin).normalize_or(Vec3::Y);
        let front = square_front(limb.bone.front, axis);
        let lever = at(muscle.insertion) - at(muscle.next);
        let side = lever.normalize_or_zero().reject_from_normalized(axis);
        // Ease over to the front, so nothing jumps as a limb is pulled straight.
        (side + front * (0.2 - side.length()).max(0.0)).normalize_or(front)
    }

    /// How far the joint that a muscled bone ends at bends away from the muscle, and how
    /// far it turns about the bone, which winds the muscle around it.
    fn wound(&self, belly: usize, muscle: Muscle, frames: &[(Vec3, Quat)]) -> (f32, f32) {
        let from = self.limbs[belly - 1].parent;
        let at = |i| self.joint(i).1.position;
        let axis = (at(muscle.next) - at(from)).normalize_or(Vec3::Y);
        let turn = (frames[from].1.inverse() * frames[muscle.next].1).normalize();
        let twist = twist_about(turn, axis);
        let beyond = turn * axis;
        let toward = beyond.dot(self.muscle_side(belly, muscle));
        let bend = -toward.atan2(beyond.dot(axis).max(0.0));
        (bend, twist)
    }

    /// The flesh of a muscle and of the one behind it that works against it, each
    /// from its origin to its belly and on to its far end. They taper into tendons.
    fn muscle_shapes(
        &self,
        belly: usize,
        muscle: Muscle,
        frames: &[(Vec3, Quat)],
        (at, swell): (Vec3, f32),
    ) -> [TaperedCapsule; 4] {
        let limb = &self.limbs[belly - 1];
        let (_, turn) = frames[limb.parent];
        let front = turn * self.muscle_side(belly, muscle);
        let (origin, end) = (frames[limb.parent].0, frames[muscle.next].0);
        let axis = (end - origin).normalize_or(Vec3::Y);
        let long = origin.distance(end).max(1e-6);
        let (_, twist) = self.wound(belly, muscle, frames);
        // Wound up, it has further to go.
        let pull = LEVER * limb.joint.radius * twist / long;
        let taut = pull
            .hypot(1.0)
            .powf(-0.5 * bunching(self.joint(muscle.next).1.tone));
        let lobe = |side: Vec3, middle: Vec3, radius: f32| {
            let radius = radius * taut;
            let tendon = |joint: usize| {
                let radius = self.joint(joint).1.radius;
                (frames[joint].0 + side * radius * 0.45, radius * 0.4)
            };
            let (from, from_radius) = tendon(limb.parent);
            let (to, to_radius) = tendon(muscle.next);
            // It turns evenly along the whole bone.
            let wind = |p: Vec3| {
                let turn = twist * ((p - origin).dot(axis) / long).clamp(0.0, 1.0);
                origin + Quat::from_axis_angle(axis, turn) * (p - origin)
            };
            let out = |p: Vec3| (p - origin).reject_from_normalized(axis);
            let line = [from, middle, to].map(wind);
            // Both halves go the same way at the belly, or there would be a crease.
            let level = axis + axis.cross(out(line[1])) * (twist / long);
            let half = |a: usize, radii| {
                let (from, to) = (line[a], line[a + 1]);
                let straight = (to - from).normalize_or(axis);
                let ends = [a, a + 1].map(|i| {
                    let way = if i == 1 {
                        level
                    } else {
                        // It goes on with the same curve.
                        2.0 * straight - level
                    };
                    ((line[i], out(line[i]).normalize_or(side)), way)
                });
                let bow = bow(ends, side);
                TaperedCapsule::bowed(
                    from,
                    to,
                    radii,
                    [0.0; 2],
                    side,
                    [CrossSection::ROUND; 2],
                    bow,
                )
            };
            [half(0, [from_radius, radius]), half(1, [radius, to_radius])]
        };
        let r = limb.joint.radius;
        let [size, depth] = FRONT;
        let [a, b] = lobe(front, at + front * r * depth, r * size * swell);
        // The one behind stays on the bone, and is long when the other is short.
        let [size, depth] = BACK;
        let [c, d] = lobe(
            -front,
            frames[belly].0 - front * r * depth,
            r * size / swell.sqrt(),
        );
        [a, b, c, d]
    }

    pub(crate) fn joint(&self, index: usize) -> (&Arc<str>, &Joint) {
        match index {
            0 => (&self.root_name, &self.root),
            i => (&self.limbs[i - 1].name, &self.limbs[i - 1].joint),
        }
    }

    fn check(&self, pose: &Pose) -> Result<(), ArmatureError> {
        let mut names = HashSet::new();
        for index in 0..=self.limbs.len() {
            let (name, joint) = self.joint(index);
            let fail = |problem| {
                Err(ArmatureError {
                    joint: name.to_string(),
                    problem,
                })
            };
            if !names.insert(name) {
                return fail("name is used twice");
            }
            if !joint.position.is_finite() {
                return fail("position must be finite");
            }
            if !(joint.radius.is_finite() && joint.radius > 0.0) {
                return fail("radius must be positive");
            }
            if !(joint.softness.is_finite() && joint.softness >= 0.0) {
                return fail("softness must be zero or more");
            }
            if !(0.0..=1.0).contains(&joint.tone) {
                return fail("tone must be within 0 to 1");
            }
            if !(0.0..=1.0).contains(&joint.loose) {
                return fail("loose must be within 0 to 1");
            }
            if !(0.0..=1.0).contains(&joint.crease) {
                return fail("crease must be within 0 to 1");
            }
            if !(0.0..=1.0).contains(&joint.wring) {
                return fail("wring must be within 0 to 1");
            }
            if !joint.fat.is_finite() {
                return fail("fat must be finite");
            }
            if !(joint.glide.is_finite() && joint.glide >= 0.0) {
                return fail("glide must be zero or more");
            }
            if joint.turning != joint.turning.tidy() {
                return fail("turning must have its limits around rest");
            }
            let (rotation, stretch) = pose.at(index);
            if !(rotation.is_finite() && rotation.is_normalized()) {
                return fail("pose rotation must have unit length");
            }
            if !(stretch.is_finite() && stretch > 0.0) {
                return fail("pose stretch must be positive");
            }
            if index > 0 {
                let bone = &self.limbs[index - 1].bone;
                if !bone.front.is_finite() {
                    return fail("bone front must be finite");
                }
                if !bone.sections.iter().all(CrossSection::is_valid) {
                    return fail("aspect must be positive, pinch and flatten within 0 to 1");
                }
                if !(0.0..=1.0).contains(&bone.solid) {
                    return fail("solid must be within 0 to 1");
                }
                if let Some(problem) = bone.form.problem() {
                    return fail(problem);
                }
                if !(bone.elasticity.is_finite() && bone.elasticity >= 0.0) {
                    return fail("elasticity must be zero or more");
                }
            }
            if index > 0
                && let Some(muscle) = self.limbs[index - 1].muscle
            {
                if !(muscle.bulge.is_finite() && muscle.bulge >= 0.0) {
                    return fail("bulge must be zero or more");
                }
                if pose.at(index).0 != Quat::IDENTITY {
                    return fail("a pose cannot turn a muscle's belly");
                }
            }
        }
        for strap in &self.straps {
            let problem = if names.insert(&strap.name) {
                strap.problem()
            } else {
                Some("name is used twice")
            };
            if let Some(problem) = problem {
                return Err(ArmatureError {
                    joint: strap.name.to_string(),
                    problem,
                });
            }
        }
        for web in &self.webs {
            let problem = if names.insert(&web.name) {
                web.problem()
            } else {
                Some("name is used twice")
            };
            if let Some(problem) = problem {
                return Err(ArmatureError {
                    joint: web.name.to_string(),
                    problem,
                });
            }
        }
        for sac in &self.sacs {
            let problem = if names.insert(&sac.name) {
                sac.problem()
            } else {
                Some("name is used twice")
            };
            if let Some(problem) = problem {
                return Err(ArmatureError {
                    joint: sac.name.to_string(),
                    problem,
                });
            }
        }
        for tug in &self.tugs {
            let problem = if names.insert(&tug.name) {
                tug.problem()
            } else {
                Some("name is used twice")
            };
            if let Some(problem) = problem {
                return Err(ArmatureError {
                    joint: tug.name.to_string(),
                    problem,
                });
            }
        }
        for head in &self.heads {
            let problem = if names.insert(&head.name) {
                head.problem()
            } else {
                Some("name is used twice")
            };
            if let Some(problem) = problem {
                return Err(ArmatureError {
                    joint: head.name.to_string(),
                    problem,
                });
            }
        }
        for eye in &self.eyes {
            let problem = if names.insert(&eye.name) {
                eye.problem()
            } else {
                Some("name is used twice")
            };
            if let Some(problem) = problem {
                return Err(ArmatureError {
                    joint: eye.name.to_string(),
                    problem,
                });
            }
        }
        for hide in &self.hides {
            let problem = if names.insert(&hide.name) {
                hide.problem()
            } else {
                Some("name is used twice")
            };
            if let Some(problem) = problem {
                return Err(ArmatureError {
                    joint: hide.name.to_string(),
                    problem,
                });
            }
        }
        for plate in &self.plates {
            let problem = if names.insert(&plate.name) {
                plate.problem()
            } else {
                Some("name is used twice")
            };
            if let Some(problem) = problem {
                return Err(ArmatureError {
                    joint: plate.name.to_string(),
                    problem,
                });
            }
        }
        Ok(())
    }

    /// The muscles that are strung between two places on the body.
    pub fn straps(&self) -> &[Strap] {
        &self.straps
    }

    pub fn add_strap(&mut self, strap: Strap) {
        self.straps.push(strap);
    }

    pub fn strap_mut(&mut self, name: &str) -> Option<&mut Strap> {
        self.straps.iter_mut().find(|strap| &*strap.name == name)
    }

    /// Takes a strap off. Returns false if there is none by that name.
    pub fn remove_strap(&mut self, name: &str) -> bool {
        let before = self.straps.len();
        self.straps.retain(|strap| &*strap.name != name);
        self.straps.len() < before
    }

    /// What repeats all over the skin. See [`Pelt::lay`](crate::Pelt::lay).
    pub fn hides(&self) -> &[Hide] {
        &self.hides
    }

    pub fn add_hide(&mut self, hide: Hide) {
        self.hides.push(hide);
    }

    pub fn hide_mut(&mut self, name: &str) -> Option<&mut Hide> {
        self.hides.iter_mut().find(|hide| &*hide.name == name)
    }

    /// Takes off a hide. Returns false if there is none by that name.
    pub fn remove_hide(&mut self, name: &str) -> bool {
        let before = self.hides.len();
        self.hides.retain(|hide| &*hide.name != name);
        self.hides.len() < before
    }

    pub fn eyes(&self) -> &[Eye] {
        &self.eyes
    }

    pub fn add_eye(&mut self, eye: Eye) {
        self.eyes.push(eye);
    }

    pub fn eye_mut(&mut self, name: &str) -> Option<&mut Eye> {
        self.eyes.iter_mut().find(|eye| &*eye.name == name)
    }

    /// Takes out an eye. Returns false if there is none by that name.
    pub fn remove_eye(&mut self, name: &str) -> bool {
        let before = self.eyes.len();
        self.eyes.retain(|eye| &*eye.name != name);
        self.eyes.len() < before
    }

    /// The heads, each on the bone that it covers.
    pub fn heads(&self) -> &[Head] {
        &self.heads
    }

    pub fn add_head(&mut self, head: Head) {
        self.heads.push(head);
    }

    pub fn head_mut(&mut self, name: &str) -> Option<&mut Head> {
        self.heads.iter_mut().find(|head| &*head.name == name)
    }

    /// Takes a head off its bone. Returns false if there is none by that name.
    pub fn remove_head(&mut self, name: &str) -> bool {
        let before = self.heads.len();
        self.heads.retain(|head| &*head.name != name);
        self.heads.len() < before
    }

    /// The thin skin between limbs.
    pub fn webs(&self) -> &[Web] {
        &self.webs
    }

    pub fn add_web(&mut self, web: Web) {
        self.webs.push(web);
    }

    pub fn web_mut(&mut self, name: &str) -> Option<&mut Web> {
        self.webs.iter_mut().find(|web| &*web.name == name)
    }

    /// Takes a web off. Returns false if there is none by that name.
    pub fn remove_web(&mut self, name: &str) -> bool {
        let before = self.webs.len();
        self.webs.retain(|web| &*web.name != name);
        self.webs.len() < before
    }

    /// The bones from one spot to another, and which piece of each the way takes.
    pub(crate) fn way(&self, from: &Root, to: &Root) -> Option<Vec<(usize, [f32; 2])>> {
        let (a, b) = (self.find(&from.home)?.0, self.find(&to.home)?.0);
        let line = |from: usize| {
            let line = std::iter::successors(Some(from), |joint| self.parent(*joint));
            line.collect::<Vec<_>>()
        };
        let (up, down) = (line(a), line(b));
        let mut way: Vec<(usize, [f32; 2])> = Vec::new();
        if a == b {
            way.push((a, [from.along, to.along]));
        } else if down.contains(&a) {
            way.push((a, [from.along, 1.0]));
            let after = down.iter().rev().filter(|bone| !up.contains(bone));
            way.extend(after.map(|bone| (*bone, [0.0, 1.0])));
        } else {
            let before = up.iter().filter(|bone| !down.contains(bone));
            way.extend(before.map(|bone| (*bone, [1.0, 0.0])));
            way[0].1[0] = from.along;
            let after = down.iter().rev().filter(|bone| !up.contains(bone));
            way.extend(after.map(|bone| (*bone, [0.0, 1.0])));
            if up.contains(&b) {
                way.push((b, [1.0, 0.0]));
            }
        }
        way.last_mut()?.1[1] = to.along;
        Some(way)
    }

    /// The bones from one place to another, by the joints they lead to, and which piece of
    /// each the way takes. It goes backward where that is from 1 to 0.
    pub fn way_between(&self, from: &Root, to: &Root) -> Option<Vec<(Arc<str>, [f32; 2])>> {
        let way = self.way(from, to)?.into_iter();
        Some(
            way.map(|(bone, piece)| (self.joint(bone).0.clone(), piece))
                .collect(),
        )
    }

    /// The pieces of a web, or nothing if a bone it hangs on is gone.
    fn lay_web(&self, web: &Web, parts: &[Part], frames: &[(Vec3, Quat)]) -> Vec<WebPanel> {
        let part_of = |bone: usize| {
            let name = self.joint(bone).0;
            parts.iter().position(|part| part.name == *name)
        };
        let mut thick = (0.0, 0.0);
        let mut side = |spots: &[Root]| {
            if !Web::follows(spots) {
                let mut stops: Vec<Stop> = Vec::new();
                for spot in spots {
                    let index = parts.iter().position(|part| part.name == spot.home);
                    if index.is_none() && self.find(&spot.home) != Some(Self::ROOT) {
                        return None;
                    }
                    let seats = match index {
                        Some(index) => {
                            let part = &parts[index];
                            [&part.rest, &part.posed].map(|bone| Seat::on(bone, spot.along))
                        }
                        // The root is a ball of its own only until something grows from it.
                        None => {
                            let (at, turn) = frames[0];
                            let rest = Seat {
                                at: self.root.position,
                                turn: Quat::IDENTITY,
                            };
                            [rest, Seat { at, turn }]
                        }
                    };
                    let index = index.unwrap_or(0);
                    let [r0, r1] = parts[index].rest.radii();
                    thick.0 += r0 + (r1 - r0) * spot.along;
                    thick.1 += 1.0;
                    let before = stops.last().map_or(index, |last| last.bones[0]);
                    let [rest, posed] = seats.map(|seat| seat.outside(spot.offset));
                    stops.push(Stop {
                        rest,
                        posed,
                        bones: [index, before],
                    });
                }
                return Some(stops);
            }
            let way = self.way(&spots[0], &spots[1])?;
            // What it comes out of: the bone that a limb sprouts from, or grows on.
            let first = way[0].0;
            let hip = match self.sprout_at(first) {
                Some(_) => first,
                None => self.parent(first)?,
            };
            let host = match self.sprout_at(hip) {
                Some(sprout) => sprout.next.or(self.parent(hip))?,
                None => hip,
            };
            let mut before = part_of(host).or(part_of(first));
            let mut stops: Vec<Stop> = Vec::new();
            for (bone, [from, to]) in way {
                // The root has no flesh of its own once something grows from it.
                let Some(index) = part_of(bone) else {
                    continue;
                };
                let part = &parts[index];
                let [r0, r1] = part.rest.radii();
                thick.0 += 0.5 * (r0 + r1);
                thick.1 += 1.0;
                let bones = [index, before.unwrap_or(index)];
                let stop = |t: f32| Stop {
                    rest: part.rest.start().lerp(part.rest.end(), t),
                    posed: part.posed.start().lerp(part.posed.end(), t),
                    bones,
                };
                for stop in [stop(from), stop(to)] {
                    let is_new = |last: &Stop| last.rest.distance(stop.rest) > 1e-5;
                    if stops.last().is_none_or(is_new) {
                        stops.push(stop);
                    }
                }
                // A side can start at the very end of a bone.
                if (to - from).abs() * part.rest.length() > 1e-5 {
                    before = Some(index);
                }
            }
            (stops.len() > 1).then_some(stops)
        };
        let (Some(a), Some(b)) = (side(&web.sides[0]), side(&web.sides[1])) else {
            return Vec::new();
        };
        web.panels([&a, &b], thick.0 / thick.1)
    }

    /// The plates and rods in the body.
    pub fn plates(&self) -> &[Plate] {
        &self.plates
    }

    pub fn add_plate(&mut self, plate: Plate) {
        self.plates.push(plate);
    }

    pub fn plate_mut(&mut self, name: &str) -> Option<&mut Plate> {
        self.plates.iter_mut().find(|plate| &*plate.name == name)
    }

    /// The same creature with no strings on its plates, which go only where bones take them.
    pub fn without_strings(&self) -> Self {
        Self {
            ties: Vec::new(),
            beats: Vec::new(),
            ..self.clone()
        }
    }

    /// Takes a plate out, with its strings. Returns false if there is none by that name.
    pub fn remove_plate(&mut self, name: &str) -> bool {
        let before = self.plates.len();
        self.plates.retain(|plate| &*plate.name != name);
        self.prune_ties();
        self.plates.len() < before
    }

    /// Turns the armature into a distance field, at rest.
    pub fn compile(&self) -> Result<Field, ArmatureError> {
        self.compile_posed(&Pose::default())
    }

    /// Turns the armature into a distance field in the given pose.
    ///
    /// Bones blend from the root outward, whatever order they were grown in, so
    /// a palm is whole before crisp fingers join it. The order never depends on
    /// the pose.
    pub fn compile_posed(&self, pose: &Pose) -> Result<Field, ArmatureError> {
        self.compile_swaying(pose, &Sway::default())
    }

    /// The same, with what is loose in the middle of a swing.
    pub fn compile_swaying(&self, pose: &Pose, sway: &Sway) -> Result<Field, ArmatureError> {
        self.check(pose)?;
        let pose = &sway.pose(self, pose);
        let BodyInPose {
            mut field,
            seats,
            places,
        } = self.body(pose)?;
        let shifts = self.shifts(pose, &places);
        let plates = self.plates.iter().zip(&seats).zip(shifts);
        let plates = plates.filter_map(|((plate, seat), shift)| {
            let seat = seat.as_ref()?;
            let PlateSeat { near, ends, .. } = seat;
            let near: Vec<&Part> = near.iter().map(|i| &field.parts()[*i]).collect();
            let swing = sway.of(&plate.name);
            let shifts = [shift, swing];
            let flesh = seat.alone.as_deref().unwrap_or(&field);
            Some(plate.placed(
                seat.bedded,
                flesh,
                &near,
                *ends,
                seat.bed,
                seat.cover,
                shifts,
            ))
        });
        let mut plates: Vec<_> = plates.collect();
        plates.extend(self.solid_limbs(&self.frames(pose)));
        if !plates.is_empty() {
            field.set_plates(plates);
        }
        Ok(field)
    }

    /// The flesh in a pose, before plates go in, and where they go.
    pub(crate) fn body(&self, pose: &Pose) -> Result<BodyInPose, ArmatureError> {
        self.check(pose)?;
        if !pose.shift.is_finite() {
            return Err(ArmatureError {
                joint: self.root_name.to_string(),
                problem: "pose shift must be finite",
            });
        }
        let faces = pose;
        let pose = &self.expressed(pose);
        let frames = self.frames(pose);
        let wrings = self.wrings(pose);
        let rooms = self.rooms();
        // Joints and muscles go by the body as it was shaped. Only the flesh on them
        // gets thinner or thicker.
        let fleshed = self.fattened(&rooms);
        let cores = fleshed.cores();
        let mut parts = Vec::with_capacity(self.limbs.len() + 1);
        // Bones that leave the root cover it. Limbs that sprout from it do not.
        if self.is_ball() {
            let ball = TaperedCapsule::sphere(self.root.position, fleshed.root.radius);
            let part = Part {
                name: self.root_name.clone(),
                posed: ball.carried(self.root.position, frames[0].1, frames[0].0),
                rest: ball,
                softness: 0.0,
                detail: None,
                is_muscle: false,
                continues: false,
                is_secondary: false,
                rooting: Rooting::GoesOn,
            };
            parts.push((0, 0, part));
        }
        for (index, limb) in (1..).zip(&self.limbs) {
            // Where a limb only goes on, its stub would show as a ring.
            if self.is_solid(JointId(index)) || self.goes_on(index) {
                continue;
            }
            let stretch = self.stretch_at(index, pose);
            let (_, parent) = fleshed.joint(limb.parent);
            let end = fleshed.joint(index).1;
            let (joint, turn) = frames[limb.parent];
            let turn = turn * self.wrung_under(index, &wrings);
            let (to, _) = frames[index];
            let start = self.anchor(index);
            let posed_start = self.posed_anchor(index, pose);
            let glided = self.glided(index, pose);
            let along = glided.map_or(Vec3::ZERO, |glided| glided.along);
            let tilt = glided.map_or(Quat::IDENTITY, |glided| glided.tilt);
            let from = joint + turn * (posed_start + along - parent.position);
            // A sprout is as thick as the limb it starts, not as the body.
            let start_joint = if limb.sprout.is_some() { end } else { parent };

            let thickness = stretch.powf(-0.5 * limb.bone.elasticity);
            let curve = self.curve(index);
            let sections = limb.bone.sections;
            let ends = [self.joint(limb.parent).1.radius, limb.joint.radius];
            let fat = self.fat_between(limb.parent, index);
            let swell = fat.swell(rooms[index], ends);
            let flow = if limb.bone.is_level {
                fleshed.flow(index)
            } else {
                [0.0; 2]
            };
            let miter = self.miter(index);
            let capsule = |from: Vec3, to, thickness: f32, front| match cores[index] {
                Some((radii, slopes)) => TaperedCapsule::curved(
                    from,
                    to,
                    radii.map(|r| r * thickness),
                    slopes.map(|m| m * thickness),
                    front,
                    sections,
                )
                .mitred(miter)
                .shaped(limb.bone.shaped.clone())
                .along(curve),
                None => {
                    let stub = self.stub(index);
                    let radii = [start_joint.radius, end.radius].map(|r| r * thickness * stub);
                    let bone = if limb.bone.is_level || limb.bone.shaped.is_some() {
                        TaperedCapsule::curved(
                            from,
                            to,
                            radii,
                            flow.map(|m| m * thickness),
                            front,
                            sections,
                        )
                    } else {
                        TaperedCapsule::new(from, to, radii[0], radii[1], front, sections)
                    };
                    let bone = bone.swollen(swell * thickness).mitred(miter);
                    bone.shaped(limb.bone.shaped.clone()).along(curve)
                }
            };
            // Settled at rest: a front that runs along the bone picks an arbitrary
            // side, and the pose has to turn that same choice.
            let rest = capsule(start, limb.joint.position, 1.0, limb.bone.front);
            let [_, _, front] = rest.frame();
            let posed = if stretch == 1.0 && glided.is_none() {
                rest.carried(start, turn, from)
            } else {
                capsule(from, to, thickness, turn * tilt * front)
            }
            .wrung(wrings[index]);
            // Flesh that is folded together creases instead of melting.
            // A limb on the side of the body has no fold, whichever way it points.
            let bent = limb.sprout.is_none() && self.sprout_at(limb.parent).is_none();
            let before = self.parent(limb.parent).filter(|_| bent);
            let fold = before.map_or(1.0, |before| {
                let into = (from - frames[before].0).normalize_or_zero();
                let out = (to - from).normalize_or_zero();
                (0.5 + 0.5 * into.dot(out)).clamp(0.0, 1.0)
            });
            // The two halves of a muscled limb already meet without a step at the belly.
            // Melting would only raise a ring there, so they do that as far as the
            // limb bends at the belly.
            let before = before.filter(|_| {
                let muscle = self.limbs[limb.parent - 1].muscle;
                muscle.is_some_and(|muscle| muscle.next == index)
            });
            let seamless = before.map_or(1.0, |before| {
                let into = (from - frames[before].0).normalize_or_zero();
                into.cross((to - from).normalize_or_zero()).length()
            });
            // So do level bones that go on from one into the next.
            let seamless = match fleshed.runs_on_from(index) {
                Some(before) => {
                    let ways = [before, index].map(|i| {
                        let from = frames[self.limbs[i - 1].parent].0;
                        (frames[i].0 - from).normalize_or_zero()
                    });
                    seamless.min((2.0 * ways[0].cross(ways[1]).length()).min(1.0))
                }
                None => seamless,
            };
            let crease = FOLDED_SOFTNESS + (1.0 - FOLDED_SOFTNESS) * fold.powf(1.5);
            let part = Part {
                name: limb.name.clone(),
                rest,
                posed,
                softness: start_joint.softness * crease * seamless,
                detail: None,
                is_muscle: false,
                continues: false,
                is_secondary: limb.bone.is_secondary,
                rooting: Rooting::GoesOn,
            };
            parts.push((limb.depth, index, part));
        }
        self.root_limbs(&mut parts);
        let at_rest = self.frames(&Pose::default());
        let (relaxed, flexed) = (self.flex(&at_rest), self.flex(&frames));
        for (index, limb) in (1..).zip(&self.limbs) {
            let Some(muscle) = limb.muscle else {
                continue;
            };
            let rest = fleshed.muscle_shapes(index, muscle, &at_rest, relaxed[index]);
            let posed = fleshed.muscle_shapes(index, muscle, &frames, flexed[index]);
            let halves = ["front/origin", "front/end", "back/origin", "back/end"];
            for (half, (rest, posed)) in halves.into_iter().zip(rest.into_iter().zip(posed)) {
                let part = Part {
                    name: format!("{}/{half}", limb.name).into(),
                    rest,
                    posed,
                    softness: limb.joint.radius
                        * MUSCLE_SOFTNESS
                        * self.fat_at(index).muscle_softness(),
                    detail: None,
                    is_muscle: true,
                    continues: half.ends_with("/end"),
                    is_secondary: false,
                    rooting: Rooting::GoesOn,
                };
                // After the limb it lies on, and before whatever comes next.
                parts.push((limb.depth + 1, index, part));
            }
        }
        let mut straps: Vec<_> = self.straps.iter().collect();
        straps.sort_by_key(|strap| strap.layer);
        for strap in straps {
            let laid = self.lay_strap(strap, &parts, [&at_rest, &frames], &wrings);
            parts.extend(laid.into_iter().flatten());
        }
        parts.sort_by_key(|(depth, ..)| *depth);
        let owners: Vec<usize> = parts.iter().map(|(_, owner, _)| *owner).collect();
        let mut field = Field::new(parts.into_iter().map(|(.., part)| part).collect());
        let folds = owners.iter().zip(field.parts()).map(|(owner, part)| {
            let index = Some(*owner).filter(|owner| *owner > 0 && !part.is_muscle)?;
            fleshed.fold(index, &frames, &owners, field.parts())
        });
        let folds = folds.collect();
        field.set_folds(folds);
        let webs = self.webs.iter();
        let webs = webs.flat_map(|web| self.lay_web(web, field.parts(), &frames));
        let webs = webs.collect();
        field.set_webs(webs);
        let heads = self.heads.iter().filter_map(|head| {
            let mut parts = field.parts().iter();
            let bone = parts.find(|part| part.name == head.home && !part.is_muscle);
            let [rest, posed] = match bone {
                Some(bone) => [bone.rest.clone(), bone.posed.clone()],
                None => {
                    let (rest, pivot) = self.solid_bone(&head.home)?;
                    let (to, turn) = frames[pivot];
                    let posed = rest.carried(self.joint(pivot).1.position, turn, to);
                    [rest, posed]
                }
            };
            head.placed(&rest, &posed, pose.opening(&head.name))
        });
        let heads = heads.collect();
        field.set_heads(heads);
        let is_shaped = |part: &Part| part.rest.shape().is_some();
        if field.parts().iter().any(is_shaped) {
            let bones = field.parts().iter().zip(&owners);
            let bones =
                bones.filter(|(part, _)| !part.is_muscle && part.rooting != Rooting::Hidden);
            let (bones, owners): (Vec<_>, Vec<_>) = bones
                .map(|(part, owner)| {
                    let posed = part.rest.clone();
                    (
                        Part {
                            posed,
                            ..part.clone()
                        },
                        *owner,
                    )
                })
                .unzip();
            let anatomy = fleshed.anatomy(&owners, &bones, &at_rest);
            let mut rest = self.resting.flesh(bones, anatomy);
            let heads = field.heads().iter().filter(|head| head.is_one_with_skin());
            rest.set_heads(heads.map(PosedHead::resting).collect());
            field.set_one_skin(rest);
        }
        field.set_anatomy(fleshed.anatomy(&owners, field.parts(), &frames));
        let starts = self.limb_starts();
        // Where things lie on the resting skin is the same in every pose.
        let is_plain = self.eyes.is_empty() && self.plates.is_empty();
        let keys = match is_plain {
            true => RestKeys::default(),
            false => self.rest_keys(&field, &owners),
        };
        let eyes = self.eyes.iter().filter_map(|eye| {
            let [rest, posed] = self.ends_of(&eye.home, eye.along, &field, &frames)?;
            // It can be anywhere on a head.
            let heads = field.heads().iter().map(|head| head.rest.length);
            let reach = heads.fold(2.0 * eye.size, |reach, head| reach + head);
            let key = keys.near(&field, rest.at, reach);
            let key = Digest::new().put(key).printed(eye).key();
            let bed = EYE_BEDS.get(key, || {
                let alone = self.alone(
                    &field,
                    &keys,
                    &owners,
                    &starts,
                    &eye.home,
                    rest.at,
                    2.0 * eye.size,
                );
                eye.bed(alone.as_deref().unwrap_or(&field), rest)
            });
            Some(eye.placed(bed, rest, posed, pose))
        });
        let eyes = eyes.collect();
        field.set_eyes(eyes);
        let tugs = self.tugs.iter().filter_map(|tug| {
            let mut heads = field.heads().iter();
            let on_head = heads.any(|head| head.home == tug.home);
            let share = shared(faces.expressed(&tug.of), tug.side(on_head));
            if share == 0.0 || self.expression(&tug.of).is_none() {
                return None;
            }
            let mut heads = field.heads().iter().enumerate();
            let head = heads.find(|(_, head)| head.home == tug.home);
            let footing = match head {
                Some((_, head)) => Footing::on_head(head),
                None => {
                    let [_, posed] = self.ends_of(&tug.home, tug.along, &field, &frames)?;
                    let [from, to] = field.part(&tug.home)?.rest.radii();
                    Footing {
                        at: posed.at,
                        turn: posed.turn,
                        size: from + (to - from) * tug.along,
                    }
                }
            };
            Some(PosedTug::new(tug, footing, head, share))
        });
        let tugs = tugs.collect();
        field.set_tugs(tugs);
        let seat =
            |plate| self.seat_plate(plate, &field, &keys, (&owners, &starts), (&frames, &wrings));
        let (seats, places) = self.plates.iter().map(seat).map(Option::unzip).unzip();
        field.set_creases(self.creases(&fleshed));
        field.set_tight(self.tight);
        field.set_pads(self.pads.clone());
        let lumps = self.sacs.iter().filter_map(|sac| {
            let part = field.part(&sac.home)?;
            Some(sac.at_rest(&part.rest))
        });
        let lumps: Vec<_> = lumps.filter(|lump| !lump.is_empty()).collect();
        field.set_lumps(lumps);
        {
            // What the skin stops at.
            let joints = (0..self.joints_count()).map(JointId);
            let solid = joints.filter(|joint| self.is_solid(*joint));
            let solid = solid.map(|joint| self.name(joint).into()).collect();
            let bones = self.compile_bones(&Pose::default(), &field);
            let is_thick = self.joint_ids().any(|joint| {
                let aspect = self.joint_at_rest(joint).core_aspect;
                let wide = aspect.max(1.0 / aspect.max(1e-3)).sqrt();
                !self.is_solid(joint) && self.core(joint) * wide > THICK
            });
            field.set_skeleton(Some(Arc::new(Skeleton {
                bones,
                solid,
                is_thick,
            })));
        }
        Ok(BodyInPose {
            field,
            seats,
            places,
        })
    }

    /// The place on a bone at rest that a [`Plate`] or a [`Root`](crate::Root) is measured
    /// from. `flesh` is this body, compiled. `None` if there is no such bone.
    pub fn seat_at_rest(&self, flesh: &Field, home: &str, along: f32) -> Option<Seat> {
        self.find(home)?;
        // The root is a ball of its own only until something grows from it.
        Some(match flesh.part(home) {
            Some(home) => Seat::on(&home.rest, along),
            None => match self.solid_bone(home) {
                Some((bone, _)) => Seat::on(&bone, along),
                None => Seat {
                    at: self.root.position,
                    turn: Quat::IDENTITY,
                },
            },
        })
    }

    /// A place on a bone at rest and in the pose. `None` if there is no such bone.
    fn ends_of(
        &self,
        home: &str,
        along: f32,
        field: &Field,
        frames: &[(Vec3, Quat)],
    ) -> Option<[Seat; 2]> {
        let rest = self.seat_at_rest(field, home, along)?;
        let (at, turn) = frames[0];
        let posed = match self.solid_bone(home) {
            Some((bone, pivot)) => {
                let (to, turn) = frames[pivot];
                let bone = bone.carried(self.joint(pivot).1.position, turn, to);
                Some(Seat::on(&bone, along))
            }
            None => field.part(home).map(|part| Seat::on(&part.posed, along)),
        };
        Some([rest, posed.unwrap_or(Seat { at, turn })])
    }

    /// Where a plate belongs, or `None` if its bone is gone.
    fn seat_plate(
        &self,
        plate: &Plate,
        field: &Field,
        keys: &RestKeys,
        (owners, starts): (&[usize], &[usize]),
        (frames, wrings): (&[(Vec3, Quat)], &[[f32; 2]]),
    ) -> Option<(PlateSeat, Place)> {
        let JointId(bone) = self.find(&plate.home)?;
        let near: Vec<usize> = (0..owners.len())
            .filter(|i| self.lies_on(owners[*i], bone))
            .collect();
        let mut ends = self.ends_of(&plate.home, plate.along, field, frames)?;
        let [rest, _] = ends;
        let size = plate.outline.iter().map(|p| p.length()).fold(0.0, f32::max);
        let mut digest = Digest::new();
        plate.digest(digest.put(keys.near(field, rest.at, size)));
        let bedded = digest.key();
        let (alone, bed) = PLATE_BEDS.get(bedded, || {
            let alone = self.alone(field, keys, owners, starts, &plate.home, rest.at, size);
            let bed = plate.bed(alone.as_deref().unwrap_or(field), rest);
            (alone, bed)
        });
        let reach = plate.rim().iter().map(|p| rest.outside(*p));
        let reach: Vec<Vec3> = reach.collect();
        let middle = rest.outside(bed.middle);
        let mut sunk = 0.0;
        match plate.ride.zip(self.nearest_fold(bone, middle)) {
            Some((share, fold)) => {
                let bent;
                (ends[1], bent) =
                    self.ridden(plate, ends[1], fold, share, middle, (frames, wrings));
                sunk = plate.sink * bent;
            }
            None => {
                ends[1] = self.over_joints(bone, ends[1], middle, &reach, (frames, wrings));
            }
        }
        let away = plate.outline.iter().map(|p| p.distance(bed.middle));
        let place = Place {
            reach: away.fold(0.0, f32::max),
            is_left: match Side::of(&plate.name) {
                Some(side) => side == Side::Left,
                // A little off the middle is still the front.
                None => (rest.turn * bed.frame * Vec3::Z).x > LEFT,
            },
            is_buried: plate.is_buried(),
            carrier: self.parent(bone).unwrap_or(0),
            middle: rest.outside(bed.middle),
            frame: rest.turn * bed.frame,
        };
        let from = self.parent(bone).unwrap_or(bone);
        let limb = [from, bone].map(|i| self.joint(i).1.radius);
        let cover = Cover {
            fat: self.fat_between(from, bone),
            limb: 0.5 * (limb[0] + limb[1]),
            sunk,
        };
        let seat = PlateSeat {
            bedded,
            alone,
            near,
            ends,
            bed,
            cover,
        };
        Some((seat, place))
    }

    fn rest_keys(&self, field: &Field, owners: &[usize]) -> RestKeys {
        let mut digest = Digest::new();
        digest.put(owners).number(field.softest());
        digest.number(field.rest_size());
        for index in 0..=self.limbs.len() {
            let (name, joint) = self.joint(index);
            digest.put((name, self.parent(index), self.is_solid(JointId(index))));
            digest.point(joint.position).number(joint.radius);
        }
        for head in field.heads() {
            head.digest_at_rest(&mut digest);
        }
        RestKeys {
            bones: digest.key(),
            parts: field.rest_keys(),
        }
    }

    /// The limb that a bone is a piece of. The points of a limb are called after it. Others
    /// are not known to be limbs.
    fn limb_name(&self, bone: usize) -> Option<&str> {
        let (limb, _) = self.name(JointId(bone)).split_once('.')?;
        Some(limb)
    }

    /// The first bone of the limb that each bone is a piece of.
    fn limb_starts(&self) -> Vec<usize> {
        // A parent always comes before the joints grown from it.
        let mut starts: Vec<usize> = Vec::with_capacity(self.limbs.len() + 1);
        for bone in 0..=self.limbs.len() {
            let same = |parent: &usize| self.limb_name(*parent) == self.limb_name(bone);
            let start = self.parent(bone).filter(same).map(|parent| starts[parent]);
            starts.push(start.unwrap_or(bone));
        }
        starts
    }

    /// The resting flesh around a place on a bone, without limbs that have nothing to do
    /// with it and only lie across it at rest. What sits on the skin there would climb on
    /// top of them. `None` if there are none within `reach` of the skin.
    #[expect(clippy::too_many_arguments)]
    fn alone(
        &self,
        field: &Field,
        keys: &RestKeys,
        owners: &[usize],
        starts: &[usize],
        home: &str,
        at: Vec3,
        reach: f32,
    ) -> Option<Arc<Field>> {
        let before = |bone: usize| self.parent(starts[bone]).map(|bone| starts[bone]);
        let JointId(bone) = self.find(home)?;
        self.limb_name(bone)?;
        let (own, parent) = (starts[bone], before(bone));
        let belongs = |owner: usize| {
            let (start, from) = (starts[owner], before(owner));
            start == own
                || Some(start) == parent
                || from == Some(own)
                || parent.is_some() && from == parent
        };
        let parts = || owners.iter().zip(field.parts());
        // A strung muscle must not decide it, or changing one would move what is far from it.
        let bare = || parts().filter(|(_, part)| !is_strap(part));
        // How far out the skin can be there.
        let skin = bare().filter(|(owner, _)| belongs(**owner));
        let thick = skin
            .flat_map(|(_, part)| part.rest.radii())
            .fold(0.0, f32::max);
        let is_near = |part: &Part| part.rest.distance(at).value < reach + 2.0 * thick;
        if bare().all(|(owner, part)| belongs(*owner) || !is_near(part)) {
            return None;
        }
        // The same for everything on this limb.
        let mut digest = Digest::new();
        digest.put(keys.bones);
        for (owner, key) in owners.iter().zip(&keys.parts) {
            if belongs(*owner) {
                digest.put(key);
            }
        }
        let key = digest.key();
        ALONE.get(key, || {
            let kept: Vec<_> = parts()
                .filter(|(owner, _)| belongs(**owner))
                .map(|(_, part)| part.clone())
                .collect();
            let heads = field.heads().iter();
            let heads = heads.filter(|head| {
                let head = self.heads.iter().find(|own| own.name == head.name);
                let bone = head.and_then(|head| self.find(&head.home));
                bone.is_some_and(|JointId(bone)| belongs(bone))
            });
            let heads = heads.cloned().collect();
            let mut alone = (!kept.is_empty()).then(|| Field::new(kept))?;
            alone.set_heads(heads);
            Some(Arc::new(alone))
        })
    }

    /// Where a plate sits that rides over a joint, and how far that is bent. `middle` is that
    /// of the plate at rest.
    fn ridden(
        &self,
        plate: &Plate,
        seat: Seat,
        [joint, before, after]: [usize; 3],
        share: f32,
        middle: Vec3,
        (frames, wrings): (&[(Vec3, Quat)], &[[f32; 2]]),
    ) -> (Seat, f32) {
        let Some(JointId(bone)) = self.find(&plate.home) else {
            return (seat, 0.0);
        };
        // Each side as the flesh there is turned, which may be wrung.
        let wrung = |bone: usize, t: f32| self.wrung_at(bone, wrings[bone], t);
        let own = frames[self.parent(bone).unwrap_or(0)].1 * wrung(bone, plate.along);
        let from = frames[before].1 * wrung(joint, 1.0);
        let to = match self.parent(bone) == Some(joint) {
            true => frames[after].1 * wrung(bone, 0.0),
            false => frames[after].1,
        };
        let turn = from.slerp(to, share) * own.inverse();
        let bent = from.angle_between(to) / DEEP_BEND;
        // It slides to the middle of the bend, or its end would stick out there.
        let [here, there, at] = [before, bone, joint].map(|i| self.joint(i).1.position);
        let axis = (there - at).try_normalize();
        let axis = axis.unwrap_or((at - here).normalize_or_zero());
        let slid = (2.0 * bent).min(1.0) * (middle - at).dot(axis) * axis;
        let mut seat = seat.turned(turn.normalize(), frames[joint].0);
        seat.at -= turn * own * slid;
        (seat, bent)
    }

    /// The joint at the end of a bone that is nearest to a place on it and has a bone on both
    /// sides, with the joints whose turns those bones follow.
    fn nearest_fold(&self, bone: usize, place: Vec3) -> Option<[usize; 3]> {
        let start = self.parent(bone)?;
        // A muscle's belly lies on a bone and divides it only in the list.
        let first = match self.is_belly(JointId(start)) {
            true => self.parent(start).unwrap_or(start),
            false => start,
        };
        let last = self.limbs[bone - 1].muscle.map_or(bone, |belly| belly.next);
        let is_sprout = self.sprout_at(bone).is_some() || self.sprout_at(start).is_some();
        let before = self.parent(first).filter(|_| !is_sprout);
        let sides = [
            before.map(|before| [first, before, first]),
            self.folds(JointId(last)).then_some([last, first, last]),
        ];
        let away = |[joint, ..]: &[usize; 3]| self.joint(*joint).1.position.distance(place);
        let sides = sides.into_iter().flatten();
        sides.min_by(|a, b| away(a).total_cmp(&away(b)))
    }

    /// Whether there is a joint under a plate that it can [ride](Plate::ride) on. `flesh` is
    /// this body.
    pub fn can_ride(&self, flesh: &Field, plate: &Plate) -> bool {
        let ride = || {
            let JointId(bone) = self.find(&plate.home)?;
            let seat = self.seat_at_rest(flesh, &plate.home, plate.along)?;
            let rim: Vec<_> = plate.rim().iter().map(|p| seat.outside(*p)).collect();
            let middle = rim.iter().sum::<Vec3>() / rim.len() as f32;
            let [joint, ..] = self.nearest_fold(bone, middle)?;
            let (_, joint) = self.joint(joint);
            let size = rim.iter().map(|p| p.distance(middle)).fold(0.0, f32::max);
            Some(middle.distance(joint.position) < joint.radius.hypot(size) + 0.5 * size)
        };
        ride().unwrap_or(false)
    }

    /// Turns the posed seat of a plate that reaches over a joint, so that it does not stick
    /// to one bone when the joint bends. One that sits right on the joint turns halfway,
    /// like a kneecap. The less it reaches over, the less it turns.
    fn over_joints(
        &self,
        bone: usize,
        seat: Seat,
        middle: Vec3,
        rim: &[Vec3],
        (frames, wrings): (&[(Vec3, Quat)], &[[f32; 2]]),
    ) -> Seat {
        let Some(start) = self.parent(bone) else {
            return seat;
        };
        // A muscle's belly lies on a bone and divides it only in the list.
        let first = match self.is_belly(JointId(start)) {
            true => self.parent(start).unwrap_or(start),
            false => start,
        };
        let muscle = self.limbs[bone - 1].muscle;
        let last = muscle.map_or(bone, |muscle| muscle.next);
        // Each side as the flesh right at the joint is turned, which may be wrung.
        let at_end = |bone: usize, t: f32| self.wrung_at(bone, wrings[bone], t);
        let own = frames[start].1;
        let is_sprout = self.sprout_at(bone).is_some() || self.sprout_at(start).is_some();
        let before = self.parent(first).filter(|_| !is_sprout);
        let after = self.folds(JointId(last)).then_some(frames[last].1);
        let sides = [
            (
                first,
                before.map(|before| frames[before].1 * at_end(first, 1.0)),
                at_end(if start == first { bone } else { start }, 0.0),
            ),
            (last, after, at_end(last, 1.0)),
        ];
        let places = [first, last].map(|joint| self.joint(joint).1.position);
        let axis = (places[1] - places[0]).normalize_or_zero();
        let mut seat = seat;
        for ((joint, turn, wrung), axis) in sides.into_iter().zip([-axis, axis]) {
            let Some(turn) = turn else {
                continue;
            };
            let far = (self.joint(joint).1.position - middle).dot(axis).max(0.0);
            let reach = rim.iter().map(|p| (*p - middle).dot(axis));
            let reach = reach.fold(0.0, f32::max);
            if reach <= far {
                continue;
            }
            let share = 0.5 * (1.0 - far / reach);
            let turn = Quat::IDENTITY.slerp((turn * (own * wrung).inverse()).normalize(), share);
            let at = frames[joint].0;
            seat = seat.turned(turn, at);
        }
        seat
    }

    /// The pieces of a strap, with their depth and the joint whose bone each is on.
    /// `None` if a bone it holds on to is gone.
    fn lay_strap(
        &self,
        strap: &Strap,
        parts: &[(usize, usize, Part)],
        frames: [&[(Vec3, Quat)]; 2],
        wrings: &[[f32; 2]],
    ) -> Option<Vec<(usize, usize, Part)>> {
        let mut homes = [0; 2];
        for (home, end) in homes.iter_mut().zip(&strap.ends) {
            *home = self.find(&end.home)?.0;
        }
        // The bones on the way from one to the other, in order.
        let line = |from: usize| {
            let line = std::iter::successors(Some(from), |joint| self.parent(*joint));
            line.collect::<Vec<_>>()
        };
        let [up, down] = homes.map(line);
        let mut bones: Vec<usize> = Vec::new();
        bones.extend(up.iter().filter(|bone| !down.contains(bone)));
        if bones.is_empty() {
            bones.push(homes[0]);
        }
        bones.extend(down.iter().rev().filter(|bone| !up.contains(bone)));
        if bones.last() != Some(&homes[1]) {
            bones.push(homes[1]);
        }

        // Their flesh at rest and in the pose.
        let on = |bone: usize| {
            // The root has no bone of its own, only those that go on from it. A thigh beside it
            // can swing anywhere, so what holds on to the root must not hold on to that.
            let is_next = |owner: usize| {
                bone == 0 && self.parent(owner) == Some(0) && !self.is_sprout(JointId(owner))
            };
            let lying = parts.iter().filter(|(_, owner, part)| {
                !is_strap(part) && (self.lies_on(*owner, bone) || is_next(*owner))
            });
            let (rest, posed): (Vec<_>, Vec<_>) =
                lying.map(|(.., part)| (&part.rest, &part.posed)).unzip();
            [rest, posed]
        };
        let flesh: Vec<[Vec<&TaperedCapsule>; 2]> = bones.iter().map(|bone| on(*bone)).collect();
        // What to lie on where a bone has no flesh, which is at the root.
        // A limb on the side of the body also lies on the bone that it comes out of.
        let beside = bones.iter().filter_map(|bone| {
            let limb = self.limbs.get(bone.checked_sub(1)?)?;
            limb.sprout?.next.filter(|next| !bones.contains(next))
        });
        let beside: Vec<_> = beside.map(on).collect();
        let all = [0, 1].map(|pose| {
            let flesh = flesh.iter().chain(&beside);
            let flesh = flesh.flat_map(|bone| bone[pose].iter().copied());
            flesh.collect::<Vec<_>>()
        });
        let bare: [Vec<_>; 2] = parts
            .iter()
            .filter(|(.., part)| !is_strap(part))
            .map(|(.., part)| (&part.rest, &part.posed))
            .unzip()
            .into();
        let body = |bone: usize, pose: usize| match &flesh[bone][pose][..] {
            [] => &bare[pose][..],
            flesh => flesh,
        };
        // The flesh there may be wrung.
        let turn = |bone: usize, joint: usize| {
            let turn = frames[1][self.parent(bone).unwrap_or(0)].1;
            let t = if bone == joint { 1.0 } else { 0.0 };
            turn * self.wrung_at(bone, wrings[bone], t)
        };
        let bends = bones.windows(2).enumerate().map(|(i, pair)| {
            let (before, after) = (pair[0], pair[1]);
            let joint = match self.parent(after) {
                Some(parent) if parent == before || self.parent(before) == Some(parent) => parent,
                _ => after,
            };
            let at = |joint: usize| frames[0][joint].0;
            let way = |bone: usize| {
                let end = match self.parent(bone) {
                    Some(parent) if bone == joint => parent,
                    _ => bone,
                };
                (at(end) - at(joint)).normalize_or_zero()
            };
            JointBend {
                joint: [0, 1].map(|pose| frames[pose][joint].0),
                radius: self.joint(joint).1.radius,
                ways: [way(before), way(after)],
                turns: [turn(before, joint), turn(after, joint)],
                flesh: [i, i + 1].map(|bone| [body(bone, 0), body(bone, 1)]),
            }
        });
        let bends: Vec<_> = bends.collect();
        let ends = [0, 1].map(|pose| {
            [0, 1].map(|end| {
                let root = &strap.ends[end];
                let bone = parts.iter().find(|(.., part)| part.name == root.home);
                let seat = match bone {
                    Some((.., part)) => Seat::on([&part.rest, &part.posed][pose], root.along),
                    None => match self.solid_bone(&root.home) {
                        // It may have become solid after the strap was put on it.
                        Some((rest, pivot)) => {
                            let start = rest.start();
                            let (at, turn) = frames[pose][pivot];
                            let to = at + turn * (start - self.joint(pivot).1.position);
                            Seat::on(&rest.carried(start, turn, to), root.along)
                        }
                        // The root is a ball of its own only until something grows from it.
                        None => {
                            let (at, turn) = frames[pose][0];
                            Seat { at, turn }
                        }
                    },
                };
                RootSeat {
                    seat,
                    flesh: body(end * (bones.len() - 1), pose),
                }
            })
        });
        // The straps under it that it could touch.
        let [from, to] = ends[0].map(|end| end.seat.at);
        let reach = 0.5 * from.distance(to) + 2.0 * strap.ends[0].offset.length();
        let is_lower = |part: &Part| {
            let name = part.name.split_once("/strap/").map(|(name, _)| name);
            let other = self.straps.iter().find(|other| Some(&*other.name) == name);
            other.is_some_and(|other| other.layer < strap.layer)
        };
        let lower = parts.iter().filter(|(.., part)| {
            let (center, radius) = part.rest.bounding_sphere();
            center.distance(from.midpoint(to)) < reach + radius && is_lower(part)
        });
        let (lower, posed_lower): (Vec<_>, Vec<_>) =
            lower.map(|(.., part)| (&part.rest, &part.posed)).unzip();
        let is_off_body = bones.iter().any(|bone| {
            let limb = bone.checked_sub(1).and_then(|i| self.limbs.get(i));
            limb.is_some_and(|limb| limb.sprout.is_some())
        });
        let beds = [0, 1].map(|pose| match &all[pose][..] {
            [] => &bare[pose][..],
            flesh => flesh,
        });
        let hard = bones.iter().filter(|bone| self.is_solid(JointId(**bone)));
        let hard = hard.filter_map(|bone| self.solid_bone(self.name(JointId(*bone))));
        let hard = hard.map(|(rest, pivot)| {
            let (to, turn) = frames[1][pivot];
            let posed = rest.carried(self.joint(pivot).1.position, turn, to);
            (rest, posed)
        });
        let (hard, posed_hard): (Vec<_>, Vec<_>) = hard.unzip();
        let pieces = strap.shapes(&StrapBed {
            under: [&lower, &posed_lower],
            hard: [&hard, &posed_hard],
            ends,
            flesh: beds,
            bends: &bends,
            is_off_body,
        });

        // After everything that it lies on.
        let under = |bone: &usize| {
            let limb = self.limbs.get(bone.checked_sub(1)?)?;
            Some(limb.depth + 2)
        };
        let depth = bones.iter().filter_map(under).max().unwrap_or(0) + strap.layer - 1;
        let softness = strap.softness();
        let pieces = pieces.into_iter().enumerate().map(|(i, [rest, posed])| {
            let middle = rest.start().midpoint(rest.end());
            let away = |bone: usize| {
                let [flesh, _] = on(bone);
                let gaps = flesh.into_iter().map(|c| c.distance(middle).value);
                gaps.fold(f32::INFINITY, f32::min)
            };
            let owner = bones.iter().copied();
            let owner = owner.min_by(|a, b| away(*a).total_cmp(&away(*b)));
            let part = Part {
                name: strap_piece(&strap.name, i),
                rest,
                posed,
                softness,
                detail: None,
                is_muscle: true,
                continues: i > 0,
                is_secondary: false,
                rooting: Rooting::GoesOn,
            };
            (depth, owner.unwrap_or(0), part)
        });
        Some(pieces.collect())
    }

    /// Whether the flesh of joint `owner` lies on the bone leading to joint `bone`: it
    /// is that bone's own, or a muscle's that ends there.
    fn lies_on(&self, owner: usize, bone: usize) -> bool {
        let muscle = |owner: usize| self.limbs[owner - 1].muscle;
        owner == bone || owner > 0 && muscle(owner).is_some_and(|muscle| muscle.next == bone)
    }

    /// How much the flesh at a joint gives when it is squeezed, next to ordinary flesh.
    fn give(&self, joint: usize) -> f32 {
        let tone = self.joint(joint).1.tone / Joint::TONE;
        let give = if tone < 1.0 {
            ROLL_SOFT + (1.0 - ROLL_SOFT) * tone
        } else {
            1.0 + (ROLL_FIRM - 1.0) * (tone - 1.0)
        };
        give * self.fat_at(joint).roll()
    }

    /// What each part belongs to and how that is connected, which decides what melts.
    fn anatomy(&self, owners: &[usize], parts: &[Part], frames: &[(Vec3, Quat)]) -> Anatomy {
        // A belly is no joint: the bones on either side of it are one.
        let whole = |index: usize| match self.parent(index) {
            Some(belly) if belly > 0 && self.is_next(belly, index) => belly,
            _ => index,
        };
        let at = |index: usize| self.joint(index).1.position;
        let limb_of = |index: usize| {
            let name: &str = self.joint(index).0;
            name.split_once('.').map_or(name, |(limb, _)| limb)
        };
        let mut firsts = HashMap::new();
        for index in 0..=self.limbs.len() {
            firsts.entry(limb_of(index)).or_insert(index);
        }
        let first = |name: &str| firsts.get(name).copied();
        // Where a place that is `t` of the way to joint `index` is along its bone.
        let along = |index: usize, t: f32| {
            let bone = whole(index);
            let start = self.anchor(bone);
            let from = self.anchor(index);
            from.distance(start) + from.distance(at(index)) * t
        };
        let mount = |index: usize| {
            let limb = self.limbs.get(index.checked_sub(1)?)?;
            let (host, t) = match limb.sprout {
                Some(Sprout {
                    next: Some(next),
                    t,
                }) => (next, t),
                // A limb that only goes on is one with the other, as if it had no start.
                _ => (self.grown_from(index), 1.0),
            };
            // Nothing comes before the bones that leave the root.
            (host > 0 || self.is_ball()).then(|| Mount {
                bone: whole(host),
                at: if host > 0 { along(host, t) } else { 0.0 },
            })
        };
        let limbs = (0..=self.limbs.len()).map(|index| {
            let end = match self.limbs.get(index.wrapping_sub(1)).and_then(|l| l.muscle) {
                Some(muscle) => at(muscle.next),
                None => at(index),
            };
            let (start, is_stub) = match index {
                0 => (at(0), false),
                _ => {
                    let is_stub = self.sprout_at(index).is_some() && !self.goes_on(index);
                    (self.anchor(index), is_stub)
                }
            };
            let from = if is_stub {
                index
            } else {
                self.parent(index).unwrap_or(0)
            };
            let root = self.parent(index).and_then(|hip| {
                let sprout = self.sprout_at(hip).filter(|_| !self.goes_on(hip))?;
                let host = sprout.next.or(self.parent(hip))?;
                let bones = owners.iter().zip(parts);
                let mut bones = bones.filter(|(owner, part)| **owner == host && !part.is_muscle);
                let (_, host) = bones.next()?;
                let from = frames[hip].0;
                let way = (frames[index].0 - from).normalize_or_zero();
                // A little further along, because it can start right on the bone.
                let radius = self.joint(hip).1.radius;
                let p = from + way * START * radius;
                let bone = &host.posed;
                let out = p - bone.start().lerp(bone.end(), bone.coords(p).t);
                let buried = (-bone.distance(from).value).max(0.0);
                Some((buried, out.normalize_or_zero().dot(way)))
            });
            let (buried, out) = root.unwrap_or_default();
            Piece {
                out,
                buried,
                mount: mount(index),
                is_stub,
                start,
                axis: (end - start).normalize_or_zero(),
                radius: self.joint(from).1.radius,
                softness: self.joint(from).1.softness,
                give: 0.5 * (self.give(from) + self.give(index)),
                piece_of: first(limb_of(index)).unwrap_or(index),
            }
        });
        let strap_of = |part: &Part| -> Option<Arc<str>> {
            // Most are none, and looking for that in every name takes long.
            let is_strap = part.is_muscle && is_strap(part);
            is_strap.then(|| part.name.split_once("/strap/").map(|(name, _)| name.into()))?
        };
        let mut holds: HashMap<Arc<str>, Vec<usize>> = HashMap::new();
        for (owner, part) in owners.iter().zip(parts) {
            if let Some(strap) = strap_of(part) {
                holds.entry(strap).or_default().push(whole(*owner));
            }
        }
        let straps = |part: &Part| holds.get(&strap_of(part)?);
        let owned = owners.iter().zip(parts).map(|(owner, part)| {
            let mut bones = vec![whole(*owner)];
            for bone in straps(part).into_iter().flatten() {
                if !bones.contains(bone) {
                    bones.push(*bone);
                }
            }
            bones
        });
        Anatomy {
            limbs: limbs.collect(),
            owners: owned.collect(),
            fused: self
                .fuses
                .iter()
                .filter_map(|[a, b]| Some([first(a)?, first(b)?]))
                .collect(),
        }
    }

    /// Whether the muscle with this belly ends at a joint.
    fn is_next(&self, belly: usize, joint: usize) -> bool {
        self.limbs[belly - 1]
            .muscle
            .is_some_and(|muscle| muscle.next == joint)
    }

    /// The flesh that is squeezed out where the bone leading to a joint folds
    /// against the one before it. `owners` tells which joint each part belongs to.
    fn fold(
        &self,
        index: usize,
        frames: &[(Vec3, Quat)],
        owners: &[usize],
        parts: &[Part],
    ) -> Option<Fold> {
        let joint = self.limbs[index - 1].parent;
        // A limb on the side of the body has no fold, whichever way it points.
        if self.limbs[index - 1].sprout.is_some() || self.sprout_at(joint).is_some() {
            return None;
        }
        let before = self.parent(joint)?;
        let at = frames[joint].0;
        let (back, ahead) = (frames[before].0 - at, frames[index].0 - at);
        let (from, to) = (back.try_normalize()?, ahead.try_normalize()?);
        // From nothing at a right angle to all of it when the sides lie together.
        // Folded flat, one side is inside the other and nothing is squeezed.
        let ease = |a: f32, b: f32, x: f32| {
            let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let shut = from.dot(to);
        let fat = self.fat_at(joint);
        let squeeze = ease(fat.squeeze_start(), 0.75, shut) * (1.0 - ease(0.96, 1.0, shut));
        if squeeze <= 0.0 {
            return None;
        }

        // The bones on each side of the joint, with the muscles that lie on them.
        let side = |bone: usize| -> Vec<&TaperedCapsule> {
            let near = owners.iter().zip(parts);
            let near = near.filter(|(owner, _)| self.lies_on(**owner, bone));
            near.map(|(_, part)| &part.posed).collect()
        };
        let (upper, lower) = (side(joint), side(index));
        let height = |side: &[&TaperedCapsule], p: Vec3| {
            let heights = side.iter().map(|capsule| capsule.distance(p).value);
            heights.fold(f32::INFINITY, f32::min)
        };

        // The crease runs out from the joint to where the two sides stop touching.
        // It leans toward the thinner one.
        let axis = from.cross(to).try_normalize()?;
        let angle = shut.clamp(-1.0, 1.0).acos();
        let end = back.length().min(ahead.length());
        let mut way = (from + to).try_normalize()?;
        let mut reach = 0.0;
        for _ in 0..3 {
            reach = 0.0;
            for _ in 0..24 {
                let p = at + way * reach;
                let deep = -height(&upper, p).min(height(&lower, p));
                if deep < 1e-4 * end || reach >= end {
                    break;
                }
                reach = (reach + deep).min(end);
            }
            let (mut low, mut high) = (0.0, angle);
            for _ in 0..12 {
                let turn = 0.5 * (low + high);
                let p = at + Quat::from_axis_angle(axis, turn) * from * reach;
                if height(&upper, p) < height(&lower, p) {
                    low = turn;
                } else {
                    high = turn;
                }
            }
            way = Quat::from_axis_angle(axis, 0.5 * (low + high)) * from;
        }
        // Ordinary flesh gives as much as it does, and the rest is relative to that.
        let give = self.give(joint);
        let thick = (reach * (0.5 * angle).sin()).min(self.joint(joint).1.radius * 1.6);
        // Fades out by the middle of the joint, and halfway around the limb. The outside of the
        // bend is pulled tight, not squeezed.
        let long = 0.85 * reach + 0.3 * self.joint(joint).1.radius;
        let broad = long.min(thick * ROLL_REACH);
        (reach > 0.0).then(|| Fold {
            center: at + way * reach * 0.85,
            along: way * (long - broad),
            radius: broad,
            normal: axis.cross(way),
            height: thick * ROLL_HEIGHT * give * squeeze,
            width: thick * ROLL_WIDTH,
        })
    }
}

/// Keeps a point's place beside the line between two ends when the ends move.
fn carry(p: Vec3, [a, b]: [Vec3; 2], [to_a, to_b]: [Vec3; 2]) -> Vec3 {
    let (old, new) = (b - a, to_b - to_a);
    if old == new {
        return p + (to_a - a);
    }
    let (Some(from), Some(to)) = (old.try_normalize(), new.try_normalize()) else {
        return p + (to_a - a).lerp(to_b - b, 0.5);
    };
    let t = (p - a).dot(old) / old.length_squared();
    to_a + new * t + Quat::from_rotation_arc(from, to) * (p - a - old * t)
}

/// The name of a piece of a strap. No joint has a name like it.
fn strap_piece(strap: &str, piece: usize) -> Arc<str> {
    format!("{strap}/strap/{piece}").into()
}

fn is_strap(part: &Part) -> bool {
    part.name.contains("/strap/")
}

/// Flesh in a pose, and where its plates go.
pub(crate) struct BodyInPose {
    pub field: Field,
    /// One for each plate, or `None` if its bone is gone.
    seats: Vec<Option<PlateSeat>>,
    pub places: Vec<Option<Place>>,
}

/// Stands for the resting body.
#[derive(Default)]
struct RestKeys {
    /// The joints, how they are connected, and the heads.
    bones: Key,
    /// The flesh of each part.
    parts: Vec<Key>,
}

impl RestKeys {
    /// All that can matter to the resting skin around a point.
    fn near(&self, field: &Field, p: Vec3, reach: f32) -> Key {
        let mut digest = Digest::new();
        digest.put(self.bones);
        for part in field.resting_near(p, reach) {
            digest.put((part, self.parts[part]));
        }
        digest.key()
    }
}

/// What carries a plate.
struct PlateSeat {
    /// Stands for the plate and the resting flesh.
    bedded: Key,
    /// The flesh without limbs that lie across it at rest. See [`Armature::alone`].
    alone: Option<Arc<Field>>,
    /// The parts of the field whose flesh it lies on.
    near: Vec<usize>,
    /// Its seat at rest and in the pose.
    ends: [Seat; 2],
    bed: Bed,
    cover: Cover,
}

/// An armature that cannot be turned into flesh.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArmatureError {
    joint: String,
    problem: &'static str,
}

impl fmt::Display for ArmatureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "joint {:?}: {}", self.joint, self.problem)
    }
}

impl Error for ArmatureError {}
