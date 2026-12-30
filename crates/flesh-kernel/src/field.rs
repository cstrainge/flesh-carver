use std::{
    collections::HashMap,
    fmt::Debug,
    ops::Range,
    sync::{Arc, OnceLock},
};

use glam::{Quat, Vec3};
use rayon::prelude::*;

use crate::{
    Clay, Coat, Crease, Distance, Drift, Fold, Meeting, Member, Mouth, OneSkin, Pad, Pelt,
    PosedEye, PosedHead, PosedPelt, PosedPlate, PosedSac, PosedTug, Press, Shades, Shaped, Stiff,
    Stuff, TaperedCapsule, WebPanel, Worn,
    contact::{Anatomy, Layout},
    distance::{BLEND_SLOPE, FULL_SEAM, NO_BALL, melt, seam},
    memo::{Digest, Key},
    one_skin,
    snug::{Skeleton, Tight},
    tug::{self, Pulled},
};

/// How far away flesh can still pull on other flesh, relative to the softest there is.
/// Several pieces in a row can hand it on.
const PULL: f32 = 3.0;
/// How deep a jaw that opens may go into other flesh, relative to the length of the head.
const BURIED: f32 = 0.02;
/// Something laid this far above the bare flesh, in meters, was laid on the muscle there.
const ON_TOP: f32 = 0.01;
/// How often a strung muscle is pulled toward the skin at most.
const PULLS: usize = 8;
/// A strung muscle is pulled in only where there is more air under it than this, in its own
/// thickness, and then until there is no more than that.
const SHOWS: f32 = 0.8;
const CLOSED: f32 = 0.2;

/// Sculpted relief that sits on top of the smooth flesh.
pub trait Detail: Debug + Send + Sync {
    /// How far the surface is raised at `p`. Negative values carve.
    fn relief(&self, p: Vec3) -> f32;
    /// The same for the hard surface of plates, which ignores what marks the skin.
    fn plate_relief(&self, _p: Vec3) -> f32 {
        0.0
    }
    /// The most that relief changes per unit travelled.
    fn slope(&self) -> f32;
    /// The highest that relief gets, or zero if it only carves.
    fn max_relief(&self) -> f32;
}

/// What melts together in one cell of the [`Shortcuts`], without what cannot matter there.
#[derive(Clone, Debug, Default)]
struct Near {
    members: Vec<Member>,
    /// Which of those are in each group.
    groups: Vec<Vec<usize>>,
    /// The same for smaller cells inside of it, where it is crowded, each once something was
    /// measured there.
    finer: OnceLock<Box<[OnceLock<Near>]>>,
}

impl Near {
    /// More members than this are worth a closer look.
    const MANY: usize = 10;
    /// How often a cell is cut up at most, and into how many along each side.
    const DEPTH: usize = 2;
    const FINER: usize = 3;

    /// What of this matters to one of the smaller cells in it, which starts at `corner`.
    fn within(&self, field: &Field, corner: Vec3, side: f32) -> Self {
        let mut parts: Vec<_> = self.members.iter().map(|member| member.part).collect();
        parts.sort_unstable();
        parts.dedup();
        let near = field.reaching(&parts, corner, side);
        let mut places = vec![None; self.members.len()];
        let mut members = Vec::new();
        let kept = self.members.iter().zip(&mut places);
        for (member, place) in kept.filter(|(member, _)| near.contains(&member.part)) {
            *place = Some(members.len());
            members.push(*member);
        }
        let mut groups = Vec::new();
        for group in &self.groups {
            let group: Vec<_> = group.iter().filter_map(|i| places[*i]).collect();
            if !group.is_empty() && !groups.contains(&group) {
                groups.push(group);
            }
        }
        Self {
            members,
            groups,
            finer: OnceLock::new(),
        }
    }

    /// What matters at `p`, in a cell that starts at `corner` and has sides this long.
    fn at(&self, field: &Field, p: Vec3, mut corner: Vec3, mut side: f32) -> &Self {
        let mut cell = self;
        for _ in 0..Self::DEPTH {
            if cell.members.len() <= Self::MANY {
                break;
            }
            side /= Self::FINER as f32;
            let last = Vec3::splat(Self::FINER as f32 - 1.0);
            let own = ((p - corner) / side).floor().clamp(Vec3::ZERO, last);
            corner += own * side;
            let [x, y, z] = own.to_array().map(|v| v as usize);
            let finer = cell
                .finer
                .get_or_init(|| (0..Self::FINER.pow(3)).map(|_| OnceLock::new()).collect());
            let whole = cell;
            cell = finer[(z * Self::FINER + y) * Self::FINER + x]
                .get_or_init(|| whole.within(field, corner, side));
        }
        cell
    }
}

/// How far a point is from each of some members and from the balls they start from, once
/// that is known. The same bone is in many groups, and measuring it is most of the work.
type Memo = [[Option<f32>; 2]];

/// How many members a point is measured from at most to remember them.
const MEMO: usize = 48;

/// Which parts can matter where, in a grid around the whole creature.
#[derive(Debug)]
struct Shortcuts {
    low: Vec3,
    /// Side of a block.
    block: f32,
    /// The cells of each block, once something was measured in it.
    blocks: Vec<OnceLock<Vec<Near>>>,
}

impl Shortcuts {
    /// Blocks along each side, and cells along each side of a block.
    const BLOCKS: usize = 8;
    const CELLS: usize = 5;

    fn new(field: &Field) -> Self {
        let radius = 1.05 * field.radius;
        Self {
            low: field.center - Vec3::splat(radius),
            block: 2.0 * radius / Self::BLOCKS as f32,
            blocks: vec![OnceLock::new(); Self::BLOCKS.pow(3)],
        }
    }

    /// Finds out what matters in each cell of a block that starts at `corner`.
    fn look(&self, field: &Field, corner: Vec3) -> Vec<Near> {
        let all: Vec<usize> = (0..field.parts.len()).collect();
        // What does not matter in all of a block does not matter in its cells.
        let some = field.reaching(&all, corner, self.block);
        let cell = self.block / Self::CELLS as f32;
        let cells = (0..Self::CELLS.pow(3)).map(|i| {
            let own = [i, i / Self::CELLS, i / Self::CELLS / Self::CELLS];
            let own = Vec3::from(own.map(|v| (v % Self::CELLS) as f32));
            let mut is_near = vec![false; field.parts.len()];
            for part in field.reaching(&some, corner + own * cell, cell) {
                is_near[part] = true;
            }
            // Many groups only differ in what is far from here.
            let mut near = Near::default();
            for group in field.groups() {
                let group = group.iter().filter(|member| is_near[member.part]);
                let group = group.map(|member| {
                    let known = near.members.iter().position(|other| other == member);
                    known.unwrap_or_else(|| {
                        near.members.push(*member);
                        near.members.len() - 1
                    })
                });
                let group: Vec<_> = group.collect();
                if !group.is_empty() && !near.groups.contains(&group) {
                    near.groups.push(group);
                }
            }
            near
        });
        cells.collect()
    }

    fn near(&self, field: &Field, p: Vec3) -> Option<&Near> {
        let place = |at: Vec3, side: usize| {
            let [x, y, z] = at.to_array().map(|v| v as usize);
            (z * side + y) * side + x
        };
        let from = (p - self.low) / self.block;
        let at = from.floor();
        if !(at.min_element() >= 0.0 && at.max_element() < Self::BLOCKS as f32) {
            return None;
        }
        let block = &self.blocks[place(at, Self::BLOCKS)];
        let cells = block.get_or_init(|| self.look(field, self.low + at * self.block));
        let own = ((from - at) * Self::CELLS as f32).min(Vec3::splat(Self::CELLS as f32 - 1.0));
        let own = own.floor();
        let side = self.block / Self::CELLS as f32;
        let corner = self.low + at * self.block + own * side;
        Some(cells[place(own, Self::CELLS)].at(field, p, corner, side))
    }
}

/// One bone's flesh.
/// How a bone starts, where a limb [sprouts](crate::Armature::sprout) from the side of
/// another.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rooting {
    /// It goes on from the end of the bone before it, or is not the first of its limb.
    #[default]
    GoesOn,
    /// The first bone of a limb whose root is inside the flesh. Flesh fills the corner
    /// around it as in any crook, however close to the skin the root is.
    Melts,
    /// What would connect that root to the bone it sits on. The flesh around it hides it, and
    /// melted in along with the limb it would only show as a ring or a knob.
    Hidden,
}

#[derive(Clone, Debug)]
pub struct Part {
    /// Survives reordering and edits, so saved work should refer to this and
    /// never to a position in a list.
    pub name: Arc<str>,
    /// The bone as it was modeled.
    pub rest: TaperedCapsule,
    /// The bone where it is now.
    pub posed: TaperedCapsule,
    /// How broadly it melts into the bones before it, in the crook where it
    /// leaves its joint.
    pub softness: f32,
    /// Sculpting that belongs to this bone alone, in the space of `rest`. It
    /// stays valid however the bone moves or stretches.
    pub detail: Option<Arc<dyn Detail>>,
    /// Whether this is a muscle that lies on a bone. Skin slides over it, so it
    /// has no share in [`Field::weights`].
    pub is_muscle: bool,
    /// Whether this is the next piece of the same muscle as the part before it. The
    /// pieces melt into the body as one shape. One by one they would melt in twice
    /// where they meet, and show a ring there.
    pub continues: bool,
    /// Whether its bone stays out of the exported skeleton. See
    /// [`Bone::is_secondary`](crate::Bone::is_secondary).
    pub is_secondary: bool,
    pub rooting: Rooting,
}

impl Part {
    /// Where a point near the posed bone was when the bone was at rest.
    pub fn to_rest(&self, p: Vec3) -> Vec3 {
        self.rest.point(self.posed.coords(p))
    }

    /// Where a point near the resting bone is now.
    pub fn to_posed(&self, p: Vec3) -> Vec3 {
        self.posed.point(self.rest.coords(p))
    }

    /// Distance to this bone alone, with its detail.
    pub fn distance(&self, p: Vec3) -> Distance {
        Distance {
            value: self.height_within(p, [0.0, 1.0]),
            slope: self.slope(),
        }
    }

    /// Distance to the piece of it between two places along the bone.
    fn height_within(&self, p: Vec3, span: [f32; 2]) -> f32 {
        let height = self.posed.distance_within(p, span);
        match &self.detail {
            Some(detail) => height - detail.relief(self.to_rest(p)),
            None => height,
        }
    }

    /// Distance to the ball of flesh that it starts from, if it has one.
    fn start_ball(&self, p: Vec3) -> f32 {
        if self.is_muscle {
            NO_BALL
        } else {
            self.posed.start_ball(p)
        }
    }

    /// How much softness is left where it meets the bone before it without a crook,
    /// relative to its own.
    pub fn seam(&self) -> f32 {
        if self.rooting == Rooting::Melts {
            return FULL_SEAM;
        }
        seam(self.posed.shape().is_some_and(Shaped::goes_on))
    }

    fn slope(&self) -> f32 {
        let base = self.posed.slope_bound();
        match &self.detail {
            Some(detail) => base + detail.slope() * self.rest_slope(),
            None => base,
        }
    }

    /// The most that [`to_rest`](Self::to_rest) spreads nearby points apart:
    /// along the bone where it is squashed, around it where it is thinned, over
    /// the caps where the taper shifts, and more where the section is not round.
    fn rest_slope(&self) -> f32 {
        let ratio = |rest: f32, posed: f32| if posed > 0.0 { rest / posed } else { 1.0 };
        let [r0, r1] = self.rest.radii();
        let [p0, p1] = self.posed.radii();
        let spread = ratio(self.rest.length(), self.posed.length())
            .max(ratio(r0, p0))
            .max(ratio(r1, p1))
            .max(1.0);
        let [rest_caps, posed_caps] = [&self.rest, &self.posed].map(|c| c.cap_spans());
        let fan = ratio(rest_caps[0], posed_caps[0]).max(ratio(rest_caps[1], posed_caps[1]));
        spread * fan.max(1.0) * self.rest.slope_bound() * self.posed.slope_bound()
    }

    fn max_relief(&self) -> f32 {
        max_relief(self.detail.as_ref())
    }
}

/// What the slope of a [`Field`] comes from.
#[derive(Clone, Debug, Default)]
struct Steepness {
    /// Each part, melted into the others.
    parts: Vec<f32>,
    /// The steepest of what else melts into the flesh.
    heads: f32,
    folds: f32,
    /// How much tugs stretch all of that.
    strain: f32,
    plates: f32,
    /// What lies on all of it.
    cover: f32,
    /// How much steeper skin gets where it bunches up.
    drift: f32,
}

impl Steepness {
    /// The most where these parts are the only ones near.
    fn with(&self, flesh: f32) -> f32 {
        let flesh = (flesh.max(self.heads) + self.folds + self.cover) * (1.0 + self.strain);
        flesh.max(self.plates + self.cover) * (1.0 + self.drift)
    }
}

/// A whole creature as one distance function.
#[derive(Clone, Debug)]
pub struct Field {
    parts: Vec<Part>,
    /// The sphere around each, with its detail.
    spheres: Vec<(Vec3, f32)>,
    /// The same at rest, without its detail.
    rest_spheres: Vec<(Vec3, f32)>,
    steepness: Steepness,
    /// The softest of all parts.
    softest: f32,
    /// One for each part: 0 for a bone, and the same number for all pieces of a muscle.
    strands: Vec<u32>,
    /// What melts with what, and where the rest touches.
    layout: Layout,
    /// One for each part, of the bones that fold against the one before them.
    folds: Vec<Option<Fold>>,
    /// The thin skin between bones.
    webs: Vec<WebPanel>,
    /// The flesh of the bones while it bends as one piece.
    one_skin: Option<Arc<OneSkin>>,
    creases: Vec<Crease>,
    tight: f32,
    pads: Arc<[Pad]>,
    /// Soft things at rest that hold its skin out.
    lumps: Vec<PosedSac>,
    /// The hard things inside of it at rest, if its skin is tight.
    skeleton: Option<Arc<Skeleton>>,
    heads: Vec<PosedHead>,
    eyes: Vec<PosedEye>,
    /// What pulls at the skin.
    tugs: Vec<PosedTug>,
    plates: Vec<PosedPlate>,
    /// Those that came off with the flesh they were on, and their places among the others.
    severed: Vec<(usize, PosedPlate)>,
    coat: Option<Coat>,
    /// Which of the clay on the skin keeps its shape.
    stiff: Option<Arc<Stiff>>,
    /// How far the skin has moved from where the bones have it.
    drift: Option<Arc<Drift>>,
    press: Option<Arc<Press>>,
    /// The clay on each of the plates.
    shells: Vec<Option<Arc<Clay>>>,
    /// Whether to show that as it was before the stroke in hand.
    is_looking_back: bool,
    /// Whether these are the bones inside of a creature.
    is_bones: bool,
    hide: Option<PosedPelt>,
    /// What all that nobody painted looks like.
    shades: Shades,
    joint_detail: Option<Arc<dyn Detail>>,
    shortcuts: Option<Arc<Shortcuts>>,
    flesh_slope: f32,
    slope_bound: f32,
    center: Vec3,
    radius: f32,
}

/// A [`Field`] from close by. Most plates are too far from there to matter, and measuring them
/// is most of the work. See [`Field::around`].
#[derive(Debug)]
pub struct Around<'a> {
    field: &'a Field,
    center: Vec3,
    radius: f32,
    room: f32,
    /// The plates that are near enough to show, and those that can change the skin there.
    hard: Vec<usize>,
    over: Vec<usize>,
}

impl Around<'_> {
    /// Distance to the body. Where that is more than the room it was made with, it can tell too
    /// much, but never less than that room.
    pub fn roughly(&self, p: Vec3) -> f32 {
        if p.distance_squared(self.center) > self.radius * self.radius {
            return self.field.distance(p).value;
        }
        let over = self.over.iter().map(|i| &self.field.plates[*i]);
        self.field.away_from(p, over, self.hard.iter().copied())
    }

    /// The same as [`Field::distance`].
    pub fn distance(&self, p: Vec3) -> f32 {
        let away = self.roughly(p);
        match away < self.room {
            true => away,
            false => self.field.distance(p).value,
        }
    }
}

impl Field {
    /// Parts blend in order, so the order affects the surface wherever three or
    /// more of them meet. All of them melt together.
    ///
    /// # Panics
    ///
    /// If `parts` is empty.
    pub fn new(parts: Vec<Part>) -> Self {
        assert!(!parts.is_empty(), "a field needs at least one part");
        let mut strands: Vec<u32> = Vec::with_capacity(parts.len());
        for (i, part) in (1..).zip(&parts) {
            strands.push(match strands.last() {
                _ if !part.is_muscle => 0,
                Some(before) if part.continues && *before > 0 => *before,
                _ => i,
            });
        }
        let mut field = Self {
            spheres: Vec::new(),
            rest_spheres: Vec::new(),
            steepness: Steepness::default(),
            softest: 0.0,
            strands,
            layout: Layout::melted(parts.len()),
            folds: vec![None; parts.len()],
            parts,
            webs: Vec::new(),
            one_skin: None,
            creases: Vec::new(),
            tight: 0.0,
            pads: Arc::new([]),
            lumps: Vec::new(),
            skeleton: None,
            heads: Vec::new(),
            eyes: Vec::new(),
            tugs: Vec::new(),
            plates: Vec::new(),
            severed: Vec::new(),
            coat: None,
            stiff: None,
            drift: None,
            press: None,
            shells: Vec::new(),
            is_looking_back: false,
            is_bones: false,
            hide: None,
            shades: Shades::STANDARD,
            joint_detail: None,
            shortcuts: None,
            flesh_slope: 1.0,
            slope_bound: 1.0,
            center: Vec3::ZERO,
            radius: 0.0,
        };
        field.measure();
        field
    }

    /// Whether these are the bones inside of a creature, and not its flesh. See
    /// [`Armature::compile_bones`](crate::Armature::compile_bones).
    pub fn is_bones(&self) -> bool {
        self.is_bones
    }

    pub(crate) fn set_is_bones(&mut self) {
        self.is_bones = true;
    }

    /// Replaces the places where bones squeeze flesh against the one before them, in
    /// posed space. There is one for each part.
    pub(crate) fn set_folds(&mut self, folds: Vec<Option<Fold>>) {
        debug_assert_eq!(folds.len(), self.parts.len());
        self.folds = folds;
        self.measure();
    }

    pub(crate) fn set_creases(&mut self, creases: Vec<Crease>) {
        self.creases = creases;
    }

    pub(crate) fn set_tight(&mut self, tight: f32) {
        self.tight = tight;
    }

    pub(crate) fn set_pads(&mut self, pads: Arc<[Pad]>) {
        self.pads = pads;
    }

    pub(crate) fn pads(&self) -> &Arc<[Pad]> {
        &self.pads
    }

    pub(crate) fn set_lumps(&mut self, lumps: Vec<PosedSac>) {
        self.lumps = lumps;
    }

    pub(crate) fn lumps(&self) -> &[PosedSac] {
        &self.lumps
    }

    pub(crate) fn set_skeleton(&mut self, skeleton: Option<Arc<Skeleton>>) {
        self.skeleton = skeleton;
    }

    /// The bones inside of it at rest.
    pub(crate) fn skeleton(&self) -> Option<&Arc<Skeleton>> {
        self.skeleton.as_ref()
    }

    /// How tight the skin is over what is inside, unless it stays as it was shaped. The
    /// [strokes](Scar::is_in_bone) on the bones make a difference to that.
    pub(crate) fn tight(&self, strokes: &[Vec<crate::Scar>]) -> Option<Tight> {
        Tight::new(self.tight, self, strokes)
    }

    /// Where the skin creases as joints bend it. They only show with [clay](Clay) that
    /// follows them.
    pub fn creases(&self) -> &[Crease] {
        &self.creases
    }

    /// Lets parts that are not connected touch instead of melt.
    pub(crate) fn set_anatomy(&mut self, anatomy: Anatomy) {
        self.layout = Layout::new(anatomy, &self.parts, self.one_skin.is_some());
        self.measure();
    }

    /// Whether these are its bones and how they go together, all at rest.
    pub(crate) fn is_made_of(&self, bones: &[Part], anatomy: &Anatomy) -> bool {
        let is_same = |(a, b): (&Part, &Part)| {
            a.name == b.name
                && a.rest == b.rest
                && a.softness == b.softness
                && a.is_secondary == b.is_secondary
        };
        self.parts.len() == bones.len()
            && self.parts.iter().zip(bones).all(is_same)
            && self.layout.anatomy() == Some(anatomy)
    }

    /// Which muscle each part is a piece of. Bones have 0.
    pub fn strands(&self) -> &[u32] {
        &self.strands
    }

    /// What melts together. The body is whatever is nearest of all groups.
    pub fn groups(&self) -> &[Vec<Member>] {
        &self.layout.groups
    }

    /// Where parts touch that do not melt, and squeeze flesh out.
    pub fn contacts(&self) -> &[Fold] {
        &self.layout.contacts
    }

    /// Where limbs run into each other, whether they melt there or only touch.
    pub fn meetings(&self) -> Vec<Meeting> {
        self.layout.meetings(&self.parts)
    }

    /// Everything that pushes flesh out.
    pub(crate) fn squeezes(&self) -> impl Iterator<Item = &Fold> {
        self.folds.iter().flatten().chain(self.contacts())
    }

    /// How far flesh is pushed out at `p`. Contacts that share a crease do not pile up.
    fn squeezed(&self, p: Vec3) -> f32 {
        let folds: f32 = self.folds.iter().flatten().map(|fold| fold.relief(p)).sum();
        let contacts = self.contacts().iter().map(|fold| fold.relief(p).powi(4));
        folds + contacts.sum::<f32>().sqrt().sqrt()
    }

    /// Whether two parts are one piece of flesh around `p`, and do not just touch there.
    pub(crate) fn is_whole(&self, a: &str, b: &str, p: Vec3) -> bool {
        let find = |name: &str| self.parts.iter().position(|part| &*part.name == name);
        match (find(a), find(b)) {
            (Some(a), Some(b)) => self.layout.is_whole(&self.parts, a, b, p),
            _ => true,
        }
    }

    /// Where flesh is squeezed out, for each of the [`parts`](Self::parts).
    pub fn folds(&self) -> &[Option<Fold>] {
        &self.folds
    }

    /// Replaces the skin that hangs between bones, in posed space.
    pub(crate) fn set_heads(&mut self, heads: Vec<PosedHead>) {
        self.heads = heads;
        self.measure();
    }

    /// Lets the skin of all bones bend as one piece. `rest` is the flesh of the bones at
    /// rest, with the heads that go with them.
    pub(crate) fn set_one_skin(&mut self, rest: Self) {
        self.one_skin = OneSkin::new(rest, &self.parts, &self.heads).map(Arc::new);
        self.measure();
    }

    /// Pulls strung muscles into the one skin where there is air under them, as far as `is_held`
    /// says. They are laid on the bones one by one, and in a hard bend the skin is elsewhere.
    pub(crate) fn hold_in_skin(&mut self, is_held: impl Fn(&Part) -> bool + Sync) {
        let Some(skin) = self.one_skin.clone() else {
            return;
        };
        let distance = |p: Vec3| self.boned(&skin, p);
        let pulled = |p: Vec3, thick: f32| {
            let mut at = p;
            let mut air = distance(at) - thick;
            if air < SHOWS * thick {
                return p;
            }
            for _ in 0..PULLS {
                if air <= CLOSED * thick {
                    break;
                }
                let step = 0.1 * thick;
                let slant =
                    Vec3::AXES.map(|axis| distance(at + step * axis) - distance(at - step * axis));
                let next = at - air * Vec3::from(slant).normalize_or_zero();
                let left = distance(next) - thick;
                // Deep in a fold the skin does not say which way it is.
                if left > 0.8 * air {
                    break;
                }
                (at, air) = (next, left);
            }
            at
        };
        // Pieces that follow each other share a point.
        let mut chains: Vec<Range<usize>> = Vec::new();
        for (i, part) in self.parts.iter().enumerate() {
            if !part.is_muscle || !is_held(part) {
                continue;
            }
            match chains.last_mut() {
                Some(chain) if chain.end == i && part.continues => chain.end += 1,
                _ => chains.push(i..i + 1),
            }
        }
        let moved = chains.par_iter().map(|chain| {
            let pieces = &self.parts[chain.clone()];
            let shift = |p: Vec3, thick: f32| pulled(p, thick) - p;
            let mut points: Vec<Vec3> = pieces
                .iter()
                .map(|part| shift(part.posed.start(), part.posed.radii()[0]))
                .collect();
            let last = &pieces[pieces.len() - 1].posed;
            points.push(shift(last.end(), last.radii()[1]));
            // What is between two points goes in with both of them.
            for (i, part) in pieces.iter().enumerate() {
                let posed = &part.posed;
                let middle = posed.middle(0.5) + points[i].midpoint(points[i + 1]);
                let more = shift(middle, posed.radius(0.5));
                points[i] += more;
                points[i + 1] += more;
            }
            if points.iter().all(|shift| *shift == Vec3::ZERO) {
                return None;
            }
            let moved = pieces.iter().zip(points.windows(2)).map(|(part, shift)| {
                let posed = &part.posed;
                posed.between([posed.start() + shift[0], posed.end() + shift[1]])
            });
            let moved: Vec<TaperedCapsule> = moved.collect();
            let air = |piece: &TaperedCapsule| {
                let looks = [0.0, 0.25, 0.5, 0.75, 1.0];
                let air = looks.map(|t| distance(piece.middle(t)) - piece.radius(t));
                air.into_iter().fold(f32::MIN, f32::max)
            };
            let was = pieces.iter().map(|part| air(&part.posed));
            let now = moved.iter().map(air);
            // A bow between two points can come out where they went in.
            let is_better = now.fold(f32::MIN, f32::max) < was.fold(f32::MIN, f32::max);
            is_better.then_some(moved)
        });
        let moved: Vec<Option<Vec<TaperedCapsule>>> = moved.collect();
        for (chain, moved) in chains.into_iter().zip(moved) {
            for (part, piece) in self.parts[chain]
                .iter_mut()
                .zip(moved.into_iter().flatten())
            {
                part.posed = piece;
            }
        }
        self.measure();
    }

    /// The flesh of the bones, if it bends as one piece in this pose. See [`OneSkin`].
    pub fn one_skin(&self) -> Option<&Arc<OneSkin>> {
        self.one_skin.as_ref()
    }

    pub fn heads(&self) -> &[PosedHead] {
        &self.heads
    }

    /// The same with every mouth at least this far open, so that its lips do not touch.
    pub fn with_mouths_open(&self, least: f32) -> Self {
        self.with_each_mouth_open(&vec![least; self.heads.len()])
    }

    /// The same with every mouth opened as far as its jaw does not run into other flesh. That
    /// is between `least` and `most`, unless it is further open anyway.
    pub fn with_mouths_ajar(&self, least: f32, most: f32) -> Self {
        const TRIES: usize = 5;
        let mut shut = self.without_openings();
        shut.wear(None);
        let chins: Vec<Vec<Vec3>> = self.heads.iter().map(|head| shut.chin(head)).collect();
        let ajar = |head: &PosedHead| head.mouth.map_or(most, |mouth| mouth.ajar(least, most));
        let most: Vec<f32> = self.heads.iter().map(ajar).collect();
        let mut wide = most.clone();
        for k in 1..TRIES {
            let open = shut.with_each_mouth_open(&wide);
            let part = k as f32 / (TRIES - 1) as f32;
            let heads = open.heads.iter().zip(&chins).zip(&most);
            for (wide, ((head, chin), most)) in wide.iter_mut().zip(heads) {
                let deep = BURIED * head.posed.length;
                let is_buried = |p: &&Vec3| open.distance(head.opened(**p).0).value < -deep;
                // Some skin at the throat always folds into the neck.
                if chin.par_iter().filter(is_buried).count() * 10 > chin.len() {
                    *wide = most + (least - most) * part;
                }
            }
        }
        self.with_each_mouth_open(&wide)
    }

    /// Places all over the skin of a lower jaw, where no other flesh covers it.
    fn chin(&self, head: &PosedHead) -> Vec<Vec3> {
        // Few of them end up on the jaw.
        const STEPS: usize = 20;
        let Some(mouth) = head.mouth else {
            return Vec::new();
        };
        let (middle, reach) = head.bounding_sphere();
        let place = |i: usize| 2.0 * (i as f32 + 0.5) / STEPS as f32 - 1.0;
        let places = (0..STEPS.pow(3)).into_par_iter().map(|i| {
            let at = [i, i / STEPS, i / STEPS / STEPS].map(|i| place(i % STEPS));
            let mut p = middle + Vec3::from(at) * reach;
            for _ in 0..6 {
                let away = self.distance(p).value;
                let slope = gradient(p, |p| self.distance(p).value);
                p -= slope.normalize_or_zero() * away;
            }
            p
        });
        let is_chin = |p: &Vec3| {
            let is_on = self.distance(*p).value.abs() < 0.002 * head.posed.length;
            is_on && mouth.is_on_jaw(head.inside(*p)) && head.jaw_share(*p) > 0.7
        };
        places.filter(is_chin).collect()
    }

    fn with_each_mouth_open(&self, least: &[f32]) -> Self {
        let mut open = self.clone();
        for (head, least) in open.heads.iter_mut().zip(least) {
            if let Some(mouth) = &mut head.mouth {
                mouth.open = mouth.open.max(*least);
            }
        }
        if let Some(hide) = &self.hide {
            open.hide = None;
            open.measure();
            // Pieces are where the skin would be if it did not sink in, and `wear_at` looks there.
            let whole = open.without_stretched_skin().with_shortcuts();
            let bare = open.without_openings().with_shortcuts();
            open.hide = Some(hide.moved(&whole, &bare, |p| open.opened(self.closed(p))));
        }
        open.measure();
        open
    }

    /// The same with every jaw as far open as it is at rest, wherever the bones are.
    pub(crate) fn with_jaws_at_rest(&self) -> Self {
        let mut still = self.clone();
        for head in &mut still.heads {
            if let Some(mouth) = &mut head.mouth {
                mouth.open = head.rest_open;
            }
        }
        still.measure();
        still
    }

    /// The same where jaws stretch no skin, however far they are open.
    pub fn without_stretched_skin(&self) -> Self {
        let mut plain = self.clone();
        let mouths = plain
            .heads
            .iter_mut()
            .filter_map(|head| head.mouth.as_mut());
        mouths.for_each(|mouth| mouth.folds = 0.0);
        plain.measure();
        plain
    }

    /// Where a point of the skin goes when the mouths [opened](Self::with_mouths_open) for
    /// it are at rest again.
    pub fn closed(&self, p: Vec3) -> Vec3 {
        self.heads.iter().fold(p, |p, head| head.relaxed(p))
    }

    /// The same for a mesh, where nothing may be left behind between the lips.
    pub fn closed_lips(&self, p: Vec3) -> Vec3 {
        let heads = self.heads.iter();
        heads.fold(p, |p, head| head.relaxed_lips(p))
    }

    /// The other way: where a point of the skin goes that is given with the jaws as they are
    /// at rest, and how it turns.
    pub(crate) fn opened(&self, p: Vec3) -> (Vec3, Quat) {
        let start = (p, Quat::IDENTITY);
        self.heads.iter().fold(start, |(p, turn), head| {
            let (to, by) = head.opened(p);
            (to, by * turn)
        })
    }

    /// The head whose skin is at a point of the surface, and not a neck or a horn.
    pub fn head_at(&self, p: Vec3) -> Option<&PosedHead> {
        let away = |head: &&PosedHead| head.distance(p).value;
        let nearest = self.heads.iter();
        let head = nearest.min_by(|a, b| away(a).total_cmp(&away(b)))?;
        // The bone inside it does not count.
        let others = self.parts.iter().filter(|part| part.name != head.home);
        let others = others.map(|part| part.posed.distance(p).value);
        (away(&head) <= others.fold(f32::INFINITY, f32::min)).then_some(head)
    }

    pub(crate) fn set_eyes(&mut self, eyes: Vec<PosedEye>) {
        self.eyes = eyes;
        self.measure();
    }

    pub fn eyes(&self) -> &[PosedEye] {
        &self.eyes
    }

    pub(crate) fn set_tugs(&mut self, tugs: Vec<PosedTug>) {
        self.tugs = tug::eased(tugs);
        self.measure();
    }

    /// What pulls at the skin in this pose.
    pub fn tugs(&self) -> &[PosedTug] {
        &self.tugs
    }

    /// Where the skin at a point would be if nothing [pulled](crate::Tug) at it.
    pub fn untugged(&self, p: Vec3) -> Vec3 {
        self.pulled(p).at
    }

    /// Where [tugs](crate::Tug) take a point of the skin that would be at `p` without them.
    /// `is_lower` tells whether it is on the lower lip of one of the [heads](Self::heads).
    pub fn tugged(&self, p: Vec3, is_lower: impl Fn(usize) -> bool) -> Vec3 {
        // The way back is known, and tugs never fold it.
        let mut there = p;
        for _ in 0..24 {
            let pulled = self.pulled(there);
            let from = match pulled.lips {
                Some((head, lips)) => lips[usize::from(is_lower(head))],
                None => pulled.at,
            };
            let left = p - from;
            there += left;
            if left.length_squared() < 1e-14 {
                break;
            }
        }
        there
    }

    fn pulled(&self, p: Vec3) -> Pulled {
        match self.tugs[..] {
            [] => Pulled { at: p, lips: None },
            _ => tug::pulled_back(&self.tugs, &self.heads, p),
        }
    }

    /// How much more distances change per unit travelled where a tug is.
    pub fn strain_of(&self, tug: &PosedTug) -> f32 {
        // Close to the corner of a mouth it also fades out along the lips.
        let head = tug.lip.map(|lip| &self.heads[lip.head]);
        let fades = head.map_or(0.0, |head| head.lip_fade());
        tug.strain() + fades * tug.pull.length()
    }

    /// The furthest that tugs take the skin.
    fn furthest_tug(&self) -> f32 {
        self.tugs.iter().map(|tug| tug.pull.length()).sum()
    }

    /// The most that tugs strain the skin in one place.
    fn strain(&self) -> f32 {
        let around = |tug: &PosedTug| -> f32 {
            let near = self.tugs.iter().filter(|other| {
                let away = other.center.distance(tug.center);
                away < other.reach + tug.reach
            });
            near.map(|tug| self.strain_of(tug)).sum()
        };
        self.tugs.iter().map(around).fold(0.0, f32::max)
    }

    /// The same creature with its eyeballs taken out.
    pub fn without_balls(&self) -> Self {
        let mut field = self.clone();
        let mut eyes = self.eyes.clone();
        for eye in eyes.iter_mut().filter(|eye| eye.has_ball) {
            eye.has_ball = false;
            // As wide as it is deep, for the ball to fit.
            eye.back = 1.0;
        }
        field.set_eyes(eyes);
        field
    }

    /// The same creature with a ball in every socket, so that none is hollow.
    pub fn with_full_sockets(&self) -> Self {
        let mut field = self.clone();
        let mut eyes = self.eyes.clone();
        for eye in eyes.iter_mut().filter(|eye| eye.is_round) {
            eye.has_ball = true;
        }
        field.set_eyes(eyes);
        field
    }

    /// The same creature with smooth skin where its eyes are.
    pub fn without_eyes(&self) -> Self {
        let mut field = self.clone();
        field.set_eyes(Vec::new());
        field
    }

    /// The same creature with smooth skin where its eyes and its mouths are. Its jaws stay
    /// where they are.
    pub fn without_openings(&self) -> Self {
        let mut field = self.clone();
        field
            .heads
            .iter_mut()
            .for_each(|head| head.is_filled = true);
        field.set_eyes(Vec::new());
        field
    }

    /// The same creature with flesh in its mouths, and its eyes as they are.
    pub fn with_full_mouths(&self) -> Self {
        let mut field = self.clone();
        let heads = field.heads.iter_mut();
        heads.for_each(|head| head.is_filled = true);
        field.measure();
        field
    }

    /// Distance to the skin as it shows, drawn up to the plates that came through it. Those
    /// stick out of [`whole_skin`](Self::whole_skin) without that.
    pub fn shown_skin(&self, p: Vec3) -> f32 {
        self.skin(p, self.undrifted(p))
    }

    /// Whether the surface at a point is a plate, an eye or a tooth, and not skin.
    pub fn is_hard_at(&self, p: Vec3) -> bool {
        self.hard(p) < self.skin(p, self.undrifted(p))
    }

    /// The eyeball that shows at a point of the surface. `None` on skin or a plate.
    pub fn eye_at(&self, p: Vec3) -> Option<&PosedEye> {
        let nearest = self.eyes.iter().map(|eye| (eye, eye.ball(p)));
        let (eye, ball) = nearest.min_by(|a, b| a.1.total_cmp(&b.1))?;
        (ball < self.skin(p, self.undrifted(p))).then_some(eye)
    }

    pub(crate) fn set_webs(&mut self, webs: Vec<WebPanel>) {
        self.webs = webs;
        self.measure();
    }

    /// The same creature without some of its [`webs`](Self::webs).
    pub fn without_webs(&self, is_gone: impl Fn(&WebPanel) -> bool) -> Self {
        let mut field = self.clone();
        let kept = self.webs.iter().filter(|web| !is_gone(web));
        field.set_webs(kept.cloned().collect());
        field
    }

    /// Only some bones of the creature, with all that is on them, and the sculpting there.
    /// The names are those of [`Part`]s, [plates](PosedPlate) and [heads](PosedHead). Returns
    /// `None` if no flesh is left.
    ///
    /// What is left looks as it did, except where it ran into what is gone.
    pub fn only(&self, is_kept: impl Fn(&str) -> bool) -> Option<Self> {
        let is_kept: &dyn Fn(&str) -> bool = &is_kept;
        let anatomy = self.layout.anatomy();
        let mut bones: HashMap<usize, bool> = HashMap::new();
        if let Some(anatomy) = anatomy {
            for (part, owners) in self.parts.iter().zip(&anatomy.owners) {
                if !part.is_muscle {
                    bones.insert(owners[0], is_kept(&part.name));
                }
            }
        }
        let stays = |i: usize| {
            let part = &self.parts[i];
            if !part.is_muscle {
                return is_kept(&part.name);
            }
            // One end of a strap in the air would be no help.
            let owners = anatomy.map(|anatomy| &anatomy.owners[i]);
            owners.is_none_or(|owners| owners.iter().all(|bone| bones.get(bone) == Some(&true)))
        };
        let kept: Vec<usize> = (0..self.parts.len()).filter(|i| stays(*i)).collect();
        if kept.is_empty() {
            return None;
        }
        let mut field = Self::new(kept.iter().map(|i| self.parts[*i].clone()).collect());
        field.folds = kept.iter().map(|i| self.folds[*i]).collect();
        let rest = self.one_skin.as_ref();
        let rest = rest.and_then(|skin| skin.rest().only(is_kept));
        field.one_skin = rest
            .and_then(|rest| OneSkin::new(rest, &field.parts, &self.heads))
            .map(Arc::new);
        field.is_bones = self.is_bones;
        if let Some(anatomy) = anatomy {
            field.layout = Layout::new(
                Anatomy {
                    limbs: anatomy.limbs.clone(),
                    owners: kept.iter().map(|i| anatomy.owners[*i].clone()).collect(),
                    fused: anatomy.fused.clone(),
                },
                &field.parts,
                field.one_skin.is_some(),
            );
        }
        let webs = self.webs.iter().filter_map(|web| {
            let mut bones = web.bones;
            for bone in &mut bones {
                *bone = kept.binary_search(bone).ok()?;
            }
            Some(WebPanel {
                bones,
                ..web.clone()
            })
        });
        field.webs = webs.collect();
        let creases = self.creases.iter();
        field.creases = creases
            .filter(|crease| crease.is_on(is_kept))
            .cloned()
            .collect();
        let shows = |head: &PosedHead| is_kept(&head.home) && is_kept(&head.name);
        let heads: Vec<usize> = (0..self.heads.len())
            .filter(|i| shows(&self.heads[*i]))
            .collect();
        field.heads = heads.iter().map(|i| self.heads[*i].clone()).collect();
        // They are in the skin of a head if there is one.
        let has_skin = |home: &str| {
            let mut own = self.heads.iter().filter(|head| *head.home == *home);
            is_kept(home) && own.all(shows)
        };
        let eyes = self.eyes.iter().filter(|eye| has_skin(&eye.home));
        field.eyes = eyes.cloned().collect();
        let plates = self.plates.iter().zip(&self.shells);
        let plates = plates.filter(|(plate, _)| is_kept(&plate.name));
        (field.plates, field.shells) = plates.map(|(p, shell)| (p.clone(), shell.clone())).unzip();
        field.drift = self.drift.clone();
        field.press = self.press.clone();
        let tugs = self.tugs.iter().filter_map(|tug| {
            let mut tug = *tug;
            if let Some(lip) = &mut tug.lip {
                lip.head = heads.binary_search(&lip.head).ok()?;
            }
            Some(tug)
        });
        field.tugs = tugs.collect();
        field.stiff = self.stiff.clone();
        field.joint_detail = self.joint_detail.clone();
        field.is_looking_back = self.is_looking_back;
        field.set_clay(self.coat.as_ref().map(|coat| coat.clay().clone()));
        field.look_back(self.is_looking_back);
        // Scales go by places. Those of the rest have no skin left to show on.
        field.wear(self.hide.clone());
        field.shades = self.shades;
        Some(field)
    }

    /// The pieces of every [`Web`](crate::Web).
    pub fn webs(&self) -> &[WebPanel] {
        &self.webs
    }

    /// The piece of a web that a point on the surface belongs to, if it is not on a bone.
    pub fn web_at(&self, p: Vec3) -> Option<&WebPanel> {
        let near = self.webs.iter().map(|web| (web, web.panel.distance(p)));
        let (web, away) = near.min_by(|a, b| a.1.total_cmp(&b.1))?;
        let is_nearest = |part: &Part| away < part.distance(p).value;
        self.parts.iter().all(is_nearest).then_some(web)
    }

    /// Distance to a piece of a web, melted into the bones it hangs on. The rest of the
    /// body only touches it.
    fn web_height(&self, web: &WebPanel, p: Vec3) -> f32 {
        let thin = web.panel.distance(p);
        let bones = web.bones.iter();
        let bones = bones.map(|bone| self.parts[*bone].distance(p).value);
        let bone = bones.fold(f32::INFINITY, f32::min);
        let near = (web.softness - (thin - bone).abs()).max(0.0);
        thin.min(bone) - near * near / (4.0 * web.softness)
    }

    /// Replaces the plates in the body, in posed space.
    pub(crate) fn set_plates(&mut self, plates: Vec<PosedPlate>) {
        self.severed.clear();
        self.plates = plates;
        self.shells = vec![None; self.plates.len()];
        self.measure();
    }

    pub fn plates(&self) -> &[PosedPlate] {
        &self.plates
    }

    pub fn plate(&self, name: &str) -> Option<&PosedPlate> {
        self.plates.iter().find(|plate| &*plate.name == name)
    }

    /// Puts sculpted clay on the skin, or takes it off. This finds out how the bones have
    /// moved since, so the clay has to be put on again when they do.
    pub fn set_clay(&mut self, clay: Option<Arc<Clay>>) {
        self.coat = None;
        // The last that came off goes back first, so that all places are right again.
        for (i, plate) in std::mem::take(&mut self.severed) {
            self.plates.insert(i, plate);
            self.shells.insert(i, None);
        }
        let severed = clay.as_ref().map_or(Vec::new(), |clay| clay.severed());
        self.coat = clay
            .filter(|clay| !clay.is_bare())
            .map(|clay| Coat::new(clay, self));
        let mut i = 0;
        while !severed.is_empty() && i < self.plates.len() {
            if severed.contains(&self.plates[i].name) {
                self.shells.remove(i);
                self.severed.insert(0, (i, self.plates.remove(i)));
            } else {
                i += 1;
            }
        }
        self.measure();
    }

    /// Moves the skin off the place where the bones have it, or puts it back. Plates ride on
    /// it. Teeth, eyes and what grows out of a bone stay.
    pub fn set_drift(&mut self, drift: Option<Arc<Drift>>) {
        let severed = self.severed.iter_mut().map(|(_, plate)| plate);
        for plate in self.plates.iter_mut().chain(severed) {
            plate.ride(drift.as_deref());
        }
        self.drift = drift;
        self.measure();
    }

    pub fn drift(&self) -> Option<&Arc<Drift>> {
        self.drift.as_ref()
    }

    /// Presses the flesh against the floor. What was worked out for one pose is wrong for any
    /// other.
    pub fn set_press(&mut self, press: Option<Arc<Press>>) {
        self.press = press;
        self.measure();
    }

    pub fn press(&self) -> Option<&Arc<Press>> {
        self.press.as_ref()
    }

    /// How much steeper distances to the skin can get where it moved.
    pub fn moved_slope(&self) -> f32 {
        let drift = self.drift.as_ref().map_or(0.0, |drift| drift.slope());
        let press = self.press.as_ref().map_or(0.0, |press| press.slope());
        drift + press + drift * press
    }

    fn moved_most(&self) -> f32 {
        let drift = self.drift.as_ref().map_or(0.0, |drift| drift.most());
        drift + self.press.as_ref().map_or(0.0, |press| press.most())
    }

    /// Where the skin at `p` would be if it had not moved.
    fn undrifted(&self, p: Vec3) -> Vec3 {
        let p = self.press.as_ref().map_or(p, |press| press.from(p));
        self.drift.as_ref().map_or(p, |drift| p - drift.at(p))
    }

    /// Puts sculpted clay on the plates that it was made on, and takes off what they had.
    pub fn set_shells(&mut self, shells: &[Arc<Clay>]) {
        let on = |plate: &PosedPlate| {
            let shell = shells
                .iter()
                .find(|clay| clay.plate() == Some(&plate.name))?;
            (!shell.is_bare()).then(|| shell.clone())
        };
        self.shells = self.plates.iter().map(on).collect();
        self.measure();
    }

    /// The clay on each of the [`plates`](Self::plates).
    pub fn shells(&self) -> &[Option<Arc<Clay>>] {
        &self.shells
    }

    /// Distance to a plate with the clay on it.
    pub fn plate_distance(&self, index: usize, p: Vec3) -> f32 {
        let plate = &self.plates[index];
        let bare = plate.distance(p);
        self.shells[index].as_ref().map_or(bare, |clay| {
            bare - clay.height(plate.inside(p), bare, self.is_looking_back)
        })
    }

    /// Shows the clay as it was before the stroke that is being made, or as it is.
    pub fn look_back(&mut self, is_before: bool) {
        self.is_looking_back = is_before;
        if let Some(coat) = &mut self.coat {
            coat.look_back(is_before);
        }
    }

    /// Puts scales and the like on the skin, or takes them off. They go where the bones and
    /// the clay are now, so they have to be put on again when those change.
    pub fn set_hide(&mut self, pelt: Option<&Pelt>) {
        // Pieces are where the skin would be if it did not sink in, and `wear_at` looks there.
        let sinks = |head: &PosedHead| head.mouth.is_some_and(|mouth| mouth.folds > 0.0);
        self.hide = pelt.map(|pelt| match self.heads.iter().any(sinks) {
            true => pelt.posed(&self.without_stretched_skin()),
            false => pelt.posed(self),
        });
        self.measure();
    }

    /// Puts on what another body of the same shape and in the same pose wears.
    pub fn wear(&mut self, hide: Option<PosedPelt>) {
        self.hide = hide;
        self.measure();
    }

    pub fn hide(&self) -> Option<&PosedPelt> {
        self.hide.as_ref()
    }

    /// What the skin at a point of the surface wears. There is nothing inside of mouths.
    pub fn worn(&self, p: Vec3) -> Option<Worn> {
        self.worn_from(self.pulled(self.undrifted(p)).at)
    }

    /// The same where `p` is the place before the skin moved.
    fn worn_from(&self, p: Vec3) -> Option<Worn> {
        let hide = self.hide.as_ref()?;
        let inside = |head: &PosedHead| {
            let away = head.from_mouth(p) * head.posed.length;
            let t = (away / head.lip()).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let share = self.heads.iter().map(inside).fold(1.0, f32::min);
        let full = self.heads.iter().map(|head| head.sunk(p)).sum::<Vec3>();
        let mut worn = hide.at(p + full);
        worn.height *= share;
        Some(worn)
    }

    /// How dark it is at a point in an empty opening, from 0 outside to 1 far down.
    pub fn in_hollow(&self, p: Vec3) -> f32 {
        let q = self.undrifted(p);
        let p = p + (self.pulled(q).at - q);
        self.eyes.iter().map(|eye| eye.dark(p)).fold(0.0, f32::max)
    }

    /// The clay that it is made of, where nobody painted it.
    pub fn shades(&self) -> &Shades {
        &self.shades
    }

    /// Its hide has colors of its own, see [`Hide::in_clay`](crate::Hide::in_clay).
    pub fn set_shades(&mut self, shades: Shades) {
        self.shades = shades;
    }

    /// The color of the tooth nearest to `p`, as light.
    pub fn ivory_at(&self, p: Vec3) -> Vec3 {
        let nearest = self
            .heads
            .iter()
            .min_by(|a, b| a.bite(p).total_cmp(&b.bite(p)));
        let mouth = nearest.and_then(|head| head.mouth);
        let ivory = mouth.map_or(Mouth::IVORY, |mouth| mouth.ivory);
        self.shades.worn(Stuff::Tooth, ivory)
    }

    /// Says which clay keeps its shape when the creature moves. It goes for clay that is put
    /// on after this.
    pub fn set_stiff(&mut self, stiff: Option<Arc<Stiff>>) {
        self.stiff = stiff;
    }

    pub fn stiff(&self) -> Option<&Arc<Stiff>> {
        self.stiff.as_ref()
    }

    pub fn coat(&self) -> Option<&Coat> {
        self.coat.as_ref()
    }

    /// Whether the skin of this body, as it is now, is the same as that of `mold`, which is
    /// at rest.
    pub fn is_still(&self, mold: &Self) -> bool {
        let same = |(a, b): (&Part, &Part)| {
            a.name == b.name && a.softness == b.softness && a.posed.is_like(&b.posed)
        };
        self.parts.len() == mold.parts.len()
            && self.parts.iter().zip(&mold.parts).all(same)
            && self.folds == mold.folds
            && self.webs.len() == mold.webs.len()
            && self.heads.len() == mold.heads.len()
            && self.heads.iter().all(PosedHead::is_jaw_at_rest)
            && self.eyes.len() == mold.eyes.len()
            && self.plates.len() == mold.plates.len()
            && self
                .plates
                .iter()
                .zip(&mold.plates)
                .all(|(a, b)| a.is_like(b))
    }

    /// Replaces the sculpting that spans joints. It works in posed space, after
    /// the bones have blended, so it must be rebuilt whenever its joints move.
    pub fn set_joint_detail(&mut self, detail: Option<Arc<dyn Detail>>) {
        self.joint_detail = detail;
        self.measure();
    }

    fn measure(&mut self) {
        let around = self.parts.iter().map(|part| {
            let (center, radius) = part.posed.bounding_sphere();
            (center, radius + part.max_relief())
        });
        self.spheres = around.collect();
        let resting = self.parts.iter().map(|part| part.rest.bounding_sphere());
        self.rest_spheres = resting.collect();
        let softness = self.parts.iter().map(|part| part.softness);
        self.softest = softness.fold(0.0, f32::max);
        let spheres = || self.parts.iter().map(|part| part.posed.bounding_sphere());
        let low = spheres().fold(Vec3::INFINITY, |low, (c, r)| low.min(c - r));
        let high = spheres().fold(Vec3::NEG_INFINITY, |high, (c, r)| high.max(c + r));
        let center = (low + high) * 0.5;
        // Each blend pushes the surface out by at most a quarter of its softness. All the
        // muscles together add no more than the softest of them: the further out the
        // surface is already, the less the next one adds.
        let (mut swell, mut muscles, mut softest) = (0.0, 0.0, 0.0f32);
        for part in &self.parts {
            if part.is_muscle {
                muscles += 0.25 * part.softness;
                softest = softest.max(part.softness);
            } else {
                swell += 0.25 * part.softness;
            }
        }
        swell += softest.min(muscles);
        let reach = self
            .parts
            .iter()
            .map(|part| {
                let c = &part.posed;
                let (_, sphere) = c.bounding_sphere();
                let flesh = sphere - 0.5 * c.length();
                c.start().distance(center).max(c.end().distance(center)) + flesh + part.max_relief()
            })
            .fold(0.0, f32::max);
        let mut blend = match self.parts[1..].iter().any(|part| part.softness > 0.0) {
            true => BLEND_SLOPE,
            false => 1.0,
        };
        if self.one_skin.is_some() {
            blend *= one_skin::SQUEEZE;
        }
        let slopes = self.parts.iter().map(|part| part.slope().max(1.0) * blend);
        let slopes: Vec<f32> = slopes.collect();
        let steepest = slopes.iter().fold(1.0, |a: f32, b| a.max(*b));

        let joint_detail = self.joint_detail.as_ref();
        self.center = center;
        let rolls = self.fold_height();
        let body = reach + swell + rolls;
        let webs = self
            .webs
            .iter()
            .map(|web| web.panel.center.distance(center) + web.panel.radius + web.softness * 0.25);
        let body = webs.fold(body, |body, web| body.max(web + rolls));
        let heads = self.heads.iter().map(|head| {
            let (middle, radius) = head.bounding_sphere();
            middle.distance(center) + radius + 0.25 * head.softness * head.posed.length
        });
        let body = heads.fold(body, |body, head| body.max(head + rolls));
        let eyes = self.eyes.iter().map(|eye| {
            let (middle, radius) = eye.sphere();
            middle.distance(center) + radius
        });
        let body = eyes.fold(body, f32::max);
        let shells = || {
            let shells = self.shells.iter().map(Option::as_ref);
            self.plates.iter().zip(shells)
        };
        let plates = shells().map(|(plate, shell)| {
            plate.center.distance(center) + plate.reach() + shell.map_or(0.0, |clay| clay.high())
        });
        self.radius = plates.fold(body, f32::max)
            + self.furthest_tug()
            + max_relief(joint_detail)
            + self.coat.as_ref().map_or(0.0, |coat| coat.clay().high())
            + self.hide.as_ref().map_or(0.0, PosedPelt::high)
            + self.moved_most();
        self.flesh_slope = steepest;
        let heads = self.heads.iter().map(PosedHead::slope).fold(1.0, f32::max);
        let heads = self.eyes.iter().map(PosedEye::slope).fold(heads, f32::max);
        let plates =
            shells().map(|(plate, shell)| plate.slope() + shell.map_or(0.0, |clay| clay.slope()));
        // The clay is stretched and squeezed a little on its way.
        let clay = self.coat.as_ref();
        let clay = clay.map_or(0.0, |coat| match coat.is_still() {
            true => coat.clay().slope(),
            false => coat.stretch() * coat.clay().slope(),
        });
        let hide = self.hide.as_ref().map_or(0.0, |hide| {
            let lips = self.heads.iter().filter(|head| head.mouth.is_some());
            let lips = lips.map(|head| 1.5 * hide.high() / head.lip());
            hide.slope() + lips.fold(0.0, f32::max)
        });
        self.steepness = Steepness {
            parts: slopes,
            heads,
            folds: self.most_from_folds(Fold::slope),
            strain: self.strain(),
            plates: plates.fold(0.0, f32::max),
            cover: clay + hide + joint_detail.map_or(0.0, |detail| detail.slope()),
            drift: self.moved_slope(),
        };
        self.slope_bound = self.steepness.with(steepest);
    }

    /// The most of `value` that everything that pushes flesh out in one place comes to.
    fn most_from_folds(&self, value: impl Fn(&Fold) -> f32) -> f32 {
        let around = |fold: &Fold| {
            let near = |other: &&Fold| fold.touches(other);
            let folds = self.folds.iter().flatten().filter(near).map(&value);
            // Adds up the way that the relief does, and so does its slope at most.
            let contacts = self.contacts().iter().filter(near);
            let contacts = contacts.map(|fold| value(fold).powi(4));
            folds.sum::<f32>() + contacts.sum::<f32>().sqrt().sqrt()
        };
        self.squeezes().map(around).fold(0.0, f32::max)
    }

    /// The same flesh, which is quicker to measure from now on. It finds out what is near
    /// where when that is first needed, so it is worth it only for something that measures a
    /// lot. Do not change it afterwards.
    pub fn with_shortcuts(mut self) -> Self {
        self.shortcuts = Some(Arc::new(Shortcuts::new(&self)));
        self.one_skin = self
            .one_skin
            .map(|skin| Arc::new((*skin).clone().with_shortcuts()));
        self
    }

    pub(crate) fn without_shortcuts(self) -> Self {
        Self {
            shortcuts: None,
            ..self
        }
    }

    /// Those of some parts that can matter to the skin anywhere in a cube.
    fn reaching(&self, some: &[usize], corner: Vec3, side: f32) -> Vec<usize> {
        let middle = corner + 0.5 * side;
        let around = 0.5 * side * 3.0f32.sqrt();
        let mut skin = f32::INFINITY;
        let least = some.iter().map(|i| {
            let part = &self.parts[*i];
            let away = part.posed.distance(middle);
            let change = away.slope * around;
            skin = skin.min(away.value + change);
            (*i, away.value - change - part.max_relief())
        });
        let least: Vec<(usize, f32)> = least.collect();
        // What is out of reach of the flesh can still pull on something that is not.
        let soft = least
            .iter()
            .map(|(i, least)| (self.parts[*i].softness, least));
        let near = soft.filter(|(soft, least)| **least < skin + 2.0 * soft);
        let most = near.map(|(soft, _)| soft).fold(0.0, f32::max);
        let reaching = least.into_iter().filter(|(i, least)| {
            let soft = self.parts[*i].softness.max(most);
            *least < skin + 2.0 * soft
        });
        reaching.map(|(i, _)| i).collect()
    }

    pub fn distance(&self, p: Vec3) -> Distance {
        Distance {
            value: self.away_from(p, self.plates.iter(), 0..self.plates.len()),
            // Skipped bones count too: a step from here may end up next to one.
            slope: self.slope_bound,
        }
    }

    /// Distance to what shows, where only `over` can change the skin and only `hard` shows
    /// through it.
    fn away_from<'a>(
        &self,
        p: Vec3,
        over: impl Iterator<Item = &'a PosedPlate>,
        hard: impl Iterator<Item = usize>,
    ) -> f32 {
        // What marks the skin goes along with it.
        let q = self.undrifted(p);
        let (mut skin, mut hard) = (self.skin_among(p, q, over), self.hard_among(p, hard));
        if let Some(detail) = &self.joint_detail {
            skin -= detail.relief(self.untugged(q));
            hard -= detail.plate_relief(p);
        }
        skin.min(hard)
    }

    /// The body as something sees it that stays within `radius` of `center`, and does not care
    /// what is more than `room` away from it.
    pub fn around(&self, center: Vec3, radius: f32, room: f32) -> Around<'_> {
        let near = |i: &usize| {
            let high = self.shells[*i].as_ref().map_or(0.0, |clay| clay.high());
            self.plates[*i].at_least(center) - high < radius + room
        };
        let over = |i: &usize| {
            let plate = &self.plates[*i];
            let touches = plate.touches() - plate.radius;
            plate.at_least(center) < radius + (room + touches).max(touches)
        };
        let all = 0..self.plates.len();
        let mut hard: Vec<usize> = all.clone().filter(near).collect();
        // Once the nearest is measured, most others need not be.
        let away = |i: &usize| self.plates[*i].at_least(center);
        hard.sort_by(|a, b| away(a).total_cmp(&away(b)));
        Around {
            field: self,
            center,
            radius,
            room,
            hard,
            over: all.filter(over).collect(),
        }
    }

    /// Distance to the skin as one whole, for a mesh. It lies over the plates that are
    /// under it, and those that came through stick out of it without a wound. There are
    /// no scars on it.
    pub fn whole_skin(&self, p: Vec3) -> f32 {
        let covered = self.plates.iter().filter(|plate| plate.peel <= 0.0);
        let pulled = self.pulled(p);
        let mut skin = self.draped(p, pulled, covered);
        // The flesh swells up around those that came through all the same.
        for plate in self.plates.iter().filter(|plate| plate.peel > 0.0) {
            if plate.bulge > 0.0 && plate.at_least(p) < plate.collar {
                skin = plate.swollen(skin, plate.distance(p));
            }
        }
        self.coated(pulled.at, self.lidded(pulled.at, skin))
    }

    /// Distance to the body as it is without plates and detail.
    pub(crate) fn body(&self, p: Vec3) -> f32 {
        self.flesh(self.pulled(p))
    }

    fn flesh(&self, pulled: Pulled) -> f32 {
        let p = pulled.at;
        let shortcuts = self.shortcuts.as_ref();
        let near = shortcuts.and_then(|shortcuts| shortcuts.near(self, p));
        let nearest = if let Some(skin) = &self.one_skin {
            self.muscled(self.boned(skin, p), p)
        } else if let Some(Near {
            members, groups, ..
        }) = near
        {
            let mut memo = [[None; 2]; MEMO];
            groups.iter().fold(f32::INFINITY, |nearest, group| {
                let group = group.iter().map(|i| (*i, members[*i]));
                let blend = self.blend(group, &mut memo, p, 0.0, nearest, |_, _| {});
                nearest.min(blend.value)
            })
        } else {
            self.groups().iter().fold(f32::INFINITY, |nearest, group| {
                nearest.min(self.group_height(group, p, nearest))
            })
        };
        let nearest = self.webs.iter().fold(nearest, |nearest, web| {
            // Further away than this it does not reach past the flesh.
            if web.panel.at_least(p) >= nearest + web.softness {
                return nearest;
            }
            nearest.min(self.web_height(web, p))
        });
        let heads = self.heads.iter().enumerate();
        let heads = heads.filter(|(_, head)| self.one_skin.is_none() || !head.is_one_with_skin());
        let nearest = heads.fold(nearest, |nearest, (i, head)| {
            head.melt(nearest, p, pulled.lips_of(i))
        });
        match &self.one_skin {
            Some(_) => nearest,
            None => nearest - self.squeezed(p),
        }
    }

    /// Distance to the one skin without the muscles, creased on the inside of hard bends.
    fn boned(&self, skin: &OneSkin, p: Vec3) -> f32 {
        let crease = skin.crease(p);
        let bent = if crease < 1.0 { skin.distance(p) } else { 0.0 };
        let stiff = if crease > 0.0 { self.as_stiff(p) } else { 0.0 };
        bent + crease * (stiff - bent)
    }

    /// Distance to the flesh of the bones as if each of them were stiff.
    fn as_stiff(&self, p: Vec3) -> f32 {
        self.groups().iter().fold(f32::INFINITY, |nearest, group| {
            let bones = group.iter().copied().enumerate();
            let bones = bones.filter(|(_, member)| !self.parts[member.part].is_muscle);
            let blend = self.blend(bones, &mut [], p, 0.0, nearest, |_, _| {});
            nearest.min(blend.value)
        })
    }

    /// Lays the muscles on the flesh of the bones, which is `flesh` away from `p`.
    fn muscled(&self, flesh: f32, p: Vec3) -> f32 {
        let mut total = Distance {
            value: flesh,
            slope: 1.0,
        };
        let (mut under, mut strand) = (total, 0);
        for (part, next) in self.parts.iter().zip(&self.strands) {
            if !part.is_muscle {
                continue;
            }
            if *next != strand {
                (under, strand) = (total, *next);
            }
            let (center, radius) = part.posed.bounding_sphere();
            if p.distance(center) - radius - part.max_relief() < total.value + part.softness {
                let away = Distance {
                    value: part.height_within(p, [0.0, 1.0]),
                    slope: part.slope(),
                };
                let ball = part.start_ball(p);
                let blend = melt(under, away, part.softness, ball, part.seam());
                total.value = total.value.min(blend.distance.value);
            }
        }
        total.value
    }

    /// Distance to the skin with the clay on it, and what it wears. At `p` is the skin that
    /// was at `q` before it moved. It slides over what does not move.
    fn skin(&self, p: Vec3, q: Vec3) -> f32 {
        self.skin_among(p, q, self.plates.iter())
    }

    fn skin_among<'a>(
        &self,
        p: Vec3,
        q: Vec3,
        plates: impl Iterator<Item = &'a PosedPlate>,
    ) -> f32 {
        let pulled = self.pulled(q);
        let bare = self.skin_under_clay(p, q, pulled, plates);
        let coated = self.coated(pulled.at, bare);
        let skin = self.reopened(p + (pulled.at - q), bare, coated);
        let Some(hide) = &self.hide else {
            return skin;
        };
        // Further out it does not matter which piece is near.
        if skin > 2.0 * hide.high() {
            return skin - hide.high();
        }
        skin - self.worn_from(pulled.at).map_or(0.0, |worn| worn.height)
    }

    pub(crate) fn coated(&self, p: Vec3, skin: f32) -> f32 {
        match &self.coat {
            Some(coat) => skin - coat.height(p, skin),
            None => skin,
        }
    }

    /// Cuts empty openings again that clay has filled. `bare` is the skin under it.
    fn reopened(&self, p: Vec3, bare: f32, coated: f32) -> f32 {
        let holes = self.eyes.iter().filter(|eye| eye.stays_open);
        holes.fold(coated, |skin, eye| eye.reopened(p, skin, bare - coated))
    }

    /// Distance to the skin without clay, draped over the plates or torn open around them.
    pub fn bare_skin(&self, p: Vec3) -> f32 {
        self.skin_under_clay(p, p, self.pulled(p), self.plates.iter())
    }

    fn skin_under_clay<'a>(
        &self,
        p: Vec3,
        q: Vec3,
        pulled: Pulled,
        plates: impl Iterator<Item = &'a PosedPlate>,
    ) -> f32 {
        // Lids stay on their eyes, except for what pulls at them.
        let lids = p + (pulled.at - q);
        self.lidded(lids, self.draped(p, pulled, plates))
    }

    /// Wraps the lids around the eyes in skin that is `skin` away from `p`.
    fn lidded(&self, p: Vec3, skin: f32) -> f32 {
        let eyes = self.eyes.iter();
        eyes.fold(skin, |skin, eye| eye.lids(p, skin))
    }

    /// Plates stay where they are when the skin over them is pulled.
    fn draped<'a>(
        &self,
        p: Vec3,
        pulled: Pulled,
        plates: impl Iterator<Item = &'a PosedPlate>,
    ) -> f32 {
        let mut skin = self.flesh(pulled);
        for plate in plates {
            // Further away it neither lifts the skin nor shows through.
            if plate.matters(p, skin) {
                skin = plate.drape(p, skin, plate.distance(p));
            }
        }
        skin
    }

    /// Distance to the nearest plate itself.
    fn hard(&self, p: Vec3) -> f32 {
        self.hard_among(p, 0..self.plates.len())
    }

    /// The same with only some of the plates.
    fn hard_among(&self, p: Vec3, plates: impl Iterator<Item = usize>) -> f32 {
        let mut hard = f32::INFINITY;
        for i in plates {
            let plate = &self.plates[i];
            let high = self.shells[i].as_ref().map_or(0.0, |clay| clay.high());
            if plate.at_least(p) - high < hard {
                hard = hard.min(self.plate_distance(i, p));
            }
        }
        let heads = self.heads.iter();
        let hard = heads.fold(hard, |hard, head| hard.min(head.bite(p)));
        let eyes = self.eyes.iter();
        eyes.fold(hard, |hard, eye| hard.min(eye.ball(p)))
    }

    /// The plate that shows at a point of the surface, if it is not skin.
    pub fn plate_at(&self, p: Vec3) -> Option<&PosedPlate> {
        let nearest = self.plates.iter().enumerate();
        let nearest = nearest.map(|(i, plate)| (plate, self.plate_distance(i, p)));
        let (plate, hard) = nearest.min_by(|a, b| a.1.total_cmp(&b.1))?;
        (hard < self.skin(p, self.undrifted(p))).then_some(plate)
    }

    /// Distance to the resting body, without plates and detail.
    pub fn body_at_rest(&self, p: Vec3) -> f32 {
        self.resting(p, |_| true)
    }

    /// The same with only some of the parts.
    fn resting(&self, p: Vec3, is_in: impl Fn(&Part) -> bool) -> f32 {
        self.resting_within(p, is_in, PULL * self.softest)
    }

    fn resting_within(&self, p: Vec3, is_in: impl Fn(&Part) -> bool, pull: f32) -> f32 {
        // Nothing much further away than the part with the nearest sphere can matter.
        let away = |i: usize| {
            let (center, radius) = self.rest_spheres[i];
            p.distance(center) - radius
        };
        let is_in = |part: &Part| part.rooting != Rooting::Hidden && is_in(part);
        let mut first = (None, f32::INFINITY);
        for (i, part) in self.parts.iter().enumerate() {
            let away = away(i);
            if away < first.1 && is_in(part) {
                first = (Some(i), away);
            }
        }
        let skin = first
            .0
            .map_or(0.0, |i| self.parts[i].rest.distance(p).value);
        // The nearest one itself must not get lost to rounding.
        let far = skin + pull + 1e-4;
        let parts = (0..self.parts.len()).filter(|i| away(*i) <= far && is_in(&self.parts[*i]));
        let parts = parts.map(|i| (&self.parts[i], self.strands[i]));
        // The first piece of a muscle can be out of reach when the next is not.
        let mut strand = 0;
        let mut total = Distance {
            value: 1e6,
            slope: 1.0,
        };
        let mut under = total;
        for (part, piece) in parts {
            if !part.continues || piece != strand {
                under = total;
            }
            strand = piece;
            let ball = if part.is_muscle {
                NO_BALL
            } else {
                part.rest.start_ball(p)
            };
            let melted = melt(
                under,
                part.rest.distance(p),
                part.softness,
                ball,
                part.seam(),
            );
            total.value = total.value.min(melted.distance.value);
        }
        let heads = self.heads.iter();
        heads.fold(total.value, |flesh, head| head.melt_at_rest(flesh, p))
    }

    /// Stands for each part of the resting body.
    pub(crate) fn rest_keys(&self) -> Vec<Key> {
        let keys = self.parts.iter().map(|part| {
            let mut digest = Digest::new();
            part.rest.digest(&mut digest);
            digest.put((
                &part.name,
                part.is_muscle,
                part.continues,
                part.rooting as u8,
            ));
            // Joints that are bent melt less, and that counts here too.
            digest.number(part.softness).key()
        });
        keys.collect()
    }

    /// Those that can matter to the resting skin within `reach` of a point, if that is no
    /// deeper in the flesh than the thickest bone is thick.
    pub(crate) fn resting_near(&self, p: Vec3, reach: f32) -> impl Iterator<Item = usize> {
        let radii = self.parts.iter().flat_map(|part| part.rest.radii());
        let thick = radii.fold(0.0, f32::max);
        let far = reach + 2.0 * thick + PULL * self.softest + 1e-3;
        let spheres = self.rest_spheres.iter().enumerate();
        let near = spheres.filter(move |(_, (center, radius))| center.distance(p) - radius < far);
        near.map(|(i, _)| i)
    }

    /// The softest of all parts. How far away anything can matter goes by it.
    pub(crate) fn softest(&self) -> f32 {
        self.softest
    }

    /// Something longer than the resting body.
    pub(crate) fn rest_size(&self) -> f32 {
        let spheres = || self.rest_spheres.iter();
        let low = spheres().fold(Vec3::INFINITY, |low, (c, r)| low.min(c - r));
        let high = spheres().fold(Vec3::NEG_INFINITY, |high, (c, r)| high.max(c + r));
        let heads = self.heads.iter().map(|head| head.rest.length);
        low.distance(high) + 2.0 * heads.fold(0.0, f32::max)
    }

    /// Moves `p` onto the body, below any plates.
    pub fn settle(&self, p: Vec3) -> Vec3 {
        descend(p, |p| self.body(p))
    }

    /// Moves `p` onto what shows, with all that lies on the body. Where that is too rough to get
    /// there, it ends as close as it came.
    pub(crate) fn settle_on_top(&self, p: Vec3) -> Vec3 {
        let gap = |p: Vec3| self.distance(p).value;
        let mut at = (gap(p), p);
        let mut best = at;
        let far = 4.0 * at.0.abs() + 1e-3;
        for _ in 0..48 {
            if best.0.abs() < 1e-5 {
                break;
            }
            // From far away, small bumps must not lead it aside.
            let h = (0.25 * at.0.abs()).clamp(1e-4, 0.05);
            let along = |e: Vec3| gap(at.1 + e * h) - gap(at.1 - e * h);
            let out = Vec3::new(along(Vec3::X), along(Vec3::Y), along(Vec3::Z));
            let there = at.1 - out.normalize_or(Vec3::Y) * (0.7 * at.0);
            // In a crease that it can't get to the bottom of, it would wander off, and end up
            // somewhere else for the smallest change.
            if there.distance(p) > far {
                break;
            }
            at = (gap(there), there);
            if at.0.abs() < best.0.abs() {
                best = at;
            }
        }
        best.1
    }

    /// The closest point of the resting skin.
    pub fn settle_at_rest(&self, p: Vec3) -> Vec3 {
        descend(p, |p| self.body_at_rest(p))
    }

    /// Where something lies on the resting skin that was laid at `p`, before a strung muscle
    /// may have grown over it: straight above that. The closest skin can be around the side
    /// of the muscle, or on its far end. What `is_buried` stays under muscles that it was
    /// not laid on, like a rib.
    pub(crate) fn surface_at_rest(&self, p: Vec3, is_buried: bool) -> Vec3 {
        let is_strap = |part: &Part| part.is_muscle && part.name.contains("/strap/");
        let bare = |p: Vec3| self.resting(p, |part| !is_strap(part));
        let height = bare(p);
        if !self.parts.iter().any(is_strap) || self.body_at_rest(p) > height - 1e-6 {
            return self.settle_at_rest(p);
        }
        let foot = descend(p, bare);
        let out = gradient(foot, bare).normalize_or(Vec3::Y);
        let mut top = 0.0;
        for _ in 0..64 {
            let gap = self.body_at_rest(foot + out * top);
            if gap > -1e-6 {
                break;
            }
            top -= gap;
        }
        if is_buried {
            // One laid on the muscle still goes up and down with it.
            let laid = height.clamp(0.0, top);
            let on = (laid / ON_TOP).min(1.0);
            top = laid + (top - laid) * on * on * (3.0 - 2.0 * on);
        }
        foot + out * top
    }

    pub(crate) fn normal(&self, p: Vec3) -> Vec3 {
        gradient(p, |p| self.body(p)).normalize_or(Vec3::Y)
    }

    /// The way out of the resting body.
    pub fn normal_at_rest(&self, p: Vec3) -> Vec3 {
        gradient(p, |p| self.body_at_rest(p)).normalize_or(Vec3::Y)
    }

    /// Moves a point of the body straight out onto the skin that lies on it there.
    pub(crate) fn lay_down(&self, p: Vec3) -> Vec3 {
        let near = self.plates.iter().filter(|plate| {
            let away = p.distance(plate.center);
            away < plate.reach() + plate.softness
        });
        let clay = self.coat.as_ref().map_or(0.0, |coat| coat.clay().high());
        let high = near.map(PosedPlate::cover).fold(0.0, f32::max) + clay;
        if high == 0.0 && self.coat.is_none() {
            return p;
        }
        let out = gradient(p, |p| self.body(p)).normalize_or_zero();
        // From outside in, so that it lands on the top of a bump.
        let mut above = high;
        let low = high.max(self.coat.as_ref().map_or(0.0, |coat| coat.clay().depth()));
        let gap = |above: f32| {
            let there = p + out * above;
            self.skin(there, there)
        };
        // Skin that was pulled far has a slope bound so steep that steps which can never go too
        // far would take a thousand. So these can, and then it is in between.
        let (mut over, mut under) = (above, None);
        for _ in 0..48 {
            let gap = gap(above);
            if gap.abs() < 2e-5 || above < -low {
                break;
            }
            if gap < 0.0 {
                under = Some(above);
                break;
            }
            over = above;
            above -= 0.5 * gap;
        }
        if let Some(mut under) = under {
            for _ in 0..16 {
                let middle = 0.5 * (over + under);
                match gap(middle) < 0.0 {
                    true => under = middle,
                    false => over = middle,
                }
            }
            above = over;
        }
        p + out * above
    }

    /// Each bone's share of the flesh at `p`, in blend order. Bones without a
    /// share are left out, and the shares add up to 1. Muscles are passed over, as
    /// if there were only bones.
    ///
    /// `width` widens joints that are crisper than it. Zero gives the shares of
    /// the surface itself. Anything that must stretch smoothly over a joint, such
    /// as a stroke, needs at least twice the bone's radius.
    pub fn weights(&self, p: Vec3, width: f32) -> Vec<(&Part, f32)> {
        let mut weights = Vec::new();
        let bones = (0..self.parts.len()).filter(|i| !self.parts[*i].is_muscle);
        let away = |i: usize| self.parts[i].distance(p).value;
        let nearest = bones.clone().min_by(|a, b| away(*a).total_cmp(&away(*b)));
        let Some(nearest) = nearest else {
            return weights;
        };
        // Flesh that only touches has no share. This goes by the anatomy and not by the
        // pose, or the shares could jump on the way along a limb.
        let bones = bones.filter(|i| self.layout.is_skin_shared(nearest, *i));
        let bones = bones.map(Member::whole);
        self.blend(
            bones.enumerate(),
            &mut [],
            p,
            width,
            f32::INFINITY,
            |part, share| {
                for (_, weight) in &mut weights {
                    *weight *= 1.0 - share;
                }
                weights.push((part, share));
            },
        );
        weights.retain(|(_, weight)| *weight > 0.0);
        weights
    }

    /// Distance to one group, or something above `nearest` if it is further than that.
    fn group_height(&self, group: &[Member], p: Vec3, nearest: f32) -> f32 {
        self.blend(
            group.iter().copied().enumerate(),
            &mut [],
            p,
            0.0,
            nearest,
            |_, _| {},
        )
        .value
    }

    /// Blends the bones around `p`, reporting each one's share as it joins. Those that
    /// only matter further away than `nearest` may be left out. Members come with their place
    /// in the `memo`, which may be too short for them.
    fn blend<'a>(
        &'a self,
        members: impl Iterator<Item = (usize, Member)>,
        memo: &mut Memo,
        p: Vec3,
        width: f32,
        nearest: f32,
        mut joined: impl FnMut(&'a Part, f32),
    ) -> Distance {
        let mut total = Distance {
            value: 1e6,
            slope: 1.0,
        };
        let mut is_first = true;
        // What the muscle at hand lies on. Its pieces all melt into that, and the
        // nearest of the results is the whole muscle melted in once.
        let mut under = total;
        let mut strand = 0;
        for (place, Member { part, span }) in members {
            let next = self.strands[part];
            if next == 0 || next != strand {
                (under, strand) = (total, next);
            }
            let (center, radius) = self.spheres[part];
            let part = &self.parts[part];
            let softness = part.softness.max(width);
            // A bone this far beyond the flesh so far cannot change the blend.
            // Comparing with the running result keeps skipping exact. Comparing
            // with the nearest bone overall would drop bones that still matter
            // to a blend further down the chain.
            let at_least = p.distance(center) - radius;
            if at_least >= (total.value + softness).min(nearest + 2.0 * softness) {
                continue;
            }
            let mut memo = memo.get_mut(place);
            let mut measure = |what: usize, work: &dyn Fn() -> f32| match &mut memo {
                Some(known) => *known[what].get_or_insert_with(work),
                None => work(),
            };
            let away = Distance {
                value: measure(0, &|| part.height_within(p, span)),
                slope: part.slope(),
            };
            if std::mem::take(&mut is_first) {
                total = away;
                joined(part, 1.0);
                continue;
            }
            let ball = measure(1, &|| part.start_ball(p));
            let blend = melt(under, away, softness, ball, part.seam());
            total = Distance {
                value: blend.distance.value.min(total.value),
                slope: blend.distance.slope.max(total.slope),
            };
            joined(part, blend.share);
        }
        total
    }

    /// Where a ray first meets the surface. `ray` must have unit length.
    pub fn raycast(&self, origin: Vec3, ray: Vec3) -> Option<Vec3> {
        let from_center = origin - self.center;
        let middle = -from_center.dot(ray);
        let half = middle * middle - from_center.length_squared() + self.radius * self.radius;
        if half <= 0.0 {
            return None;
        }
        let end = middle + half.sqrt();
        let mut t = (middle - half.sqrt()).max(0.0);
        let mut before = None;
        for _ in 0..512 {
            if t >= end {
                return None;
            }
            let p = origin + ray * t;
            let distance = self.distance(p);
            if distance.value < 5e-5 {
                // Clay only counts close to the skin, so a step from further away can end
                // inside it.
                let is_inside = distance.value < -5e-5;
                let from = before.filter(|_| is_inside).unwrap_or(t);
                return Some(origin + ray * self.way_in(origin, ray, [from, t]));
            }
            before = Some(t);
            t += distance.value / self.slope_within(p, distance.value);
        }
        None
    }

    /// The same, but only at every so many micrometers along the ray. How far apart the looks on
    /// the way there are depends on all clay, also on what is still on its way. Where the same
    /// hand puts a stroke must not.
    pub fn raycast_evenly(&self, origin: Vec3, ray: Vec3) -> Option<Vec3> {
        const STEP: f32 = 1e-5;
        /// It is never this far off, unless the ray just grazes the skin.
        const MOST: i32 = 64;
        let hit = self.raycast(origin, ray)?;
        let first = ((hit - origin).dot(ray) / STEP).round() as i32;
        let at = |i: i32| origin + ray * (i as f32 * STEP);
        let is_out = |i: i32| self.distance(at(i)).value > 0.0;
        let step = match is_out(first) {
            true => (first + 1..first + MOST).find(|i| !is_out(*i)),
            false => (first - MOST..first)
                .rev()
                .find(|i| is_out(*i))
                .map(|i| i + 1),
        };
        Some(at(step.unwrap_or(first)))
    }

    /// Where a ray goes in between a place outside and one inside.
    fn way_in(&self, origin: Vec3, ray: Vec3, [mut outside, mut inside]: [f32; 2]) -> f32 {
        while inside - outside > 2e-5 {
            let middle = 0.5 * (outside + inside);
            if middle <= outside || middle >= inside {
                break;
            }
            match self.distance(origin + ray * middle).value > 0.0 {
                true => outside = middle,
                false => inside = middle,
            }
        }
        inside
    }

    /// The most that distances change per unit travelled, no further than `reach` from
    /// `p`. One steep part does not slow down rays that pass far from it.
    fn slope_within(&self, p: Vec3, reach: f32) -> f32 {
        let reach = reach + PULL * self.softest;
        let parts = self.spheres.iter().zip(&self.steepness.parts);
        let near = parts.filter(|((center, radius), _)| p.distance(*center) < radius + reach);
        self.steepness
            .with(near.map(|(_, slope)| *slope).fold(1.0, f32::max))
    }

    /// Where a ray that misses comes closest, if that is within `spread` times as far away as
    /// the place itself, so within so many pixels of an image. Much faster than
    /// [`Flesh::closest_on_ray`] for a ray that is nowhere near.
    pub fn beside_ray(&self, origin: Vec3, ray: Vec3, spread: f32) -> Option<Vec3> {
        let from_center = origin - self.center;
        let middle = -from_center.dot(ray);
        let radius = self.radius + spread * from_center.length();
        let half = middle * middle - from_center.length_squared() + radius * radius;
        if half <= 0.0 {
            return None;
        }
        let end = middle + half.sqrt();
        let mut t = (middle - half.sqrt()).max(1e-3);
        let mut best: Option<(f32, f32)> = None;
        for _ in 0..256 {
            if t >= end {
                break;
            }
            let p = origin + ray * t;
            let away = self.distance(p).value;
            let ratio = away / t;
            let sure = away / self.slope_within(p, away);
            if ratio <= spread {
                if best.is_none_or(|(least, _)| ratio < least) {
                    best = Some((ratio, t));
                }
                // Past the first edge that is this close.
                t += (0.5 * sure).max(1e-4);
            } else if best.is_some() {
                break;
            } else {
                // Nothing in between can be close enough.
                t += ((sure - spread * t) / (1.0 + spread)).max(0.1 * sure);
            }
        }
        best.map(|(_, t)| origin + ray * t)
    }

    /// The point of a ray that comes closest to the surface, or where it meets it.
    /// `ray` must have unit length.
    pub fn closest_on_ray(&self, origin: Vec3, ray: Vec3) -> Vec3 {
        if let Some(hit) = self.raycast(origin, ray) {
            return hit;
        }
        const STEPS: usize = 48;
        let middle = (self.center - origin).dot(ray);
        let away = |t: f32| self.distance(origin + ray * t).value;
        let at = |i: usize| middle + self.radius * (2.0 * i as f32 / STEPS as f32 - 1.0);
        let nearest = (0..=STEPS).map(at);
        let nearest = nearest.min_by(|a, b| away(*a).total_cmp(&away(*b)));
        let mut nearest = nearest.unwrap_or(middle);
        let mut step = self.radius / STEPS as f32;
        for _ in 0..10 {
            let around = [nearest, nearest - step, nearest + step];
            let best = around
                .into_iter()
                .min_by(|a, b| away(*a).total_cmp(&away(*b)));
            nearest = best.unwrap_or(nearest);
            step *= 0.5;
        }
        origin + ray * nearest
    }

    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    pub fn part(&self, name: &str) -> Option<&Part> {
        self.parts.iter().find(|part| &*part.name == name)
    }

    /// Replaces one bone's own sculpting. Returns false if there is no such bone.
    pub fn set_detail(&mut self, name: &str, detail: Option<Arc<dyn Detail>>) -> bool {
        let Some(part) = self.parts.iter_mut().find(|part| &*part.name == name) else {
            return false;
        };
        part.detail = detail;
        self.measure();
        true
    }

    /// The most that folds push the flesh out in one place.
    pub fn fold_height(&self) -> f32 {
        self.most_from_folds(|fold| fold.height)
    }

    /// The slope away from any [`Fold`], without detail that spans joints.
    pub fn flesh_slope(&self) -> f32 {
        self.flesh_slope
    }

    /// The most that the distance to each part changes per unit travelled, and how far away
    /// from its skin one can still pull on others. `None` where that says too little, because
    /// something else stretches the flesh as well.
    pub fn slopes_apart(&self) -> Option<(&[f32], f32)> {
        let is_plain = self.drift.is_none() && self.tugs.is_empty() && self.one_skin().is_none();
        is_plain.then_some((&self.steepness.parts, PULL * self.softest))
    }

    /// The slope that [`distance`](Self::distance) reports everywhere.
    pub fn slope_bound(&self) -> f32 {
        self.slope_bound
    }

    /// The pieces of a [`Strap`](crate::Strap), from its first end to its last.
    pub fn strap(&self, name: &str) -> impl Iterator<Item = &Part> {
        self.parts.iter().filter(move |part| {
            let of = part.name.split_once("/strap/");
            of.is_some_and(|(strap, _)| strap == name)
        })
    }

    /// The line that a strap runs along in the pose: how far along it, from 0 to 1, and
    /// where that is. Empty if there is no such strap.
    pub fn strap_line(&self, name: &str) -> Vec<(f32, Vec3)> {
        let pieces: Vec<_> = self.strap(name).collect();
        let (Some(first), Some(last)) = (pieces.first(), pieces.last()) else {
            return Vec::new();
        };
        let from = first.rest.start();
        let chord = last.rest.end() - from;
        let along = |p: Vec3| (p - from).dot(chord) / chord.length_squared().max(1e-12);
        let ends = pieces
            .iter()
            .map(|piece| (along(piece.rest.end()), piece.posed.end()));
        std::iter::once((0.0, first.posed.start()))
            .chain(ends)
            .collect()
    }

    /// The strap whose flesh a point on the surface belongs to, and how far along the
    /// strap that is.
    pub fn strap_at(&self, p: Vec3) -> Option<(&str, f32)> {
        let away = |part: &Part| part.posed.distance(p).value;
        let nearest = self
            .parts
            .iter()
            .min_by(|a, b| away(a).total_cmp(&away(b)))?;
        let (name, piece) = nearest.name.split_once("/strap/")?;
        let line = self.strap_line(name);
        let piece: usize = piece.parse().ok()?;
        let (from, to) = (line.get(piece)?.0, line.get(piece + 1)?.0);
        Some((name, from + (to - from) * nearest.posed.coords(p).t))
    }

    /// The lowest and the highest corner of a box that contains the whole surface. Often a
    /// much tighter fit than the [sphere](Self::bounding_sphere).
    pub fn bounding_box(&self) -> (Vec3, Vec3) {
        let coat = self.coat.as_ref().map_or(0.0, |coat| coat.clay().high());
        // What many blends in one place add up to.
        let softest = self.parts.iter().map(|part| part.softness);
        let swell = softest.fold(0.0, f32::max) + self.fold_height();
        let parts = self.parts.iter().map(|part| {
            let (center, radius) = part.posed.bounding_sphere();
            (center, radius + swell + part.max_relief())
        });
        let webs = self.webs.iter().map(|web| {
            let radius = web.panel.radius + 0.25 * web.softness;
            (web.panel.center, radius + swell)
        });
        let heads = self.heads.iter().map(|head| {
            let (middle, radius) = head.bounding_sphere();
            let blend = 0.25 * head.softness * head.posed.length;
            (middle, radius + blend + swell)
        });
        let plates = self.plates.iter().zip(&self.shells).map(|(plate, shell)| {
            let clay = shell.as_ref().map_or(0.0, |clay| clay.high());
            (plate.center, plate.reach() + clay)
        });
        let eyes = self.eyes.iter().map(|eye| eye.sphere());
        let worn = self.hide.as_ref().map_or(0.0, |hide| hide.high());
        let drift = self.moved_most();
        let more =
            coat + worn + drift + max_relief(self.joint_detail.as_ref()) + self.furthest_tug();
        let spheres = parts.chain(webs).chain(heads).chain(plates).chain(eyes);
        let (low, high) = spheres.fold(
            (Vec3::INFINITY, Vec3::NEG_INFINITY),
            |(low, high), (c, r)| (low.min(c - r - more), high.max(c + r + more)),
        );
        let (center, radius) = self.bounding_sphere();
        (low.max(center - radius), high.min(center + radius))
    }

    /// Center and radius of a sphere that contains the whole surface.
    pub fn bounding_sphere(&self) -> (Vec3, f32) {
        (self.center, self.radius)
    }
}

/// Moves `p` onto the surface where `distance` is zero, along the steepest way.
pub(crate) fn descend(mut p: Vec3, distance: impl Fn(Vec3) -> f32) -> Vec3 {
    for _ in 0..16 {
        let value = distance(p);
        if value.abs() < 2e-5 {
            break;
        }
        let slope = gradient(p, &distance);
        // Deep inside, between two bones, the slope can vanish.
        p -= slope * (value / slope.length_squared().max(0.25));
    }
    p
}

fn gradient(p: Vec3, distance: impl Fn(Vec3) -> f32) -> Vec3 {
    const H: f32 = 5e-4;
    let along = |e: Vec3| distance(p + e * H) - distance(p - e * H);
    Vec3::new(along(Vec3::X), along(Vec3::Y), along(Vec3::Z)) / (2.0 * H)
}

fn max_relief(detail: Option<&Arc<dyn Detail>>) -> f32 {
    detail.map_or(0.0, |detail| detail.max_relief().max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Armature, Bone, Joint, Pose, Strap};

    #[test]
    fn what_is_far_away_does_not_matter() {
        let joint = |x: f32, y: f32| Joint::new(Vec3::new(x, y, 0.0), 0.05, 0.05);
        let mut body = Armature::new("hip", joint(0.0, 0.0));
        let chest = body.grow(Armature::ROOT, "chest", joint(0.0, 0.4), Bone::default());
        let elbow = body.grow(chest, "elbow", joint(0.3, 0.45), Bone::default());
        body.grow(elbow, "hand", joint(0.35, 0.2), Bone::default());
        body.grow(Armature::ROOT, "knee", joint(0.1, -0.4), Bone::default());
        let flesh = body.compile().unwrap();
        let on = |x: f32, y: f32| {
            let from = Vec3::new(x, y, 1.0);
            flesh.raycast(from, Vec3::NEG_Z).unwrap()
        };
        for (i, ends) in [
            [on(0.0, 0.1), on(0.2, 0.43)],
            [on(0.01, 0.2), on(0.32, 0.35)],
            [on(0.0, 0.05), on(0.07, -0.3)],
        ]
        .into_iter()
        .enumerate()
        {
            let mut strap = Strap::between(format!("m{i}"), &flesh, ends).unwrap();
            strap.soft = 0.5 * i as f32;
            body.add_strap(strap);
        }
        let flesh = body.compile_posed(&Pose::default()).unwrap();
        let mut seed = 7u32;
        let mut roll = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1 << 24) as f32
        };
        // A ball by itself, right on its skin.
        let ball = Armature::new("ball", Joint::new(Vec3::ZERO, 0.1, 0.03));
        let ball = ball.compile().unwrap();
        for i in 0..100 {
            let on = Vec3::new(roll() - 0.5, roll() - 0.5, 0.3).normalize() * 0.1;
            assert!(ball.body_at_rest(on).abs() < 1e-6, "{i}");
        }
        for _ in 0..4000 {
            let p = Vec3::new(roll() - 0.3, 1.4 * roll() - 0.7, 0.4 * roll() - 0.2);
            let all = flesh.resting_within(p, |_| true, 1e6);
            let near = flesh.body_at_rest(p);
            assert!((all - near).abs() < 1e-6, "{p}: {all} {near}");
            let slope = flesh.slope_within(p, 0.1);
            assert!(slope <= flesh.slope_bound() + 1e-6);
        }
    }
}
