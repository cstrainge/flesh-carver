//! The `carving` block at the end of a creature's file: its scars and its pose.
//!
//! It is written one thing to a line, so that a new scar shows up in a diff as new
//! lines and nothing else:
//!
//! ```text
//! creature imp {
//!   ...
//! }
//!
//! carving {
//!   mirror on
//!   bone limb (0, 0, 0) (0, 0.4, 0) (0.1, 0.7, 0)
//!   turn limb.1 (0, 0, -35.5)
//!   pin limb.2
//!   scar 0.0065
//!     limb.1 0.8312 92.41 0
//!     71.5% limb.1 0.9406 92.38 0, 28.5% limb.2 0 92.38 0.0012 tilt -14.2
//!   lift 0.0065
//!     limb.2 0.2 88.1 0
//! }
//! ```
//!
//! - `mirror on` is there while what is done on one side of the creature happens on the
//!   other too.
//! - `turn` is a joint and how far it is turned from rest: an axis, as long as the
//!   angle in degrees.
//! - `stretch` is a joint and how long the bone that leads to it is, relative to rest.
//! - `broken` is a joint that is forced past its limits.
//! - `pin` is a joint that stays where it is while others are pulled.
//! - `shift` is how far the whole body has moved from where it is at rest.
//! - `floor` is what the creature stands on: how high it is in the middle, and if it is not
//!   level, how many degrees it climbs toward the front and toward the left.
//! - `open` is a jaw, an eye or one of its lids, and how far it is open.
//! - `express` is an expression and how much of it there is, from 0 to 1. Two numbers are for
//!   the left and the right.
//! - `action` is a move that the creature makes: its name, how many frames it takes at 30 a
//!   second, and `loop` if it goes on from its start. `at` is a part of a key pose in it: the
//!   name of the move, the frame, and any of the lines above that make a pose, such as
//!   `at smash 12 turn arm.1 (0, 0, 80)`. `rest` instead of one is a key with nothing in it.
//! - `scar` starts a stroke and gives its width. Each line under it is a point: a
//!   bone, how far along it from 0 to 1, the angle around it from its front in
//!   degrees, and the height above it. `tilt` is the angle toward the bone's far end,
//!   for points on its round caps. A point that several bones hold gives the share
//!   of each. A gouge in a plate has the plate's name there and is measured from
//!   the plate's middle. `press` at the end is how hard the pen pressed there, from 0 to 1,
//!   and is left out where it is 1. A stroke with `tapers` at the end of its first line is
//!   narrower too where the pen pressed less. An `edge` with `spares` there hardly cuts into
//!   what bulges beside it. Without the word it planes that off, as they all did once.
//!   With `eases` there, clay slopes down to the thin limbs that the stroke only crosses, and
//!   ends in a cliff around them without it. Steep edges have no ripples then either.
//! - `trim` slices off what hangs past a line. Its four points are the ends of the line, how
//!   deep it goes, and one on the side that comes off.
//! - `clay`, `crease`, `smooth`, `move`, `folds`, `edge`, `inflate`, `bony`, `vein`, `flat`, `pinch`
//!   and `wound` are strokes of sculpting, written like a scar. A stroke of `vein` goes on with the
//!   next width after a `lift` where the vein gets thinner. A `wound` is what the Scar tool leaves in
//!   skin, and `scar` is
//!   the older kind, and a gouge in a plate.
//!   The strength of the brush comes after its width, and is negative if it dug. A third
//!   number is how thick the limb was there. If it is thicker now, the stroke is bigger by as
//!   much.
//! - `mask` names a mask that is painted on the creature for other programs. `kept` after
//!   the name keeps it out of exports. After that can come `hidden`, which leaves its look
//!   out, `locked`, and `strength` with how much of its look shows. `blend`
//!   and a word such as `multiply` say how its color mixes with what is below, and
//!   `clings` that it only shows where the mask before it is. `inside` and a thickness
//!   make it a layer inside the creature, or `bones` or `muscles` for one that is where those
//!   are, which shows where a stroke with `cuts` (and `ragged`, `wet` or `burnt`, each with how
//!   much, for what the cut looks like) at the end of
//!   its line went that deep. With `stops` after that, a stroke ends at the bones instead of
//!   digging through them. The look of a later mask
//!   lies on top of those of earlier ones. `look #955F57 0.64 0` at the end is what the creature
//!   looks like there: a color, how much it shines from 0 to 1, and how much is left of the
//!   pores. `metal` and a number from 0 to 1 can follow, and then where it goes by itself:
//!   `everywhere`, `folds`, `seams`, `edges`, `bone`, `thin`, `muscle`, `top`, `below` (where the mask before it is) and
//!   `around` (along the edge of that), each with how much, and `patchy`, which
//!   breaks that up into blotches, or makes some all over if there is nothing else.
//!   What is not there is 0. `size`, `contrast`, `blotches` and `seed` say how it spreads there,
//!   and are 0.5 and for the last one 0 if they are not there. `wears` says how deep it wears the
//!   surface off, to show what is inside. `raised` says how far it stands out of the surface and
//!   `light` how much more light it lets into the flesh, both down to -1 for the opposite.
//!   `colorless` and `shineless` leave the color or the shine there as it is. `paint` is a stroke on one: the name of the mask,
//!   the width, and how much paint, which is negative if it wiped paint off. `tip` after that is
//!   how the brush touches down: the shape of its stamp, and `hard`, `apart`, `turned`, `sized`,
//!   `strewn` and `fading` where they are not as in a plain round one, such as
//!   `paint mud 0.02 1 tip splatter apart 1.2 turned 1 seed 4711`. `seed` picks one of the many
//!   ways to be random, and `flipped` makes it a mirror image.
//!   At the end of the line of any stroke, `slider` and the name of a slider of the creature
//!   say that the stroke comes and goes with it: `crease 0.004 0.5 slider wrinkled`.
//!   Before that, `bones` says that it is on the bones inside of the flesh and not on the skin.
//! - `hair` is a lock of hair: how thick it is from its middle, how much hair is in it from 0
//!   to 1, the point where it is rooted, and then `along` with where it goes from there. That
//!   is measured the way the bone lies: to its side, along it, and to its front.
//!   After that, `look` tells what the hairs are like, if they are not plain brown ones. All its
//!   numbers go from 0 to 1, and what it does not name is 0: `look wave 0.5 tight 0.4 clump 0.3
//!   frizz 0.1 stray 0.2 fur 1 root 0.01 0.005 0.02 tip 0.2 0.05 0.4`. The colors are red, green and
//!   blue, in linear light.
//! - `feathers` is a row of them: how wide each is from its shaft, how closed it is from 0 for
//!   fluff to 1 for a blade, and the points of the line that their roots are on. Then `row` with
//!   how many there are, and two for each point: which way a feather there goes, as long as it
//!   is, and which way its flat side looks. They are measured as for `hair`. The first and the
//!   last point count, and the feathers between them share the turn.
//! - `lift` goes on with the same stroke elsewhere, where the brush left the flesh.
//! - `bone` and `spline` tell where the points of a limb were, as its `points` in the
//!   creature's file. Bones go by the number of a point, so when the file has gained
//!   or lost points since, this tells which bone is which.
//!
//! What a creature has no limb for stays in the file, and so does any line that
//! makes no sense. Comments, order and spacing stay as someone wrote them, and only lines
//! that say something new are written anew. See [`section`].
//!
//! All of this used to be in a `.carve` file next to the creature. If a creature has no
//! `carving` block, that file is read instead, and the next save makes them one. The old
//! file is left alone.

use crate::body::{is_limb, joint_name, place, steps};
use crate::{Body, LoadError, Notice};
use flesh_kernel::{
    Anchor, Armature, Brush, Coords, FatKind, FeatherRow, Finish, Floor, Gash, HairLook,
    MOST_FEATHERS, Move, PaintBlend, Places, Quat, Quill, Recipe, Scar, Spread, Stamp, Stance, Tip,
    Vec2, Vec3, Within,
};
use flesh_syntax::{LineCol, Num};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::iter::Peekable;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::{fs, io};

/// Comes before the path of a lock of hair.
const ALONG: &str = "along ";
/// Comes before how many feathers are in a row, and how they lie.
const ROW: &str = "row ";
/// Comes before what its hairs are like.
const LOOK: &str = "look ";

pub(crate) mod section;

use section::{Entry, Kind, Layout, Section, Written};

/// What comes before the name of the slider that a stroke belongs to.
const ON_SLIDER: &str = "slider";

/// What comes after the numbers of a stroke that is on the bones and not on the skin.
const IN_BONE: &str = "bones";

/// Comes before how hard the pen pressed at a point.
const PRESS: &str = "press";

/// Before the numbers that a point brings to a brush of its own.
const WITH: &str = "with";

/// Says of a stroke that it is narrower where the pen pressed less.
const TAPERS: &str = "tapers";
/// What a look does besides its color and shine.
const RAISED: &str = "raised";
const LIGHT: &str = "light";
/// What a look leaves as it is.
const KEEPS_COLOR: &str = "colorless";
const KEEPS_SHINE: &str = "shineless";
/// Before how a brush for paint touches down.
const TIP: &str = "tip";
const SEED: &str = "seed";
const FLIPPED: &str = "flipped";

/// Says of an `edge` that it hardly cuts into what bulges beside it.
const SPARES: &str = "spares";

/// Says of a stroke that clay slopes down to the thin limbs that it only crosses.
const EASES: &str = "eases";

/// Ends the line of a stroke that opens the skin.
const CUTS: &str = "cuts";
/// Says of a stroke that it ends at the bones.
const STOPS: &str = "stops";

/// Layers inside that have the shape of these.
const BONES: &str = "bones";
const MUSCLES: &str = "muscles";

/// Stands for the pose of a key where everything is at rest.
const AT_REST: &str = "rest";
/// Before the parts that a key says something about, if that is not everything.
const ONLY: &str = "only";

/// How long a move is that has keys, but no line of its own.
const SOME_FRAMES: u32 = 48;

/// What was done to a creature on top of shaping it.
#[derive(Clone, Debug, Default)]
pub struct Carving {
    /// Whether what is done on one side happens on the other too.
    pub mirror: bool,
    /// How joints are turned from rest, by name, starting from the root.
    pub turns: Vec<(String, Quat)>,
    /// How far limbs have glided over the body, in meters, by their first joint. See
    /// [`Pose::glide`](flesh_kernel::Pose::glide).
    pub glides: Vec<(String, Vec2)>,
    /// How long bones are, relative to rest, by the joint they lead to.
    pub stretches: Vec<(String, f32)>,
    /// Joints that are forced past their limits.
    pub broken: Vec<String>,
    /// Joints that stay where they are while others are pulled.
    pub pins: Vec<String>,
    /// How far the whole body has moved from where it is at rest.
    pub shift: Vec3,
    /// What it stands on, unless that was never settled.
    pub floor: Option<Floor>,
    /// How far jaws and eyes are open that are not at rest, by the name of the head or eye.
    pub openings: Vec<(String, f32)>,
    /// How much of each expression there is on the left and on the right, by name.
    pub expressions: Vec<(String, [f32; 2])>,
    /// What the creature does, from key pose to key pose, in the artist's order.
    pub moves: Vec<Move>,
    /// The masks, in the artist's order. Their paint is in the strokes.
    pub masks: Vec<MaskLabel>,
    /// One entry per stroke, with a scar for each stretch between lifts.
    pub strokes: Vec<Vec<Scar>>,
}

impl Carving {
    /// The pose in it.
    pub fn stance(&self) -> Stance {
        Stance {
            turns: self.turns.clone(),
            glides: self.glides.clone(),
            stretches: self.stretches.clone(),
            broken: self.broken.clone(),
            pins: self.pins.clone(),
            shift: self.shift,
            openings: self.openings.clone(),
            expressions: self.expressions.clone(),
            only: None,
        }
    }

    /// Nothing but this pose.
    pub fn posed(stance: Stance) -> Self {
        Self {
            turns: stance.turns,
            glides: stance.glides,
            stretches: stance.stretches,
            broken: stance.broken,
            pins: stance.pins,
            shift: stance.shift,
            openings: stance.openings,
            expressions: stance.expressions,
            ..Self::default()
        }
    }
}

/// A mask that the artist has made.
///
/// Those with a look are the paint layers of the creature: a later one lies on top.
#[derive(Clone, Debug, PartialEq)]
pub struct MaskLabel {
    pub name: Arc<str>,
    /// Whether it comes out as a texture.
    pub exports: bool,
    /// What the creature looks like where it is painted, if it changes that.
    pub finish: Option<Finish>,
    /// How much of its look shows, from 0 to 100.
    pub strength: u8,
    /// How the color of its look mixes with what is below.
    pub blend: PaintBlend,
    /// Whether it only shows where the one below it is.
    pub clings: bool,
    /// Whether its look is left out altogether.
    pub is_hidden: bool,
    /// Whether it is safe from brushes and other changes.
    pub is_locked: bool,
    /// Where it is if it is no mask, but a layer inside the creature that shows in cuts. A later
    /// one is closer to the surface.
    pub inside: Option<Within>,
    /// What kind of fat there is where it is painted, if any.
    pub fat: Option<FatKind>,
}

impl MaskLabel {
    /// Whether its look goes by where the mask below it is.
    pub fn follows(&self) -> bool {
        let goes = |finish: Finish| finish.places.below > 0 || finish.places.around > 0;
        self.inside.is_none()
            && self
                .finish
                .is_some_and(|finish| self.clings || goes(finish))
    }

    /// One without any look, which comes out as a texture.
    pub fn new(name: impl Into<Arc<str>>) -> Self {
        Self {
            name: name.into(),
            exports: true,
            finish: None,
            strength: 100,
            blend: PaintBlend::Normal,
            clings: false,
            is_hidden: false,
            is_locked: false,
            inside: None,
            fat: None,
        }
    }

    /// The name of the mask that says which clay keeps its shape when the creature moves.
    pub const SOLID: &str = "solid";

    /// Whether it is that one.
    pub fn is_solid(&self) -> bool {
        *self.name == *Self::SOLID
    }

    /// What a mask can be called that is as close as possible to `text`. It goes in the
    /// names of files. `None` if nothing is left of it.
    pub fn name_from(text: &str) -> Option<String> {
        let words = text.split_whitespace().collect::<Vec<_>>().join("_");
        let fits = |c: &char| c.is_alphanumeric() || matches!(c, '_' | '-');
        let name: String = words.chars().filter(fits).take(40).collect();
        name.contains(char::is_alphanumeric).then_some(name)
    }
}

/// The `carving` block of a creature's file.
#[derive(Clone)]
pub(crate) struct Carved {
    /// The block as it is in the file, or as it would be if it came from an older one.
    kept: String,
    /// What the older file held that this came from, until it is in the creature's file.
    older: Option<String>,
    /// Whether there is such a file next to the creature, which must not be read again.
    is_outdated: bool,
    layout: Layout,
    opened: Carving,
    /// What belongs to limbs that the creature does not have.
    lost: Carving,
    /// Those limbs, as far as the file tells where their points were.
    limbs: Limbs,
    /// Every limb that the file mentions and the creature does not have.
    missing: BTreeSet<String>,
    notices: Vec<Notice>,
}

type Limbs = BTreeMap<String, Limb>;

/// The points of a limb, relative to where it grows from.
#[derive(Clone, Debug)]
struct Limb {
    kind: String,
    points: Vec<Vec3>,
}

/// The older kind of file that goes with a creature.
pub(crate) fn older_file(creature: &Path) -> PathBuf {
    creature.with_extension("carve")
}

impl Carved {
    /// Reads what goes with a creature. `rest` is its file without the `section`.
    pub fn open(
        creature: &Path,
        rest: &str,
        section: Option<Section>,
        body: &Body,
    ) -> Result<Self, LoadError> {
        let older = older_file(creature);
        let file = older.display().to_string();
        let text = match fs::read_to_string(&older) {
            Ok(text) => text,
            Err(error) if section.is_some() || error.kind() == io::ErrorKind::NotFound => {
                return Ok(Self::new(creature, rest, section, None, body));
            }
            Err(error) => return Err(LoadError::Read { file, error }),
        };
        if section.is_none() {
            return Ok(Self::new(creature, rest, None, Some(text), body));
        }
        let at = section.as_ref().map_or(1, |section| section.at);
        let mut carved = Self::new(creature, rest, section, None, body);
        let changed = |path: &Path| fs::metadata(path).and_then(|file| file.modified()).ok();
        if changed(&older) > changed(creature) {
            carved.notices.push(Notice {
                file: creature.display().to_string(),
                position: LineCol {
                    line: at,
                    column: 1,
                },
                message: format!(
                    "{file} is newer, but it is not read because this file has a `carving` \
                     block. To use that file, delete the block"
                ),
            });
        }
        Ok(carved)
    }

    /// Goes on from texts that are not in the file. `older` is what the older kind of file
    /// holds that they come from, if there is one.
    pub fn restore(
        creature: &Path,
        rest: &str,
        text: &str,
        older: Option<String>,
        body: &Body,
    ) -> Self {
        let is_there = !text.trim().is_empty();
        let section = is_there.then(|| Section::from_carve_file(text, rest));
        Self {
            older,
            ..Self::new(creature, rest, section, None, body)
        }
    }

    pub fn new(
        creature: &Path,
        rest: &str,
        section: Option<Section>,
        older: Option<String>,
        body: &Body,
    ) -> Self {
        let older_file = older_file(creature);
        let file = match older {
            Some(_) => &older_file,
            None => creature,
        };
        let file = file.display().to_string();
        let is_outdated = older.is_some() || older_file.exists();
        let from_older = |text: &String| Section::from_carve_file(text, rest);
        let section = section.or_else(|| older.as_ref().map(from_older));
        let at = section.as_ref().map_or(1, |section| section.at);
        let kept = section.as_ref().map(|section| section.text(rest));
        let Contents {
            mut carving,
            mut limbs,
            written,
            tail,
            mut notices,
            recipes: _,
        } = read(section.as_ref().map_or(&[], |s| &s.lines), &file);
        let layout = section.map(|section| {
            if !section.is_closed {
                let message = "expected `}` to close the `carving` block that opens here, so it \
                               was read up to the next creature or the end of the file";
                notices.push(notice(&file, at, message));
            }
            section.layout(written, tail)
        });

        let now = limbs_of(body);
        let plates = body.armature.iter().flat_map(Armature::plates);
        let plates: BTreeSet<&str> = plates.map(|plate| &*plate.name).collect();
        let missing: BTreeSet<_> = names(&carving)
            .filter(|name| !now.contains_key(*name) && !plates.contains(name))
            .map(str::to_owned)
            .collect();
        for (name, limb) in &now {
            if let Some(old) = limbs.get(name)
                && (old.kind != limb.kind || old.points.len() != limb.points.len())
                && !Renumbering::new(name, old, limb).apply(&mut carving)
            {
                let message = format!("`{name}` got shorter, so the scars on its end are gone");
                notices.push(notice(&file, at, message));
            }
        }
        limbs.retain(|name, _| missing.contains(name));

        let is_lost = |joint: &str| missing.contains(limb_of(joint));
        let (lost_turns, turns) = carving.turns.into_iter().partition(|(j, _)| is_lost(j));
        let (lost_glides, glides) = carving.glides.into_iter().partition(|(j, _)| is_lost(j));
        let (lost_stretches, stretches) =
            carving.stretches.into_iter().partition(|(j, _)| is_lost(j));
        let (lost_broken, broken) = carving.broken.into_iter().partition(|j| is_lost(j));
        let (lost_pins, pins) = carving.pins.into_iter().partition(|j| is_lost(j));
        let opens = |name: &str| {
            let armature = body.armature.as_ref();
            armature.is_some_and(|armature| armature.opens(name))
        };
        let openings = carving.openings.into_iter();
        let (openings, lost_openings) = openings.partition(|(name, _)| opens(name));
        let expresses = |name: &str| {
            let armature = body.armature.as_ref();
            armature.is_some_and(|armature| armature.expression(name).is_some())
        };
        let expressions = carving.expressions.into_iter();
        let (expressions, lost_expressions) = expressions.partition(|(name, _)| expresses(name));
        // A stroke with one foot on the creature stays there.
        let (lost_strokes, strokes) = carving.strokes.into_iter().partition(|stroke| {
            let mut anchors = stroke.iter().flat_map(Scar::points).flatten();
            anchors.all(|anchor| is_lost(&anchor.bone))
        });
        Self {
            kept: kept.unwrap_or_default(),
            older,
            is_outdated,
            layout: layout.unwrap_or_default(),
            opened: Carving {
                mirror: carving.mirror,
                turns,
                glides,
                stretches,
                broken,
                pins,
                shift: carving.shift,
                floor: carving.floor,
                openings,
                expressions,
                // They wait for their limbs without being taken apart.
                moves: carving.moves,
                masks: carving.masks,
                strokes,
            },
            lost: Carving {
                mirror: false,
                turns: lost_turns,
                glides: lost_glides,
                stretches: lost_stretches,
                broken: lost_broken,
                pins: lost_pins,
                shift: Vec3::ZERO,
                floor: None,
                openings: lost_openings,
                expressions: lost_expressions,
                moves: Vec::new(),
                masks: Vec::new(),
                strokes: lost_strokes,
            },
            limbs,
            missing,
            notices,
        }
    }

    /// The older file's text, as long as the creature's file does not have it.
    pub fn older(&self) -> Option<&str> {
        self.older.as_deref()
    }

    /// The whole file, with this `rest` and the block as it was last read or written.
    pub fn after(&self, rest: &str) -> String {
        section::join(rest, &self.kept, self.layout.gap.as_deref())
    }

    /// Has this text for its block from now on.
    pub fn keep(&mut self, text: String) {
        self.kept = text;
    }

    /// The creature's file has it all now. Returns whether some of it came from an older
    /// file.
    pub fn is_saved(&mut self) -> bool {
        self.older.take().is_some()
    }

    pub fn opened(&self) -> &Carving {
        &self.opened
    }

    pub fn notices(&self) -> &[Notice] {
        &self.notices
    }

    /// The older file has this text now, if it is still needed.
    pub fn has_seen(&mut self, text: String) {
        if let Some(older) = &mut self.older {
            *older = text;
        }
    }

    /// Knows as much about the older file as `other` does.
    pub fn stand_in_for(&mut self, other: &Self) {
        self.older.clone_from(&other.older);
        self.is_outdated = other.is_outdated;
    }

    /// Belongs to another creature file from now on. An older file next to that one is not
    /// about this creature.
    pub fn move_to(&mut self, creature: &Path) {
        self.older = None;
        self.is_outdated = older_file(creature).exists();
    }

    /// Whether the file has something for a limb of this name, which the creature
    /// does not have.
    pub fn is_missing(&self, limb: &str) -> bool {
        self.missing.contains(limb)
    }

    /// The block to write, or nothing if there is nothing to put in it. `rest` is the rest
    /// of the file.
    pub fn text(&self, carving: &Carving, body: &Body, rest: &str) -> String {
        let mut limbs = limbs_of(body);
        limbs.extend(self.limbs.clone());
        let used: BTreeSet<&str> = names(carving).chain(names(&self.lost)).collect();
        limbs.retain(|name, _| used.contains(&**name));

        let mut entries = entries_of(carving, &limbs);
        // What waits for its limb goes last, but strokes stay behind the rest.
        let lost = entries_of(&self.lost, &Limbs::new());
        let is_stroke = |entry: &Entry| entry.kind == Kind::Stroke;
        let start = |entries: &[Entry]| entries.iter().position(is_stroke);
        let at = start(&entries).unwrap_or(entries.len());
        let lost_strokes = start(&lost).unwrap_or(lost.len());
        entries.extend_from_slice(&lost[lost_strokes..]);
        entries.splice(at..at, lost[..lost_strokes].iter().cloned());
        self.layout.text(&entries, rest, self.is_outdated)
    }
}

/// Everything there is to write, in order.
fn entries_of(carving: &Carving, limbs: &Limbs) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut set = |text: String| {
        let kind = Kind::Setting(key(&text));
        entries.push(Entry { kind, text });
    };
    if carving.mirror {
        set("mirror on".to_owned());
    }
    for (name, limb) in limbs {
        let mut text = format!("{} {name}", limb.kind);
        for point in &limb.points {
            text += &format!(" {}", tuple(*point, 1e4));
        }
        set(text);
    }
    pose_lines(carving, &mut set);
    for it in &carving.moves {
        let loops = if it.loops { " loop" } else { "" };
        set(format!("action {} {}{loops}", it.name, it.frames));
        for key in it.keys() {
            let start = format!("at {} {}", it.name, key.frame);
            let mut is_rest = true;
            if let Some(only) = &key.stance.only {
                is_rest = false;
                if only.body {
                    set(format!("{start} {ONLY} body"));
                }
                for part in &only.face {
                    set(format!("{start} {ONLY} face {part}"));
                }
            }
            pose_lines(&Carving::posed(key.stance.clone()), &mut |line| {
                is_rest = false;
                set(format!("{start} {line}"));
            });
            if is_rest {
                set(format!("{start} {AT_REST}"));
            }
        }
    }
    for mask in &carving.masks {
        let mut text = format!("mask {}", mask.name);
        let words = [
            (!mask.exports, " kept"),
            (mask.is_hidden, " hidden"),
            (mask.is_locked, " locked"),
        ];
        for (_, word) in words.iter().filter(|(is_so, _)| *is_so) {
            text += word;
        }
        if mask.strength < 100 {
            let _ = write!(text, " strength {}", f32::from(mask.strength) / 100.0);
        }
        if mask.blend != PaintBlend::Normal {
            let _ = write!(text, " blend {}", mask.blend.word());
        }
        if mask.clings {
            text += " clings";
        }
        if let Some(within) = mask.inside {
            text += " inside ";
            match within {
                Within::Depth(thick) => text += &number(thick, 1e5).to_string(),
                Within::Bones => text += BONES,
                Within::Muscles => text += MUSCLES,
            }
        }
        if let Some(mut fat) = mask.fat {
            text += " fat";
            for (word, field) in FatKind::ALL {
                let _ = write!(text, " {word} {}", number(*field(&mut fat), 1e2));
            }
        }
        entries.push(Entry {
            kind: Kind::Mask,
            text: text + &look(mask.finish),
        });
    }
    let mut recipes: Vec<&Arc<Recipe>> = Vec::new();
    for recipe in carving.strokes.iter().flatten().filter_map(Scar::recipe) {
        if !recipes.iter().any(|known| known.name() == recipe.name()) {
            recipes.push(recipe);
        }
    }
    for recipe in recipes {
        let text = recipe_text(recipe);
        let kind = Kind::Setting(key(&text));
        entries.push(Entry { kind, text });
    }
    let strokes = carving.strokes.iter().map(|stroke| Entry {
        kind: Kind::Stroke,
        text: stroke_text(stroke),
    });
    entries.extend(strokes.filter(|entry| !entry.text.is_empty()));
    entries
}

/// The lines for everything that makes a pose.
fn pose_lines(carving: &Carving, set: &mut impl FnMut(String)) {
    for (joint, turn) in &carving.turns {
        // Both signs are the same rotation, and one of them is the short way.
        let turn = if turn.w < 0.0 { -*turn } else { *turn };
        let turn = tuple(turn.to_scaled_axis() * 1f32.to_degrees(), 1e2);
        if turn != "(0, 0, 0)" {
            set(format!("turn {joint} {turn}"));
        }
    }
    for (joint, by) in &carving.glides {
        let [along, around] = by.to_array().map(|x| number(x, 1e4));
        set(format!("glide {joint} {along} {around}"));
    }
    for (joint, long) in &carving.stretches {
        let long = number(*long, 1e4);
        if long.value != 1.0 {
            set(format!("stretch {joint} {long}"));
        }
    }
    for joint in &carving.broken {
        set(format!("broken {joint}"));
    }
    for joint in &carving.pins {
        set(format!("pin {joint}"));
    }
    let shift = tuple(carving.shift, 1e4);
    if shift != "(0, 0, 0)" {
        set(format!("shift {shift}"));
    }
    if let Some(floor) = carving.floor {
        let mut text = format!("floor {}", number(floor.height, 1e4));
        let tilt = floor.tilt.map(|tilt| number(tilt.to_degrees(), 1e2));
        if tilt.iter().any(|tilt| tilt.value != 0.0) {
            text += &format!(" {} {}", tilt[0], tilt[1]);
        }
        set(text);
    }
    for (name, to) in &carving.openings {
        set(format!("open {name} {}", number(*to, 1e3)));
    }
    for (name, sides) in &carving.expressions {
        let [left, right] = sides.map(|share| number(share, 1e3));
        let mut text = format!("express {name} {left}");
        if left != right {
            text += &format!(" {right}");
        }
        set(text);
    }
}

/// What goes at the end of the line about a mask with a look of its own.
fn look(finish: Option<Finish>) -> String {
    finish.map_or(String::new(), |mut finish| {
        let [r, g, b] = finish.color;
        let [shine, pores] = [finish.shine, finish.pores].map(|v| f32::from(v) / 100.0);
        let mut text = format!(" look #{r:02X}{g:02X}{b:02X} {shine} {pores}");
        let places = Places::ALL.map(|(word, field)| (word, *field(&mut finish.places)));
        let own = [("metal", finish.metal), ("wears", finish.wears)];
        let own = own.into_iter().chain(places).map(|it| (it, 0));
        let usual = Spread::ALL.map(|(word, field)| {
            let now = *field(&mut finish.spread);
            ((word, now), *field(&mut Spread::default()))
        });
        for ((word, much), usual) in own.chain(usual) {
            if much != usual {
                let _ = write!(text, " {word} {}", f32::from(much) / 100.0);
            }
        }
        for (word, much) in [(RAISED, finish.raised), (LIGHT, finish.light)] {
            if much != 0 {
                let _ = write!(text, " {word} {}", f32::from(much) / 100.0);
            }
        }
        for (word, keeps) in [
            (KEEPS_COLOR, finish.keeps_color),
            (KEEPS_SHINE, finish.keeps_shine),
        ] {
            if keeps {
                let _ = write!(text, " {word}");
            }
        }
        text
    })
}

/// Strokes as a `carving` block, to go below a creature that has none.
pub(crate) fn block_of(strokes: Vec<Vec<Scar>>) -> String {
    let carving = Carving {
        strokes,
        ..Carving::default()
    };
    let lines: Vec<_> = entries_of(&carving, &Limbs::new())
        .iter()
        .flat_map(|entry| entry.text.lines())
        .map(|line| format!("  {line}\n"))
        .collect();
    match lines.is_empty() {
        true => String::new(),
        false => format!("\ncarving {{\n{}}}\n", lines.concat()),
    }
}

/// The strokes in the text of a file that was not opened as a creature.
pub(crate) fn strokes_in(text: &str) -> Vec<Vec<Scar>> {
    let section = section::split(text).map(|(_, section)| section);
    let lines = section.map_or(Vec::new(), |section| section.lines);
    read(&lines, "").carving.strokes
}

/// What a line is about. There is one line about each such thing.
fn key(line: &str) -> String {
    let mut words = line.split_whitespace();
    let word = words.next().unwrap_or_default();
    let name = words.next().unwrap_or_default();
    match word {
        "mirror" | "shift" | "floor" => word.to_owned(),
        "at" => {
            let mut rest = line.splitn(4, ' ').skip(2);
            let frame = rest.next().unwrap_or_default();
            format!("at {name} {frame} {}", key(rest.next().unwrap_or_default()))
        }
        ONLY => line.to_owned(),
        // One can become the other.
        word if is_limb(word) => format!("limb {name}"),
        "brush" => format!("brush {}", name.trim_end_matches(':')),
        _ => format!("{word} {name}"),
    }
}

/// A brush and what it does, in one line.
fn recipe_text(recipe: &Recipe) -> String {
    let names = recipe.names().join(" ");
    let names = if names.is_empty() {
        names
    } else {
        format!(" {names}")
    };
    let formulas = recipe.text().replace('\n', "; ");
    format!("brush {}{names}: {formulas}", recipe.name())
}

fn read_recipe(rest: &str) -> Option<Recipe> {
    let (names, formulas) = rest.split_once(':')?;
    let mut names = names.split_whitespace();
    let name = names.next()?;
    Recipe::new(
        name,
        &formulas.replace(';', "\n"),
        &names.collect::<Vec<_>>(),
    )
    .ok()
}

/// A stroke with its points, which start with a space.
fn stroke_text(stroke: &[Scar]) -> String {
    let mut text = String::new();
    for (i, scar) in stroke.iter().filter(|scar| scar.is_visible()).enumerate() {
        let brush = scar.brush();
        text += match brush {
            _ if i > 0 => "lift",
            None => "scar",
            Some((brush, _)) => word_for(brush),
        };
        if let (0, Some(recipe)) = (i, scar.recipe()) {
            let _ = write!(text, " {}", recipe.name());
            if let Some(mask) = scar.mask() {
                let _ = write!(text, " mask {mask}");
            }
        } else if let (0, Some(mask)) = (i, scar.mask()) {
            let _ = write!(text, " {mask}");
        }
        if scar.is_flipped() {
            let _ = write!(text, " {FLIPPED}");
        }
        let _ = write!(text, " {}", number(scar.width(), 1e5));
        if let Some((_, strength)) = brush {
            let _ = write!(text, " {}", number(strength, 1e3));
            if let Some(girth) = scar.girth() {
                let _ = write!(text, " {}", number(girth, 1e5));
            }
        }
        if i == 0 && scar.is_in_bone() {
            let _ = write!(text, " {IN_BONE}");
        }
        let mut tip = scar.tip();
        if tip != Tip::default() {
            let _ = write!(text, " {TIP} {}", tip.stamp.word());
            let plain = Tip::default();
            for (word, field) in Tip::NUMBERS {
                let much = *field(&mut tip);
                if much != *field(&mut plain.clone()) {
                    let _ = write!(text, " {word} {}", f32::from(much) / 100.0);
                }
            }
            if tip.seed > 0 {
                let _ = write!(text, " {SEED} {}", tip.seed);
            }
            if tip.is_flipped {
                let _ = write!(text, " {FLIPPED}");
            }
        }
        if scar.spares() {
            let _ = write!(text, " {SPARES}");
        }
        if scar.eases() {
            let _ = write!(text, " {EASES}");
        }
        if scar.tapers() {
            let _ = write!(text, " {TAPERS}");
        }
        if scar.cuts() {
            let _ = write!(text, " {CUTS}");
            for (word, field) in Gash::ALL {
                let much = *field(&mut scar.gash());
                if much > 0 {
                    let _ = write!(text, " {word} {}", f32::from(much) / 100.0);
                }
            }
        }
        if scar.stops() {
            let _ = write!(text, " {STOPS}");
        }
        if let (0, Some(slider)) = (i, scar.slider()) {
            let _ = write!(text, " {ON_SLIDER} {slider}");
        }
        text += "\n";
        for (i, anchors) in scar.points().iter().enumerate() {
            let _ = write!(text, " {}", point(anchors));
            let press = scar.press(i);
            if press != 1.0 {
                let _ = write!(text, " {PRESS} {}", number(press, 1e2));
            }
            if !scar.numbers(i).is_empty() {
                let _ = write!(text, " {WITH}");
            }
            for more in scar.numbers(i) {
                let _ = write!(text, " {}", number(*more, 1e3));
            }
            text += "\n";
        }
        if let Some(row) = scar.row() {
            let _ = writeln!(text, " {ROW}{}", row_text(row));
        }
        if let Some(hair) = scar.hair() {
            let along: Vec<_> = hair.iter().map(|p| tuple(*p, 1e5)).collect();
            let _ = writeln!(text, " {ALONG}{}", along.join(" "));
        }
        if scar.brush().is_some_and(|(brush, _)| brush.grows())
            && scar.look() != HairLook::default()
        {
            let _ = writeln!(text, " {LOOK}{}", look_text(scar.look()));
        }
    }
    text
}

fn look_text(look: HairLook) -> String {
    let parts = [
        ("wave", look.wave),
        ("tight", look.tight),
        ("clump", look.clump),
        ("frizz", look.frizz),
        ("stray", look.stray),
        ("fur", look.fur),
    ];
    let mut words: Vec<_> = parts
        .iter()
        .filter(|(_, part)| *part != 0.0)
        .map(|(word, part)| format!("{word} {}", number(*part, 1e3)))
        .collect();
    for (word, color) in [("root", look.root), ("tip", look.tip)] {
        let [red, green, blue] = color.to_array().map(|part| number(part, 1e4));
        words.push(format!("{word} {red} {green} {blue}"));
    }
    words.join(" ")
}

fn row_text(row: &FeatherRow) -> String {
    let quills = row.quills.iter().map(|quill| {
        let [way, flat] = [(quill.way, 1e5), (quill.flat, 1e4)].map(|(p, fine)| tuple(p, fine));
        format!(" {way} {flat}")
    });
    format!("{}{}", row.count, quills.collect::<String>())
}

/// `None` if any of it makes no sense.
fn read_row(text: &str) -> Option<FeatherRow> {
    let (count, quills) = text.split_once(' ')?;
    let count = count
        .parse()
        .ok()
        .filter(|n| (1..=MOST_FEATHERS).contains(n))?;
    let quills = read_tuples(quills)?;
    let quills = quills.chunks(2).map(|quill| match quill {
        [way, flat] => Some(Quill {
            way: *way,
            flat: *flat,
        }),
        _ => None,
    });
    Some(FeatherRow {
        count,
        quills: quills.collect::<Option<_>>()?,
    })
}

/// `None` if any of it makes no sense.
fn read_look(text: &str) -> Option<HairLook> {
    let mut look = HairLook {
        tight: 0.0,
        ..HairLook::default()
    };
    let mut words = text.split_whitespace();
    while let Some(word) = words.next() {
        let mut next = || read_number(words.next()?);
        match word {
            "wave" => look.wave = next()?,
            "tight" => look.tight = next()?,
            "clump" => look.clump = next()?,
            "frizz" => look.frizz = next()?,
            "stray" => look.stray = next()?,
            "fur" => look.fur = next()?,
            "root" => look.root = Vec3::new(next()?, next()?, next()?),
            "tip" => look.tip = Vec3::new(next()?, next()?, next()?),
            _ => return None,
        }
    }
    Some(look)
}

/// The limbs of a creature, by name.
fn limbs_of(body: &Body) -> Limbs {
    let mut limbs = Limbs::new();
    for handle in &body.points {
        let limb = limbs.entry(handle.spline.clone()).or_insert_with(|| Limb {
            kind: handle.kind.clone(),
            points: Vec::new(),
        });
        limb.points.push(handle.position - handle.offset);
    }
    limbs
}

fn limb_of(joint: &str) -> &str {
    // Segments of a bone have a number after a slash.
    joint.split(['.', '/']).next().unwrap_or_default()
}

/// Every limb that has a scar or a turned joint, as often as it is mentioned.
fn names(carving: &Carving) -> impl Iterator<Item = &str> {
    let scars = carving.strokes.iter().flatten();
    let bones = scars.flat_map(Scar::points).flatten().map(|a| &*a.bone);
    let joints = carving.turns.iter().map(|(joint, _)| &**joint);
    let glides = carving.glides.iter().map(|(joint, _)| &**joint);
    let stretches = carving.stretches.iter().map(|(joint, _)| &**joint);
    let marked = carving.broken.iter().chain(&carving.pins);
    let keys = carving.moves.iter().flat_map(Move::keys);
    let joints = joints.chain(keys.flat_map(|key| key.stance.joints()));
    let joints = joints.chain(glides).chain(stretches);
    let joints = joints.chain(marked.map(|joint| &**joint));
    joints.chain(bones).map(limb_of)
}

fn number(x: f32, per_unit: f64) -> Num {
    Num::from((f64::from(x) * per_unit).round() / per_unit)
}

fn tuple(v: Vec3, per_unit: f64) -> String {
    let [x, y, z] = v.to_array().map(|x| number(x, per_unit));
    format!("({x}, {y}, {z})")
}

fn point(anchors: &[Anchor]) -> String {
    let share = |anchor: &Anchor| number(100.0 * anchor.weight, 1e1);
    // A share too small to write down is too small to see.
    let kept: Vec<_> = anchors.iter().filter(|a| share(a).value > 0.0).collect();
    let texts = kept.iter().map(|anchor| {
        let Coords {
            t,
            direction,
            height,
        } = anchor.coords;
        let angle = number(direction.x.atan2(direction.z).to_degrees(), 1e2);
        // Straight back can come out as either.
        let angle = if angle.value == -180.0 {
            Num::from(180.0)
        } else {
            angle
        };
        let tilt = direction.y.atan2(direction.x.hypot(direction.z));
        let tilt = number(tilt.to_degrees(), 1e2);
        let mut text = match kept.len() {
            1 => String::new(),
            _ => format!("{}% ", share(anchor)),
        };
        let (t, height) = (number(t, 1e4), number(height, 1e5));
        text += &format!("{} {t} {angle} {height}", anchor.bone);
        if tilt.value != 0.0 {
            text += &format!(" tilt {tilt}");
        }
        text
    });
    texts.collect::<Vec<_>>().join(", ")
}

#[derive(Default)]
struct Contents {
    carving: Carving,
    limbs: Limbs,
    /// What the strokes with brushes of their own do.
    recipes: Vec<Arc<Recipe>>,
    written: Vec<Written>,
    tail: Vec<String>,
    notices: Vec<Notice>,
}

/// A scar that is still being read, and its points.
type Stretch = (Scar, Vec<Pressed>);

/// What holds a point, how hard the pen pressed there, and what else it brings along.
type Pressed = (Vec<Anchor>, f32, Vec<f32>);

const BRUSHES: [Brush; 19] = [
    Brush::Own,
    Brush::Clay,
    Brush::Crease,
    Brush::Smooth,
    Brush::Move,
    Brush::Folds,
    Brush::Edge,
    Brush::Inflate,
    Brush::Bone,
    Brush::Scar,
    Brush::Vein,
    Brush::Flat,
    Brush::Pinch,
    Brush::Trim,
    Brush::Hair,
    Brush::Feathers,
    Brush::Tug,
    Brush::Twist,
    Brush::Swell,
];

fn word_for(brush: Brush) -> &'static str {
    match brush {
        Brush::Clay => "clay",
        Brush::Crease => "crease",
        Brush::Smooth => "smooth",
        Brush::Move => "move",
        Brush::Folds => "folds",
        Brush::Edge => "edge",
        Brush::Inflate => "inflate",
        Brush::Bone => "bony",
        Brush::Scar => "wound",
        Brush::Vein => "vein",
        Brush::Flat => "flat",
        Brush::Pinch => "pinch",
        Brush::Trim => "trim",
        Brush::Tug => "tug",
        Brush::Twist => "twist",
        Brush::Swell => "swell",
        Brush::Paint => "paint",
        Brush::Own => "own",
        Brush::Hair => "hair",
        Brush::Feathers => "feathers",
    }
}

fn notice(file: &str, line: usize, message: impl Into<String>) -> Notice {
    Notice {
        file: file.to_owned(),
        position: LineCol { line, column: 1 },
        message: message.into(),
    }
}

/// How a line that starts with this word looks, if it is a word that means something.
fn example(word: &str) -> Option<String> {
    Some(match word {
        "mirror" => "mirror on".to_owned(),
        "turn" => "turn limb.1 (0, 0, -35.5)".to_owned(),
        "glide" => "glide limb.0 0.03 -0.05".to_owned(),
        "stretch" => "stretch limb.1 1.2".to_owned(),
        "broken" | "pin" => format!("{word} limb.1"),
        "shift" => "shift (0, -0.1, 0)".to_owned(),
        "floor" => "floor -0.1 5 0".to_owned(),
        "open" => "open jaw 0.5".to_owned(),
        "express" => "express snarl 0.5".to_owned(),
        "action" => "action smash 45 loop".to_owned(),
        "at" => "at smash 12 turn limb.1 (0, 0, -35.5)".to_owned(),
        "mask" => "mask glow".to_owned(),
        "paint" => "paint glow 0.02 1".to_owned(),
        "scar" => "scar 0.0065".to_owned(),
        "lift" => "lift 0.02 0.5".to_owned(),
        "brush" => "brush dents: rise = -0.1 * strength * fade(away)".to_owned(),
        "own" => "own dents 0.02 0.5".to_owned(),
        word if is_limb(word) => format!("{word} limb (0, 0, 0) (0, 0.4, 0)"),
        word if BRUSHES.iter().any(|brush| word_for(*brush) == word) => {
            format!("{word} 0.02 0.5")
        }
        _ => return None,
    })
}

/// Reads the lines of a block. How far they are indented is only looked at where a point
/// on a plate could be something else, because the plate is called `clay`.
fn read(lines: &[(usize, String)], file: &str) -> Contents {
    let mut contents = Contents::default();
    let mut strokes: Vec<Vec<Stretch>> = Vec::new();
    // Their order is the artist's, wherever the paint is.
    for (_, line) in lines {
        let code = words_of(line);
        if code.starts_with("mask ") || code.starts_with("brush ") {
            let _ = read_line(&code, &mut contents, &mut strokes);
        }
    }
    let mut waiting: Vec<String> = Vec::new();
    // How far the start of the stroke is indented that goes on in this line.
    let mut stroke: Option<usize> = None;
    // Whether the last start of something made no sense. Its points belong to nothing.
    let mut is_cut_off = false;
    for (number, line) in lines {
        let (code, comment) = line.split_at(line.find("//").unwrap_or(line.len()));
        let (indent, code) = (code.len() - code.trim_start().len(), code.trim());
        let Some(word) = code.split_whitespace().next() else {
            waiting.push(line.clone());
            continue;
        };
        let is_deeper = stroke.is_some_and(|start| indent > start);
        let example = example(word);
        let mut point = match example.is_none() || is_deeper {
            true => read_point(code),
            false => None,
        };
        if stroke.is_some()
            && let (Some(old), Some(stretch)) = (contents.written.last_mut(), last_of(&mut strokes))
            && let Some(point) = point.take()
        {
            stretch.1.push(point);
            old.go_on(&mut waiting, line, comment);
            continue;
        }
        let code = &words_of(code);
        if stroke.is_some()
            && let (Some(old), Some((scar, _))) =
                (contents.written.last_mut(), last_of(&mut strokes))
            && matches!(scar.brush(), Some((Brush::Hair, _)))
            && let Some(along) = code.strip_prefix(ALONG).and_then(read_tuples)
        {
            *scar = scar.with_hair(along.into());
            old.go_on(&mut waiting, line, comment);
            continue;
        }
        if stroke.is_some()
            && let (Some(old), Some((scar, _))) =
                (contents.written.last_mut(), last_of(&mut strokes))
            && matches!(scar.brush(), Some((Brush::Feathers, _)))
            && let Some(row) = code.strip_prefix(ROW).and_then(read_row)
        {
            *scar = scar.with_row(row);
            old.go_on(&mut waiting, line, comment);
            continue;
        }
        if stroke.is_some()
            && let (Some(old), Some((scar, _))) =
                (contents.written.last_mut(), last_of(&mut strokes))
            && (scar.hair().is_some() || scar.row().is_some())
            && let Some(look) = code.strip_prefix(LOOK).and_then(read_look)
        {
            *scar = scar.with_look(look);
            old.go_on(&mut waiting, line, comment);
            continue;
        }
        let is_lift = word == "lift";
        let count = strokes.len();
        let is_read = (!is_lift || stroke.is_some())
            && example.is_some()
            && read_line(code, &mut contents, &mut strokes).is_some();
        if is_read {
            if is_lift {
                if let Some(old) = contents.written.last_mut() {
                    old.go_on(&mut waiting, line, comment);
                }
                continue;
            }
            let entry = if strokes.len() > count {
                stroke = Some(indent);
                Entry {
                    kind: Kind::Stroke,
                    text: String::new(),
                }
            } else {
                stroke = None;
                // What the app would write for this line alone.
                let mut alone = Contents::default();
                read_line(code, &mut alone, &mut Vec::new());
                // A key brings the start of its move along.
                let entry = entries_of(&alone.carving, &alone.limbs).pop();
                let recipe = alone.recipes.pop().map(|recipe| {
                    let text = recipe_text(&recipe);
                    let kind = Kind::Setting(key(&text));
                    Entry { kind, text }
                });
                let entry = entry.or(recipe);
                entry.unwrap_or_else(|| Entry {
                    kind: Kind::Setting(key(code)),
                    text: String::new(),
                })
            };
            is_cut_off = false;
            contents.written.push(Written {
                at: *number,
                entry,
                before: std::mem::take(&mut waiting),
                lines: vec![line.clone()],
                note: comment.trim_end().to_owned(),
                extra: Vec::new(),
            });
            continue;
        }
        // One word on the start of a stroke that makes no sense is enough.
        if !is_cut_off || point.is_none() && !is_lift {
            let message = match example {
                _ if point.is_some() => {
                    format!("`{code}` is a point, but there is no stroke above it")
                }
                Some(example) => format!(
                    "cannot make sense of `{code}`. It should look like `{example}`. It stays \
                     in the file and does nothing"
                ),
                None => {
                    format!("cannot make sense of `{code}`. It stays in the file and does nothing")
                }
            };
            contents.notices.push(notice(file, *number, message));
        }
        let is_point = is_deeper || word.contains(['.', '%']);
        if let Some(old) = contents.written.last_mut()
            && stroke.is_some()
            && is_point
            && !is_lift
        {
            old.go_on(&mut waiting, line, line);
        } else {
            waiting.push(line.clone());
            stroke = None;
            is_cut_off = true;
        }
    }
    contents.tail = waiting;

    let mut strokes = strokes.into_iter().map(|stroke| {
        let scars = stroke.into_iter();
        let scars = scars.map(|(mut scar, points)| {
            for (anchors, press, numbers) in points {
                scar.extend_with(anchors, press, &numbers);
            }
            scar
        });
        scars.filter(Scar::is_visible).collect::<Vec<_>>()
    });
    // Whatever shows nothing stays as it is, in front of the next thing.
    let mut waiting = Vec::new();
    for mut old in std::mem::take(&mut contents.written) {
        old.before.splice(0..0, std::mem::take(&mut waiting));
        if old.entry.kind == Kind::Stroke {
            let stroke = strokes.next().unwrap_or_default();
            old.entry.text = stroke_text(&stroke);
            if stroke.is_empty() {
                let message = "this stroke has too few points under it to show. It stays in \
                               the file";
                contents.notices.push(notice(file, old.at, message));
                waiting = old.before;
                waiting.append(&mut old.lines);
                continue;
            }
            contents.carving.strokes.push(stroke);
        }
        contents.written.push(old);
    }
    contents.tail.splice(0..0, waiting);
    contents
}

/// A line without its comment, and with one space between words.
fn words_of(line: &str) -> String {
    let code = line.split("//").next().unwrap_or_default();
    code.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn last_of(strokes: &mut [Vec<Stretch>]) -> Option<&mut Stretch> {
    strokes.last_mut()?.last_mut()
}

impl Written {
    /// Has one more line, after those that are `waiting`. `extra` is what to keep of it if
    /// the stroke is written anew.
    fn go_on(&mut self, waiting: &mut Vec<String>, line: &str, extra: &str) {
        let is_text = |line: &&String| !line.trim().is_empty();
        self.extra.extend(waiting.iter().filter(is_text).cloned());
        self.lines.append(waiting);
        self.lines.push(line.to_owned());
        if !extra.trim().is_empty() {
            self.extra.push(extra.to_owned());
        }
    }
}

/// Reads what a cut looks like.
fn read_gash(text: &str) -> Option<Gash> {
    let mut gash = Gash::default();
    let mut words = text.split_whitespace();
    while let Some(word) = words.next() {
        let much = read_number(words.next()?).filter(|much| (0.0..=1.0).contains(much))?;
        let (_, field) = Gash::ALL.iter().find(|(name, _)| *name == word)?;
        *field(&mut gash) = (100.0 * much).round() as u8;
    }
    Some(gash)
}

/// Reads how a brush for paint touches down.
fn read_tip(text: &str) -> Option<Tip> {
    let mut words = text.split_whitespace();
    let mut tip = Tip {
        stamp: Stamp::from_word(words.next()?)?,
        ..Tip::default()
    };
    while let Some(word) = words.next() {
        match word {
            FLIPPED => tip.is_flipped = true,
            SEED => tip.seed = words.next()?.parse().ok()?,
            _ => {
                let most = f32::from(u8::MAX) / 100.0;
                let much = read_number(words.next()?).filter(|much| (0.0..=most).contains(much))?;
                let (_, field) = Tip::NUMBERS.iter().find(|(name, _)| *name == word)?;
                *field(&mut tip) = (100.0 * much).round() as u8;
            }
        }
    }
    Some(tip)
}

/// Reads anything but a point.
fn read_line(line: &str, contents: &mut Contents, strokes: &mut Vec<Vec<Stretch>>) -> Option<()> {
    // A mask or a limb can have that name too.
    let first = line.split(' ').next().unwrap_or_default();
    let is_brush = BRUSHES.iter().any(|brush| word_for(*brush) == first);
    let is_stroke = is_brush || matches!(first, "scar" | "paint");
    let on_slider = line.rsplit_once(&format!(" {ON_SLIDER} "));
    let on_slider = on_slider.filter(|(_, name)| is_stroke && !name.contains(' '));
    if let Some((line, slider)) = on_slider {
        let count = strokes.len();
        read_line(line, contents, strokes)?;
        // Only a stroke can go with a slider.
        let [(scar, _)] = strokes.get_mut(count)?.as_mut_slice() else {
            return None;
        };
        *scar = scar.on_slider(Some(slider.into()));
        return Some(());
    }
    let on_bones = line.strip_suffix(IN_BONE).filter(|_| is_brush);
    if let Some(line) = on_bones.and_then(|line| line.strip_suffix(' ')) {
        let count = strokes.len();
        read_line(line, contents, strokes)?;
        let [(scar, _)] = strokes.get_mut(count)?.as_mut_slice() else {
            return None;
        };
        *scar = scar.put_in_bone(true);
        return Some(());
    }
    let can_cut = is_stroke || first == "lift";
    let plain = line
        .strip_suffix(STOPS)
        .and_then(|line| line.strip_suffix(' '));
    if let Some(line) = plain.filter(|line| can_cut && line.contains(' ')) {
        read_line(line, contents, strokes)?;
        let (scar, _) = last_of(strokes)?;
        *scar = scar.with_stop(true);
        return Some(());
    }
    if let Some((line, gash)) = line.rsplit_once(&format!(" {CUTS} ")).filter(|_| can_cut) {
        let gash = read_gash(gash)?;
        read_line(&format!("{line} {CUTS}"), contents, strokes)?;
        let (scar, _) = last_of(strokes)?;
        *scar = scar.with_gash(gash);
        return Some(());
    }
    for word in [CUTS, TAPERS, EASES, SPARES] {
        let plain = line.strip_suffix(word);
        let plain = plain.and_then(|line| line.strip_suffix(' '));
        let plain = plain.filter(|line| (is_stroke || first == "lift") && line.contains(' '));
        let Some(line) = plain else {
            continue;
        };
        read_line(line, contents, strokes)?;
        let (scar, _) = last_of(strokes)?;
        *scar = match word {
            CUTS => scar.with_cut(true),
            EASES => scar.with_ease(true),
            SPARES => scar.with_spares(true),
            _ => scar.with_taper(true),
        };
        return Some(());
    }
    let tip = line.rsplit_once(&format!(" {TIP} "));
    let tip = tip.filter(|_| matches!(first, "paint" | "lift"));
    // A mask can have that name too.
    if let Some((line, tip)) = tip.and_then(|(line, tip)| Some((line, read_tip(tip)?))) {
        read_line(line, contents, strokes)?;
        let (scar, _) = last_of(strokes)?;
        *scar = scar.with_tip(tip);
        return Some(());
    }
    let (word, rest) = line.split_once(' ')?;
    match word {
        "brush" => {
            let recipe = Arc::new(read_recipe(rest)?);
            contents
                .recipes
                .retain(|known| known.name() != recipe.name());
            contents.recipes.push(recipe);
        }
        "own" => {
            let mut words = rest.split_whitespace().peekable();
            let name = words.next()?;
            let recipe = contents
                .recipes
                .iter()
                .find(|recipe| **recipe.name() == *name)?;
            let recipe = recipe.clone();
            let mask = match words.next_if_eq(&"mask") {
                Some(_) => Some(
                    label(&mut contents.carving.masks, words.next()?)?
                        .name
                        .clone(),
                ),
                None => None,
            };
            let is_flipped = words.next_if_eq(&FLIPPED).is_some();
            let mut numbers = words.map(read_number);
            let width = numbers.next()?.filter(|width| *width > 0.0)?;
            let strength = numbers.next()??.clamp(-1.0, 1.0);
            let girth = read_girth(&mut numbers)?;
            let scar = Scar::own(recipe, width, strength)
                .with_flip(is_flipped)
                .with_girth(girth);
            let scar = match mask {
                Some(mask) => scar.on_mask(mask),
                None => scar,
            };
            strokes.push(vec![(scar, Vec::new())]);
        }
        "scar" | "lift" => {
            let flipped = rest.strip_prefix(FLIPPED).filter(|_| word == "lift");
            let rest = flipped.unwrap_or(rest);
            let mut numbers = rest.split_whitespace().map(read_number);
            let width = numbers.next()?.filter(|width| *width > 0.0)?;
            let scar = if word == "scar" {
                if numbers.next().is_some() {
                    return None;
                }
                strokes.push(Vec::new());
                Scar::new(width)
            } else {
                let (first, _) = strokes.last()?.first()?;
                let strength = numbers.next();
                let girth = read_girth(&mut numbers)?;
                let scar = match (first.brush(), strength) {
                    (Some((Brush::Paint, _)), Some(strength)) => {
                        Scar::painting(first.mask()?.clone(), width, strength?)
                    }
                    (Some((Brush::Own, _)), Some(strength)) => {
                        let scar = Scar::own(first.recipe()?.clone(), width, strength?);
                        let scar = scar.with_flip(flipped.is_some());
                        match first.mask() {
                            Some(mask) => scar.on_mask(mask.clone()),
                            None => scar,
                        }
                    }
                    (Some((brush, _)), Some(strength)) => Scar::sculpting(brush, width, strength?),
                    (None, None) => Scar::new(width),
                    _ => return None,
                };
                scar.with_girth(girth)
                    .with_spares(false)
                    .with_ease(false)
                    .on_slider(first.slider().cloned())
                    .put_in_bone(first.is_in_bone())
            };
            strokes.last_mut()?.push((scar, Vec::new()));
        }
        "paint" => {
            let mut words = rest.split_whitespace();
            let name = words.next()?;
            let mut numbers = words.map(read_number);
            let mut next = || numbers.next()?;
            let (width, strength) = (next()?, next()?.clamp(-1.0, 1.0));
            let girth = read_girth(&mut numbers)?;
            if width <= 0.0 {
                return None;
            }
            let masks = &mut contents.carving.masks;
            let name = label(masks, name)?.name.clone();
            let scar = Scar::painting(name, width, strength).with_girth(girth);
            strokes.push(vec![(scar, Vec::new())]);
        }
        "mask" => {
            let mut words = rest.split_whitespace().peekable();
            let name = words.next()?;
            let exports = words.next_if_eq(&"kept").is_none();
            let is_hidden = words.next_if_eq(&"hidden").is_some();
            let is_locked = words.next_if_eq(&"locked").is_some();
            let strength = match words.next_if_eq(&"strength") {
                Some(_) => read_number(words.next()?)?.clamp(0.0, 1.0),
                None => 1.0,
            };
            let blend = match words.next_if_eq(&"blend") {
                Some(_) => PaintBlend::from_word(words.next()?)?,
                None => PaintBlend::Normal,
            };
            let clings = words.next_if_eq(&"clings").is_some();
            let inside = match words.next_if_eq(&"inside") {
                Some(_) => Some(match words.next()? {
                    BONES => Within::Bones,
                    MUSCLES => Within::Muscles,
                    thick => Within::Depth(read_number(thick)?.max(0.0)),
                }),
                None => None,
            };
            let fat = match words.next_if_eq(&"fat") {
                Some(_) => Some(read_fat(&mut words)?),
                None => None,
            };
            let finish = match words.next() {
                None => None,
                Some("look") => Some(read_finish(&mut words)?),
                Some(_) => return None,
            };
            if words.next().is_some() {
                return None;
            }
            let label = label(&mut contents.carving.masks, name)?;
            *label = MaskLabel {
                name: label.name.clone(),
                exports,
                finish,
                strength: (100.0 * strength).round() as u8,
                blend,
                clings,
                is_hidden,
                is_locked,
                inside,
                fat,
            };
        }
        "action" => {
            let mut words = rest.split(' ');
            let (name, frames) = (words.next()?, words.next()?.parse().ok()?);
            let loops = match (words.next(), words.next()) {
                (None, _) => false,
                (Some("loop"), None) => true,
                _ => return None,
            };
            if frames == 0 || frames > Move::LONGEST {
                return None;
            }
            let it = action(&mut contents.carving.moves, name)?;
            (it.frames, it.loops) = (frames, loops);
        }
        "at" => {
            let mut words = rest.splitn(3, ' ');
            let (name, frame) = (words.next()?, words.next()?.parse().ok()?);
            let part = words.next()?;
            let held = part.strip_prefix(ONLY).map(str::trim_start);
            if frame <= Move::LONGEST
                && let Some(held) = held
            {
                let face = held.strip_prefix("face ");
                let is_known = held == "body" || face.is_some_and(|face| !face.contains(' '));
                if !is_known {
                    return None;
                }
                let it = action(&mut contents.carving.moves, name)?;
                let mut stance = it.key(frame).cloned().unwrap_or_default();
                let only = stance.only.get_or_insert_default();
                match face {
                    Some(face) => only.add_face(face),
                    None => only.body = true,
                }
                it.set_key(frame, stance);
                return Some(());
            }
            let is_pose = matches!(
                part.split(' ').next()?,
                "turn" | "glide" | "stretch" | "broken" | "pin" | "shift" | "open" | "express"
            );
            if frame > Move::LONGEST || !is_pose && part != AT_REST {
                return None;
            }
            // Only once it is sure to make sense.
            read_line_of_key(part, &Stance::default())?;
            let it = action(&mut contents.carving.moves, name)?;
            let old = it.key(frame).cloned().unwrap_or_default();
            it.set_key(frame, read_line_of_key(part, &old)?);
        }
        "mirror" if rest == "on" => contents.carving.mirror = true,
        "turn" => {
            let (joint, turn) = rest.split_once(' ')?;
            let [turn] = read_tuples(turn)?[..] else {
                return None;
            };
            let turn = Quat::from_scaled_axis(turn * 1f32.to_radians()).normalize();
            contents.carving.turns.push((joint.to_owned(), turn));
        }
        "glide" => {
            let (joint, by) = rest.split_once(' ')?;
            let (along, around) = by.split_once(' ')?;
            let by = Vec2::new(read_number(along)?, read_number(around)?);
            contents.carving.glides.push((joint.to_owned(), by));
        }
        "stretch" => {
            let (joint, long) = rest.split_once(' ')?;
            let long = read_number(long).filter(|long| *long > 0.0)?;
            contents.carving.stretches.push((joint.to_owned(), long));
        }
        "broken" if place(rest).is_some() => contents.carving.broken.push(rest.to_owned()),
        "pin" if place(rest).is_some() => contents.carving.pins.push(rest.to_owned()),
        "shift" => {
            let [shift] = read_tuples(rest)?[..] else {
                return None;
            };
            contents.carving.shift = shift;
        }
        "floor" => {
            let numbers: Option<Vec<f32>> = rest.split_whitespace().map(read_number).collect();
            let (height, tilt) = match numbers?[..] {
                [height] => (height, [0.0; 2]),
                [height, front, side] => (height, [front, side]),
                _ => return None,
            };
            let steepest = Floor::STEEPEST;
            let tilt = tilt.map(|tilt| tilt.to_radians().clamp(-steepest, steepest));
            contents.carving.floor = Some(Floor { height, tilt });
        }
        "open" => {
            let (name, to) = rest.split_once(' ')?;
            let to = read_number(to)?;
            contents.carving.openings.push((name.to_owned(), to));
        }
        "express" => {
            let (name, shares) = rest.split_once(' ')?;
            let sides = match shares.split_once(' ') {
                Some((left, right)) => [left, right],
                None => [shares; 2],
            };
            let [left, right] = sides.map(|share| read_number(share).map(|x| x.clamp(0.0, 1.0)));
            let expressions = &mut contents.carving.expressions;
            expressions.push((name.to_owned(), [left?, right?]));
        }
        kind if is_limb(kind) => {
            let (name, points) = rest.split_once(' ')?;
            let limb = Limb {
                kind: kind.to_owned(),
                points: read_tuples(points)?,
            };
            contents.limbs.insert(name.to_owned(), limb);
        }
        _ => {
            let brush = BRUSHES.into_iter().find(|brush| word_for(*brush) == word)?;
            let mut numbers = rest.split_whitespace().map(read_number);
            let width = numbers.next()?.filter(|width| *width > 0.0)?;
            let strength = numbers.next()??.clamp(-1.0, 1.0);
            let girth = read_girth(&mut numbers)?;
            let scar = Scar::sculpting(brush, width, strength)
                .with_girth(girth)
                .with_spares(false)
                .with_ease(false);
            strokes.push(vec![(scar, Vec::new())]);
        }
    }
    Some(())
}

/// A pose with what one more line says.
fn read_line_of_key(line: &str, stance: &Stance) -> Option<Stance> {
    let mut contents = Contents {
        carving: Carving::posed(stance.clone()),
        ..Contents::default()
    };
    if line != AT_REST {
        read_line(line, &mut contents, &mut Vec::new())?;
    }
    Some(Stance {
        only: stance.only.clone(),
        ..contents.carving.stance()
    })
}

/// The move of this name, which is a new one if there is none yet.
fn action<'a>(moves: &'a mut Vec<Move>, name: &str) -> Option<&'a mut Move> {
    if MaskLabel::name_from(name).as_deref() != Some(name) {
        return None;
    }
    let known = moves.iter().position(|it| *it.name == *name);
    let i = known.unwrap_or_else(|| {
        moves.push(Move::new(name, SOME_FRAMES, false));
        moves.len() - 1
    });
    moves.get_mut(i)
}

/// Reads how thick the limb was, which older files do not tell, as the last number of a line.
fn read_girth(numbers: &mut dyn Iterator<Item = Option<f32>>) -> Option<Option<f32>> {
    let girth = match numbers.next() {
        Some(girth) => Some(girth.filter(|girth| *girth > 0.0)?),
        None => None,
    };
    numbers.next().is_none().then_some(girth)
}

/// The mask of this name, which is a new one if there is none yet.
fn label<'a>(masks: &'a mut Vec<MaskLabel>, name: &str) -> Option<&'a mut MaskLabel> {
    if MaskLabel::name_from(name).as_deref() != Some(name) {
        return None;
    }
    let known = masks.iter().position(|mask| *mask.name == *name);
    let i = known.unwrap_or_else(|| {
        masks.push(MaskLabel::new(name));
        masks.len() - 1
    });
    masks.get_mut(i)
}

/// Reads a point of a stroke.
fn read_point(text: &str) -> Option<Pressed> {
    if let Some((text, numbers)) = text.split_once(&format!(" {WITH} "))
        && let Some(numbers) = numbers.split_whitespace().map(read_number).collect()
    {
        let (anchors, press, _) = read_point(text)?;
        return Some((anchors, press, numbers));
    }
    // A bone can have that name too, and more than one number follows it.
    let mut words = text.rsplitn(3, char::is_whitespace);
    let (last, word, rest) = (words.next()?, words.next(), words.next());
    let (text, press) = match (word, rest) {
        (Some(PRESS), Some(rest)) => (rest, read_number(last)?),
        _ => (text, 1.0),
    };
    let anchors = text.split(',').map(read_anchor);
    let is_press = (0.0..=1.0).contains(&press);
    is_press.then_some((anchors.collect::<Option<_>>()?, press, Vec::new()))
}

/// Reads what kind of fat there is on a mask. What is left out is 0.
fn read_fat<'a>(words: &mut Peekable<impl Iterator<Item = &'a str>>) -> Option<FatKind> {
    let mut kind = FatKind {
        thick: 0.0,
        loose: 0.0,
        hang: 0.0,
        lumps: 0.0,
    };
    let number = |word: &str| FatKind::ALL.into_iter().find(|(name, _)| *name == word);
    while let Some((_, field)) = words.peek().and_then(|word| number(word)) {
        words.next();
        *field(&mut kind) = read_number(words.next()?)?;
    }
    Some(kind.within())
}

/// Reads what a mask makes the creature look like.
fn read_finish<'a>(words: &mut impl Iterator<Item = &'a str>) -> Option<Finish> {
    let color = words.next()?.strip_prefix('#')?;
    if color.len() != 6 || !color.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let [_, color @ ..] = u32::from_str_radix(color, 16).ok()?.to_be_bytes();
    let share = |word: Option<&str>| {
        let share = read_number(word?)?.clamp(0.0, 1.0);
        Some((100.0 * share).round() as u8)
    };
    let mut finish = Finish {
        color,
        shine: share(words.next())?,
        pores: share(words.next())?,
        ..Finish::SCAR
    };
    while let Some(word) = words.next() {
        match word {
            KEEPS_COLOR => finish.keeps_color = true,
            KEEPS_SHINE => finish.keeps_shine = true,
            RAISED | LIGHT => {
                let much = read_number(words.next()?)?.clamp(-1.0, 1.0);
                let much = (100.0 * much).round() as i8;
                *(if word == LIGHT {
                    &mut finish.light
                } else {
                    &mut finish.raised
                }) = much;
            }
            _ => {}
        }
        if matches!(word, KEEPS_COLOR | KEEPS_SHINE | RAISED | LIGHT) {
            continue;
        }
        let much = share(words.next())?;
        if word == "metal" {
            finish.metal = much;
            continue;
        }
        if word == "wears" {
            finish.wears = much;
            continue;
        }
        if let Some((_, field)) = Spread::ALL.iter().find(|(name, _)| *name == word) {
            *field(&mut finish.spread) = much;
            continue;
        }
        let (_, field) = Places::ALL.iter().find(|(name, _)| *name == word)?;
        *field(&mut finish.places) = much;
    }
    Some(finish)
}

/// Reads one bone's hold on a point.
fn read_anchor(text: &str) -> Option<Anchor> {
    let mut words = text.split_whitespace().peekable();
    let weight = match words.next_if(|word| word.ends_with('%')) {
        Some(share) => read_number(share.trim_end_matches('%'))? / 100.0,
        None => 1.0,
    };
    let bone = words.next()?.into();
    let mut next = || read_number(words.next()?);
    let (t, angle, height) = (next()?, next()?.to_radians(), next()?);
    let tilt = match words.next() {
        Some("tilt") => read_number(words.next()?)?.to_radians(),
        Some(_) => return None,
        None => 0.0,
    };
    let direction = Vec3::new(
        angle.sin() * tilt.cos(),
        tilt.sin(),
        angle.cos() * tilt.cos(),
    );
    let fits = words.next().is_none() && weight > 0.0 && (0.0..=1.0).contains(&t);
    fits.then_some(Anchor {
        bone,
        coords: Coords {
            t,
            direction,
            height,
        },
        weight,
    })
}

fn read_number(text: &str) -> Option<f32> {
    text.trim().parse().ok().filter(|x: &f32| x.is_finite())
}

/// Reads `(1, 2, 3) (4, 5, 6)`.
fn read_tuples(text: &str) -> Option<Vec<Vec3>> {
    let tuples = text.trim().strip_suffix(')')?.split(')');
    let read = |tuple: &str| {
        let numbers = tuple.trim_start().strip_prefix('(')?.split(',');
        let numbers = numbers.map(read_number).collect::<Option<Vec<_>>>()?;
        Some(Vec3::from_array(numbers.try_into().ok()?))
    };
    tuples.map(read).collect()
}

/// Which bone is which on a limb that has gained or lost points.
///
/// Places on a limb count its points: 1.5 is halfway from the second to the third.
struct Renumbering<'a> {
    name: &'a str,
    old: &'a Limb,
    new: &'a Limb,
    /// Old and new numbers of the points that are still there, in order.
    pairs: Vec<(usize, usize)>,
}

impl<'a> Renumbering<'a> {
    fn new(name: &'a str, old: &'a Limb, new: &'a Limb) -> Self {
        let pairs = if old.points.len() <= new.points.len() {
            pair_up(&old.points, &new.points)
        } else {
            let pairs = pair_up(&new.points, &old.points);
            pairs.into_iter().map(|(new, old)| (old, new)).collect()
        };
        Self {
            name,
            old,
            new,
            pairs,
        }
    }

    /// Moves scars and turns to the bones and joints as they are now numbered.
    /// Returns false if some were on a piece that is gone.
    fn apply(&self, carving: &mut Carving) -> bool {
        let mut whole = true;
        for scar in carving.strokes.iter_mut().flatten() {
            let count = scar.points().len();
            let points = scar.points().to_vec().into_iter().map(|mut anchors| {
                let total: f32 = anchors.iter().map(|a| a.weight).sum();
                anchors.retain_mut(|anchor| {
                    if limb_of(&anchor.bone) != self.name {
                        return true;
                    }
                    let Some((bone, t)) = self.bone(&anchor.bone, anchor.coords.t) else {
                        return false;
                    };
                    anchor.bone = bone.into();
                    anchor.coords.t = t;
                    true
                });
                // The same as when a joint is cut off by hand.
                let left: f32 = anchors.iter().map(|a| a.weight).sum();
                (left > 0.5 * total).then_some(anchors)
            });
            *scar = scar.with_each_point(points);
            whole &= scar.points().len() == count;
        }
        for stroke in &mut carving.strokes {
            stroke.retain(Scar::is_visible);
        }
        carving.strokes.retain(|stroke| !stroke.is_empty());

        let mut stance = carving.stance();
        self.apply_to(&mut stance);
        (carving.turns, carving.stretches) = (stance.turns, stance.stretches);
        (carving.broken, carving.pins) = (stance.broken, stance.pins);
        for stance in carving.moves.iter_mut().flat_map(Move::stances) {
            self.apply_to(stance);
        }
        whole
    }

    /// Moves what a pose says to the joints as they are now numbered.
    fn apply_to(&self, stance: &mut Stance) {
        // Joints that have become one turn as far as they did together.
        let mut turns: Vec<(String, Quat)> = Vec::new();
        for (joint, turn) in std::mem::take(&mut stance.turns) {
            let joint = if limb_of(&joint) == self.name {
                match self.joint(&joint) {
                    Some(joint) => joint,
                    None => continue,
                }
            } else {
                joint
            };
            match turns.iter_mut().find(|(other, _)| *other == joint) {
                Some((_, before)) => *before = (*before * turn).normalize(),
                None => turns.push((joint, turn)),
            }
        }
        stance.turns = turns;

        for marked in [&mut stance.broken, &mut stance.pins] {
            marked.retain_mut(|joint| self.rename(joint));
            marked.dedup();
        }
        stance.stretches.retain_mut(|(joint, _)| self.rename(joint));
        stance.stretches.dedup_by(|a, b| a.0 == b.0);
    }

    /// Gives a joint its new name. Returns false if it is gone.
    fn rename(&self, joint: &mut String) -> bool {
        if limb_of(joint) != self.name {
            return true;
        }
        let renamed = self.joint(joint);
        let is_there = renamed.is_some();
        *joint = renamed.unwrap_or_default();
        is_there
    }

    fn bone(&self, bone: &str, t: f32) -> Option<(String, f32)> {
        // Segments divide the limb evenly, wherever its points are.
        if bone.contains('/') {
            return Some((bone.to_owned(), t));
        }
        let (_, end) = place(bone)?;
        // The bone that joins the limb to the body has no points of its own.
        if end == 0.0 {
            return Some((bone.to_owned(), t));
        }
        let start = end - 1.0 / steps(&self.old.kind) as f64;
        let along = self.carry(start + (end - start) * f64::from(t))?;
        let steps = steps(&self.new.kind);
        let along = along * steps as f64;
        // A place right at a joint is on the cap of one of two bones.
        let index = if t <= 0.0 {
            (along + 1e-4).floor() + 1.0
        } else {
            (along - 1e-4).ceil()
        };
        let last = (self.new.points.len() - 1) * steps;
        let index = index.clamp(1.0, last.max(1) as f64);
        let t = (along - (index - 1.0)).clamp(0.0, 1.0);
        let name = joint_name(self.name, &self.new.kind, index as usize);
        Some((name, t as f32))
    }

    fn joint(&self, joint: &str) -> Option<String> {
        let (_, at) = place(joint)?;
        // Turning where the limb starts swings all of it, wherever that is now.
        let at = if at == 0.0 { 0.0 } else { self.carry(at)? };
        let index = (at * steps(&self.new.kind) as f64).round() as usize;
        Some(joint_name(self.name, &self.new.kind, index))
    }

    /// Where a place on the old limb is on the new one: as far between the points
    /// around it that are still there. `None` if it was beyond them.
    fn carry(&self, at: f64) -> Option<f64> {
        const HAIR: f64 = 1e-6;
        if let [(old, new)] = self.pairs[..] {
            return ((at - old as f64).abs() < HAIR).then_some(new as f64);
        }
        let span = self
            .pairs
            .windows(2)
            .find(|pairs| at >= pairs[0].0 as f64 - HAIR && at <= pairs[1].0 as f64 + HAIR)?;
        let [(a, to_a), (b, to_b)] = [span[0], span[1]];
        let old = lengths(&self.old.points[a..=b]);
        let new = lengths(&self.new.points[to_a..=to_b]);
        let from_a = (at - a as f64).clamp(0.0, (b - a) as f64);
        let index = (from_a as usize).min(b - a - 1);
        let walked = old[index] + (old[index + 1] - old[index]) * (from_a - index as f64);
        let walked = walked * new[to_b - to_a] / old[b - a];
        let index = new[1..to_b - to_a].partition_point(|length| *length < walked);
        let part = (walked - new[index]) / (new[index + 1] - new[index]);
        Some((to_a + index) as f64 + part.clamp(0.0, 1.0))
    }
}

/// How far each point is from the first, along the limb. Never quite the same for
/// two of them.
fn lengths(points: &[Vec3]) -> Vec<f64> {
    let mut lengths = vec![0.0];
    for pair in points.windows(2) {
        let step = f64::from(pair[0].distance(pair[1])).max(1e-6);
        lengths.push(lengths[lengths.len() - 1] + step);
    }
    lengths
}

/// Finds a point in `many` for each of the `few`, in the same order and as close by
/// as possible.
fn pair_up(few: &[Vec3], many: &[Vec3]) -> Vec<(usize, usize)> {
    let spare = many.len() - few.len();
    // `costs[i][skipped]` is the least for the points from `i` on, when `skipped` of
    // the many have been passed over before it.
    let mut costs = vec![vec![0.0f32; spare + 1]; few.len() + 1];
    let cost = |i: usize, skipped: usize| few[i].distance_squared(many[i + skipped]);
    for i in (0..few.len()).rev() {
        for skipped in (0..=spare).rev() {
            let here = cost(i, skipped) + costs[i + 1][skipped];
            let later = costs[i].get(skipped + 1).copied().unwrap_or(f32::INFINITY);
            costs[i][skipped] = here.min(later);
        }
    }
    let mut skipped = 0;
    (0..few.len())
        .map(|i| {
            while skipped < spare && costs[i][skipped + 1] <= costs[i][skipped] {
                skipped += 1;
            }
            (i, i + skipped)
        })
        .collect()
}
