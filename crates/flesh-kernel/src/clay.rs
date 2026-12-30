//! Sculpting, as a layer of clay on the skin.
//!
//! The clay is how much the sculpted surface stands out from the live flesh, kept on a
//! grid around the body at rest. That body is the mold. Where a brush does something, it
//! works out the surface it wants and stores what that takes. The creature moves under
//! the clay: a point near the posed skin is carried back to where it was on the mold and
//! looked up there, see [`Coat`].
//!
//! The strokes are what gets saved. The grid can always be made from them again.

use std::{
    cell::LazyCell,
    collections::{BTreeSet, HashMap, HashSet},
    num::NonZero,
    ops::Range,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
    thread,
};

use glam::{Mat3, Quat, Vec3};
use rayon::prelude::*;

use crate::{
    Anchor, Crease, Field, Here, Part, PosedHead, PosedPlate, Scar, Stiff, StiffNow,
    TaperedCapsule, WebPanel,
    bony::{self, Bones},
    crease::Line,
    head,
    pad::stamp,
    scar,
    snug::{Snug, Tight},
    tip::Print,
    wound::wound,
    wrinkle::Wrinkles,
};

pub(crate) use floor::Floor;
use flow::Flow;
use shift::Shift;
use trim::Cut;

mod between;
mod floor;
mod flow;
mod own;
mod pack;
mod shift;
mod slide;
mod stack;
mod trim;

pub use between::Between;
pub use stack::Stack;

/// Voxels along each side of a brick.
const SIDE: usize = 8;
/// A brick keeps the voxel corners on all of its faces, so that a lookup needs only one.
pub const NODES: usize = SIDE + 1;
pub const PAGE: usize = NODES * NODES * NODES;
/// How many times finer each grid is than the one before. Grid 0 is the coarse one, 1 the
/// fine one, and 2 the finest, for pores.
pub const FINER: usize = 4;
/// Fine bricks in a coarse one.
pub const CHILDREN: usize = FINER * FINER * FINER;
/// Coarse voxels across the radius of the whole creature.
const RESOLUTION: f32 = 230.0;
/// The same for the radius of a plate.
const PLATE_RESOLUTION: f32 = 60.0;
/// More pages than this do not fit on every graphics card.
const MOST_PAGES: usize = 600_000;
/// The same for one plate, since there can be many.
const MOST_ON_PLATE: usize = 30_000;
/// How wide a brush that swells can be on a plate, in voxels of the coarse grid. It fills all of
/// the ball around it, which can be far bigger than the plate. What it adds is smooth, so that
/// it needs no finer clay than this.
const WIDEST_ON_PLATE: f32 = 96.0;
/// Brushes at least this many coarse voxels wide work on the coarse grid.
const BROAD: f32 = 12.0;
/// A dab narrower than this many voxels goes on the finest grid.
const NARROW: f32 = 1.5;
/// With this many pages the finest grid gets no more. The other two never need so many.
const MOST_FINEST: usize = 450_000;
/// How far below tight skin its distance goes on, in coarse voxels.
const BELOW: f32 = 6.0;
/// The least that a brick has to be changed to get a page, in its voxels.
const LEAST: f32 = 0.01;
/// The least that getting rid of facets has to change to be worth a page, in fine voxels.
const FACET: f32 = 0.002;
/// The same as [`BROAD`] for [`Brush::Folds`] and [`Brush::Bone`], which are finer than the brush.
const BROAD_FOLDS: f32 = 24.0;
/// Half the breadth of what [`Brush::Crease`] does, in widths.
const LINE: f32 = 0.5;
/// Distance between the dabs of a stroke, in widths.
const SPACING: f32 = 0.15;
/// How far from the skin [`Brush::Edge`] and [`Brush::Flat`] work, in widths.
const KEEN: f32 = 0.2;
/// How deep a stroke of [`Brush::Edge`] cuts into what is beside the edge at most, in widths.
const SHAVED: f32 = 0.02;
/// How far [`Brush::Inflate`] swells the skin at most in one stroke, in widths.
const SWELL: f32 = 0.35;
/// How steep piled up clay is at least, see [`Dab::steep`].
const PILED: f32 = 1.3;
/// Limbs up to this thick, in widths of the brush, are spared when it only crosses them.
const THIN: f32 = 0.6;
/// How far around those the brush fades out, in widths.
const SPARED: f32 = 0.15;
/// A stroke that [eases](Scar::eases) spares limbs up to the first of these all the way, and those
/// from the second on not at all. That goes by how thick they are at most, flesh and all.
const SLIM: (f32, f32) = (0.25, 0.5);
/// How far around a limb it fades out at least, in thicknesses. Without it, clay ends in a cliff
/// where the limb grows out of the body.
const EASED: f32 = 1.5;
/// How high a [`Brush::Vein`] stands out at most, in widths.
const CORD: f32 = 0.7;
/// Over how many points a [`Brush::Vein`] comes up where it begins.
const RISE: f32 = 2.5;
/// The distance between the points of a [`Brush::Vein`], in widths. It is drawn from one to the
/// next, so they need not be close.
const VEIN_SPACING: f32 = 0.8;
/// A [`Brush::Vein`] at least this many coarse voxels wide does without the finest grid.
const THREAD: f32 = 0.45;
/// How far from its middle [`Brush::Paint`] is at its full strength, in widths.
const SOLID: f32 = 0.2;
/// How many dabs of [`Brush::Edge`] go into where the edge is.
const STEADY: usize = 5;
/// What the dabs of a stroke that reach one point add up to.
const OVERLAP: f32 = 16.0 / 15.0 / SPACING;
/// How much a stroke of [`Brush::Pinch`] narrows what is under its middle: by e to the power
/// of this.
const PINCH: f32 = 0.9;
/// How much bones may change before the clay on them is made anew.
const STRETCH: f32 = 0.2;
/// The same for how thick they are, if there are details that grow with them.
const SWELLING: f32 = 0.1;
/// Bones this many joints away can still pull on the skin of a bone.
const HOPS: usize = 2;
/// How many there may be to a bone that is thick enough to reach, and which part of a bone's
/// own pull that takes.
const FAR_HOPS: usize = 4;
const MINDS: f32 = 0.02;
/// How much nearer another bone may be to flesh that still counts as a bone's own, in its radii.
const SLACK: f32 = 0.2;

/// What a stroke of sculpting does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Brush {
    /// Lays down a flat strip, and fills what is lower first.
    #[default]
    Clay,
    /// Cuts a sharp line and draws the skin on both sides in to it.
    Crease,
    /// Evens out the surface, lumps and creases of the flesh under the clay included.
    Smooth,
    /// Grabs a lump and pulls it along.
    Move,
    /// Wrinkles the skin where it would crease, across the limb and most at the joints.
    Folds,
    /// Runs both sides of a rim up to a sharp line. Below zero it cuts the rim flat.
    Edge,
    /// Swells the skin straight out, softly. Below zero it sinks in.
    Inflate,
    /// Brings out the bones under the skin: knobs over the joints with a hollow around them,
    /// and ridges along the shafts. Below zero it buries them.
    Bone,
    /// Leaves a scar, which gapes where it goes across a limb. Below zero it is fresh.
    Scar,
    /// Planes off what stands out from a level through the skin under it, so that what is
    /// round gets flat. Below zero it fills up what is lower.
    Flat,
    /// Draws the skin together from both sides of the line, so that a fold or a rim there gets
    /// narrower and sharper. Below zero it spreads it.
    Pinch,
    /// Paints a [`Mask`](crate::Mask) and leaves the shape alone. Below zero it wipes.
    Paint,
    /// Pulls a lock of hair out of the skin and leaves the shape alone. Clay never sees it.
    Hair,
    /// Pulls a row of feathers out of a limb and leaves the shape alone, like hair.
    Feathers,
    /// Slices off what hangs past a line. It has four points: the ends of the line on the skin,
    /// how deep it goes, and one on the side that comes off.
    Trim,
    /// Pulls flesh along like [`Move`](Self::Move), but it keeps its volume and slides past
    /// the bones.
    Tug,
    /// Turns flesh around the way from its first point to the second, the further the longer
    /// that is. Below zero it turns the other way.
    Twist,
    /// Swells a lump on all sides, the more the further away its second point is. Below zero it
    /// shrinks it.
    Swell,
    /// Raises a round cord, as thick as the brush is wide, like a vein under the skin. Below
    /// zero it sinks one in, like a crack.
    Vein,
    /// Does what the [recipe](crate::Recipe) of the stroke says, for the brushes of plugins.
    Own,
}

impl Brush {
    /// Whether it takes hold in one place and drags what is there until it lets go. All that
    /// such a stroke has are those two points.
    pub fn grabs(self) -> bool {
        matches!(self, Self::Move | Self::Tug | Self::Twist | Self::Swell)
    }

    /// Whether it leaves thin limbs alone that a stroke only crosses. Paint does not pull them out
    /// of shape, and knuckles are in a row of them.
    pub fn crosses(self) -> bool {
        !matches!(
            self,
            Self::Paint | Self::Bone | Self::Hair | Self::Feathers | Self::Vein | Self::Trim
        )
    }

    /// Whether it evens out the fine grid, for which it has to know the body more precisely.
    pub fn evens(self) -> bool {
        matches!(self, Self::Smooth | Self::Flat)
    }
}

impl Brush {
    /// Whether it makes something that grows out of the skin, which clay never sees.
    pub fn grows(self) -> bool {
        matches!(self, Self::Hair | Self::Feathers)
    }
}

type Page = [f32; PAGE];
/// One number for each brick that is in a bigger one.
pub type Table = [u32; CHILDREN];
const EMPTY: Page = [0.0; PAGE];

/// A coarse brick and the fine ones in it. Pages count from 1, and 0 is none.
#[derive(Clone, Debug)]
pub struct Cell {
    /// The mold's distance.
    pub base: u32,
    /// How much the clay stands out.
    pub height: u32,
    /// The same on the fine grid, which adds to it.
    pub fine: [u32; CHILDREN],
    /// Which of the [tables](Clay::tables) says where the finest grid is in here, counted from
    /// 1. For each fine brick that names another table, and that one the pages. 0 is none.
    pub finest: u32,
    /// How many cells around it there have to be. Below zero no stroke has got here, and it
    /// makes no difference to any that this cell is there.
    margin: i32,
    /// Whether the mold was measured at every node. It is not where that is only good for
    /// finding the way back from a flexed muscle.
    is_exact: bool,
}

/// Some clay that stands out, see [`Clay::heaps`].
#[derive(Clone, Copy, Debug)]
pub struct Heap {
    pub center: Vec3,
    pub radius: f32,
    pub height: f32,
}

/// Rounds up, so that what depends on it does not change with every dab.
pub fn quantized(height: f32) -> f32 {
    if height > 0.0 {
        ((4.0 * height.log2()).ceil() / 4.0).exp2()
    } else {
        height
    }
}

/// How far clay stands out at most, see [`Coat::rises`].
#[derive(Clone, Debug, Default)]
pub struct Rises {
    pub parts: Vec<f32>,
    pub plates: Vec<f32>,
    /// From all webs and heads.
    pub others: f32,
}

/// Whether two strokes leave the same clay.
pub fn do_same(a: &[Scar], b: &[Scar]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.does_same(b))
}

/// Which bone is where on the mold.
#[derive(Clone, Debug)]
struct Bone {
    name: Arc<str>,
    rest: TaperedCapsule,
    /// The bones that pull on its skin, itself included.
    around: Vec<usize>,
    /// Those of them with a joint at the end that does too, when it is bent.
    joints: Vec<usize>,
}

/// What a stroke replaced.
#[derive(Clone, Debug, Default)]
struct Patch {
    before: HashMap<u32, Arc<Page>>,
    /// Pages that there were not before, and the bricks that they are for.
    new: Vec<(u32, [i32; 3])>,
    /// When it began.
    since: u64,
    marks: Marks,
}

/// The coarse bricks that a stroke has to do with.
#[derive(Clone, Debug, Default)]
struct Marks {
    /// Where it changed something.
    changed: HashSet<[i32; 3]>,
    /// Where it looked, because that made a difference to it or could have.
    seen: HashSet<[i32; 3]>,
}

impl Marks {
    fn add(&mut self, other: &Self) {
        self.changed.extend(&other.changed);
        self.seen.extend(&other.seen);
    }

    /// Whether it makes a difference which of the two strokes is first.
    fn meets(&self, other: &Self) -> bool {
        let meets = |a: &HashSet<_>, b: &HashSet<_>| a.iter().any(|at| b.contains(at));
        meets(&self.seen, &other.changed) || meets(&self.changed, &other.seen)
    }
}

/// What clay is on.
#[derive(Clone, Debug)]
enum Mold {
    /// The skin of a body at rest.
    Body(Box<Field>),
    /// The hard surface of a plate, in its own frame.
    Plate(Box<PosedPlate>),
}

impl Mold {
    fn plate(plate: &PosedPlate) -> Self {
        let mut mold = plate.clone();
        mold.center = plate.inside(plate.center);
        mold.origin = Vec3::ZERO;
        mold.turn = Quat::IDENTITY;
        Self::Plate(Box::new(mold))
    }

    /// Distance to it without the clay.
    fn distance(&self, q: Vec3) -> f32 {
        match self {
            Self::Body(body) => body.bare_skin(q),
            Self::Plate(plate) => plate.distance(q),
        }
    }

    fn body(&self) -> Option<&Field> {
        match self {
            Self::Body(body) => Some(body),
            Self::Plate(_) => None,
        }
    }

    /// Whether something of this name is part of it.
    fn has(&self, name: &str) -> bool {
        match self {
            Self::Body(body) => body.part(name).is_some(),
            Self::Plate(plate) => *plate.name == *name,
        }
    }

    /// Where a point of a scar is on it.
    fn place(&self, anchors: &[Anchor]) -> Option<Vec3> {
        let body = match self {
            Self::Body(body) => body,
            Self::Plate(plate) => {
                let on_it = anchors.iter().find(|anchor| anchor.bone == plate.name);
                return on_it.map(|anchor| plate.held(anchor.coords));
            }
        };
        let mut sum = Vec3::ZERO;
        let mut total = 0.0;
        for anchor in anchors {
            if let Some(part) = body.part(&anchor.bone) {
                sum += part.rest.point(anchor.coords) * anchor.weight;
                total += anchor.weight;
            }
        }
        (total > 0.0).then(|| sum / total)
    }
}

/// The sculpted layer. See the [module](self).
#[derive(Clone, Debug)]
pub struct Clay {
    /// The mask that this is, if it is paint. The heights are then how much of it there is,
    /// from 0 to 1.
    mask: Option<Arc<str>>,
    /// The slider or layer whose sculpting this is, and no other. See [`Stack`].
    sheet: Option<Arc<str>>,
    mold: Arc<Mold>,
    bones: Vec<Bone>,
    voxel: f32,
    /// How many times bigger a voxel is than it should be, because there was too much clay.
    coarser: f32,
    /// Where brick 0 starts.
    low: Vec3,
    /// The first coarse brick that there is a place for, and how many along each side. This
    /// grows when the clay does.
    first: [i32; 3],
    size: [usize; 3],
    /// For each coarse brick, its cell, counted from 1.
    index: Vec<u32>,
    cells: Vec<Cell>,
    tables: Vec<Table>,
    /// Shared by all copies of this clay, and never changed but replaced.
    pages: Vec<Arc<Page>>,
    /// The highest, the lowest and the steepest on each page, and when it last changed.
    highs: Vec<f32>,
    lows: Vec<f32>,
    slopes: Vec<f32>,
    /// The grid that each page is on.
    grids: Vec<u8>,
    stamps: Vec<u64>,
    /// When each page was given to its brick, and pages that no brick has.
    births: Vec<u64>,
    free: Vec<u32>,
    /// When a brick was last given a page.
    laid: u64,
    clock: u64,
    /// When all of it was last made anew.
    made: u64,
    /// The highest, the lowest and the steepest on each of the grids. While a stroke is
    /// under way they can be too much, but never too little.
    tops: [[f32; 3]; 3],
    high: f32,
    deepest: f32,
    slope: f32,
    /// The strokes that are in it, each with what it replaced, if that is still known.
    strokes: Vec<Done>,
    /// Cuts of strokes that it no longer knows, see [`Stack`].
    cuts: Vec<Cut>,
    patch: Patch,
    /// The marks of others that go along with the stroke in hand and are to be strokes of their
    /// own, see [`along`](Self::along).
    others: Vec<Marks>,
    /// Thin limbs that the dab in hand leaves alone.
    spared: Vec<Spared>,
    /// The bones that show under the dab in hand.
    shown: Option<bony::Shown>,
    /// What the paint of the dab in hand looks like, if it is not an even round one.
    print: Option<Arc<Print>>,
    /// What the dab in hand does, if it has a brush of its own.
    own: Option<Arc<own::Own>>,
    /// How much of a round one is at full strength.
    hardness: f32,
    /// Where the skin folds, for the stroke in hand and a brush of this width.
    folds: Option<(f32, Folds)>,
    /// Coarse bricks that so many around them should have a cell for, see
    /// [`fill_in`](Self::fill_in).
    owed: Vec<([i32; 3], i32)>,
    known: Arc<Known>,
    bony: Arc<floor::Bony>,
    /// What was on the coarse grid where a stroke changed it, before that was [rounded
    /// off](Self::round_off).
    straight: HashMap<[i32; 3], Option<Arc<Page>>>,
    /// The bones under it, once a stroke [ends](Scar::stops) at them.
    floor: Option<Arc<Floor>>,
    /// Whether the stroke in hand does, and the bricks of which grids it dug in since it was
    /// [last](Self::lay_bare) brought back to them.
    is_stopping: bool,
    dug: BTreeSet<(usize, [i32; 3])>,
    /// Whether the hand is still moving, and it only has to be quick.
    is_sketch: bool,
}

/// The folds of the skin, and what they are on each page that a brush has been to.
#[derive(Clone, Debug)]
struct Folds {
    wrinkles: Wrinkles,
    pages: HashMap<[i32; 3], Box<Page>>,
}

/// The mold's distance at the nodes of bricks of the fine grid, for those that were asked for.
/// All copies of a clay share it.
#[derive(Debug, Default)]
struct Known(Mutex<HashMap<[i32; 3], Arc<Page>>>);

impl Known {
    /// So many are 60 MB.
    const MOST: usize = 20_000;

    fn lock(&self) -> MutexGuard<'_, HashMap<[i32; 3], Arc<Page>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn get(&self, at: [i32; 3]) -> Option<Arc<Page>> {
        self.lock().get(&at).cloned()
    }

    fn add(&self, at: [i32; 3], page: Arc<Page>) -> Arc<Page> {
        let mut known = self.lock();
        if known.len() >= Self::MOST {
            known.clear();
        }
        known.insert(at, page.clone());
        page
    }
}

/// The highest and the lowest on a page, and the most that it changes per voxel.
struct Bounds {
    high: f32,
    low: f32,
    steepest: f32,
}

impl Bounds {
    fn of(values: &Page) -> Self {
        Self {
            high: values.iter().fold(0.0, |high: f32, v| high.max(*v)),
            low: values.iter().fold(0.0, |low: f32, v| low.min(*v)),
            steepest: steepest(values),
        }
    }
}

/// A limb that a dab has to spare.
#[derive(Clone, Debug)]
struct Spared {
    limb: TaperedCapsule,
    /// How much, up to 1.
    much: f32,
    /// How far around it that fades out at least.
    reach: f32,
}

impl Spared {
    /// What somewhere this far from it is like for a limb that is spared all the way, from 0 on
    /// it to 1 where that has faded out, `reach` away or further.
    fn off(&self, away: f32, reach: f32) -> f32 {
        let off = away / self.reach.max(reach);
        if self.much >= 1.0 || off >= 1.0 {
            return off;
        }
        let off = off.max(0.0);
        (1.0 - self.much.sqrt() * (1.0 - off * off)).sqrt()
    }
}

/// The limbs that a dab has to spare on one page.
struct Sparing<'a> {
    /// Each with a place and how far that is from it.
    limbs: Vec<(&'a Spared, Vec3, f32)>,
    /// How far around them it fades out at least.
    reach: f32,
}

impl Sparing<'_> {
    fn is_empty(&self) -> bool {
        self.limbs.is_empty()
    }

    /// How little a place belongs to any of them. It takes long to find out how far a limb is,
    /// so it only asks those that can be close, going by the last place that it asked about.
    fn share(&mut self, q: Vec3) -> f32 {
        let mut nearest = 1.0;
        let mut closest = 0;
        for (i, (spared, at, away)) in self.limbs.iter_mut().enumerate() {
            let limb = &spared.limb;
            let least = *away - 1.001 * limb.slope_bound() * q.distance(*at);
            if spared.off(least, self.reach) < nearest {
                (*at, *away) = (q, limb.distance(q).value);
                let off = spared.off(*away, self.reach);
                if off < nearest {
                    (nearest, closest) = (off, i);
                }
                if nearest <= 0.0 {
                    break;
                }
            }
        }
        // Most likely that is the closest at the next place too, and then few others have to
        // be asked.
        self.limbs.swap(0, closest);
        1.0 - fade(nearest.max(0.0))
    }
}

/// What a dab makes of the bricks of one grid that it changes.
struct Outcome {
    grid: usize,
    pages: Vec<([i32; 3], Box<Page>)>,
}

/// The [`made`](Clay::made) of the next clay.
static MADE: AtomicU64 = AtomicU64::new(1);
/// How many coarse bricks the grid has places for at most.
const MOST_BRICKS: usize = 6_000_000;
/// How many of those a [`Survey`] looks at, more or less.
const SURVEY: usize = 32;
/// The same for fine ones, of which there are far more.
const FINE_SURVEY: usize = 192;
/// How much further than a brush reaches they are measured ahead, as long as nothing nearer is
/// left.
const WIDE: f32 = 4.0;

/// How many of the last strokes can be taken back or changed without making all of the clay
/// anew, whatever that costs, and how many pages may be kept to make it more.
const REMEMBERED: usize = 24;
const MOST_KEPT: usize = 120_000;

/// Something that was done to the clay and what it replaced, if that is still known.
type Done = (Deed, Option<Patch>);

/// Skin that is pulled tight and the [creases](Crease) of the body come before all strokes.
#[derive(Clone, Debug)]
enum Deed {
    Tight(Tight),
    Crease(Crease),
    Stroke(Vec<Scar>),
}

/// A [`Deed`] to do.
#[derive(Clone, Copy)]
enum Task<'a> {
    Tight(&'a Tight),
    Crease(&'a Crease),
    Stroke(&'a Vec<Scar>),
}

impl Deed {
    fn is(&self, task: Task<'_>) -> bool {
        match (self, task) {
            (Self::Tight(own), Task::Tight(other)) => own.is_like(other),
            (Self::Crease(own), Task::Crease(other)) => own.is_like(other),
            (Self::Stroke(own), Task::Stroke(other)) => do_same(own, other),
            _ => false,
        }
    }

    /// Whether it is a stroke that [ends](Scar::stops) at the bones.
    fn stops(&self) -> bool {
        matches!(self, Self::Stroke(stroke) if stroke.iter().any(Scar::stops))
    }

    fn task(&self) -> Task<'_> {
        match self {
            Self::Tight(tight) => Task::Tight(tight),
            Self::Crease(crease) => Task::Crease(crease),
            Self::Stroke(stroke) => Task::Stroke(stroke),
        }
    }
}

impl Task<'_> {
    fn deed(self) -> Deed {
        match self {
            Self::Tight(tight) => Deed::Tight(tight.clone()),
            Self::Crease(crease) => Deed::Crease(crease.clone()),
            Self::Stroke(stroke) => Deed::Stroke(stroke.clone()),
        }
    }
}

/// Where the middle of a dab is and which way it faces.
#[derive(Clone, Copy, Debug)]
struct Spot {
    at: Vec3,
    out: Vec3,
    along: Vec3,
}

/// How far apart neighbors along each axis are in a page.
const STRIDES: [usize; 3] = [1, NODES, NODES * NODES];

/// The nodes of a page between some coarser ones, from how much of each of those a node gets
/// along each axis.
fn finer<const NEAR: usize>(near: Vec<f32>, shares: &[&[[f32; NEAR]; NODES]; 3]) -> Box<Page> {
    // One direction after the other. Each pass puts its own direction last.
    let mut values = near;
    for shares in shares {
        let rows = values.len() / NEAR;
        let mut next = vec![0.0; rows * NODES];
        for (row, near) in values.as_chunks::<NEAR>().0.iter().enumerate() {
            for (i, shares) in shares.iter().enumerate() {
                next[row + rows * i] = near.iter().zip(shares).map(|(a, b)| a * b).sum();
            }
        }
        values = next;
    }
    let page: Box<[f32]> = values.into();
    page.try_into().expect("it has all nodes")
}

/// The average for each node of a page of everything up to `reach` nodes to either side along
/// each of the three axes. Only what is just that far off would not do, since ripples of that
/// length would stay. `page` gets an axis and how many pages further along it one is, and gives
/// what is on that.
fn average<'a>(reach: i32, page: impl Fn(usize, i32) -> Option<&'a Page>) -> Box<Page> {
    const ACROSS: usize = NODES * NODES;
    let side = SIDE as i32;
    let wide = 2 * reach as usize + 1;
    let long = NODES - 1 + wide;
    // The sums of all slices before each one, for all lines along the axis at once.
    let mut sums = vec![[0.0f32; ACROSS]; long + 1];
    let mut averages = Box::new(EMPTY);
    for axis in 0..3 {
        let [b, c] = [[1, 2], [0, 2], [0, 1]][axis].map(|axis: usize| STRIDES[axis]);
        let starts: [usize; ACROSS] =
            std::array::from_fn(|line| line % NODES * b + line / NODES * c);
        let mut there = None;
        for n in 0..long {
            let along = n as i32 - reach;
            let offset = along.rem_euclid(side) as usize * STRIDES[axis];
            if n == 0 || along.rem_euclid(side) == 0 {
                there = page(axis, along.div_euclid(side));
            }
            let (before, after) = sums.split_at_mut(n + 1);
            let (before, after) = (&before[n], &mut after[0]);
            match there {
                Some(page) => {
                    for ((after, before), start) in after.iter_mut().zip(before).zip(&starts) {
                        *after = before + page[start + offset];
                    }
                }
                None => *after = *before,
            }
        }
        for n in 0..NODES {
            let (from, to) = (&sums[n], &sums[n + wide]);
            for ((from, to), start) in from.iter().zip(to).zip(&starts) {
                averages[start + n * STRIDES[axis]] += (to - from) / (3 * wide) as f32;
            }
        }
    }
    averages
}

/// How far inside the surface the nodes of a brick are.
struct Stand {
    all: Box<Page>,
    /// How far off the surface of the body itself is, without clay.
    body: Box<Page>,
}

/// Something to do to all the clay near a spot.
#[derive(Clone, Copy)]
struct Dab {
    brush: Brush,
    spot: Spot,
    width: f32,
    strength: f32,
    /// How far a [`Brush::Move`] pulls in each of its steps, and how many there are.
    pull: Vec3,
    steps: usize,
    /// For those that keep its volume, how the flesh flows.
    flow: Option<Flow>,
    /// How far along the stroke it is, in widths, and how much a [`Brush::Scar`] gapes.
    run: f32,
    gape: f32,
    /// The two sides of a [`Brush::Edge`]: a place on each and the way out of it. For a
    /// [`Brush::Vein`], the points before and after this one. For [`Brush::Flat`] both are the
    /// level that it is after.
    flanks: [(Vec3, Vec3); 2],
    /// How much the distance to the clay changes there per unit travelled, before the stroke.
    /// It should be 1, and grows where clay is piled up.
    steep: f32,
    /// Whether [the stroke spares](Scar::spares) what is beside it.
    spares: bool,
    /// Whether a [`Brush::Own`] is about to even out what is there.
    evens: bool,
    /// How far off it looks for that, and how far up and down it reaches, in widths.
    blur: f32,
    thick: f32,
    /// How wide the narrowest thing is that it makes, in widths.
    detail: f32,
}

impl Spot {
    fn across(&self) -> Vec3 {
        self.out.cross(self.ahead())
    }

    /// The way that the stroke goes, along the surface.
    fn ahead(&self) -> Vec3 {
        let along = self.along - self.out * self.along.dot(self.out);
        along.normalize_or(self.out.any_orthonormal_vector())
    }
}

impl Dab {
    /// One that does nothing yet.
    fn still(brush: Brush, width: f32) -> Self {
        let zero = Vec3::ZERO;
        let (at, out, along) = (zero, Vec3::Y, Vec3::X);
        Self {
            brush,
            spot: Spot { at, out, along },
            width,
            strength: 0.0,
            pull: zero,
            steps: 1,
            flow: None,
            run: 0.0,
            gape: 0.0,
            flanks: [(zero, zero); 2],
            steep: 1.0,
            spares: false,
            evens: false,
            blur: 0.3,
            thick: 0.6,
            detail: 1.0,
        }
    }

    /// The distance that [`Brush::Edge`] is after at a place, from what it is there now.
    fn keen(&self, q: Vec3, distance: f32) -> f32 {
        if self.strength > 0.0 {
            let [a, b] = self.flanks.map(|(at, out)| (q - at).dot(out));
            a.max(b)
        } else {
            let up = (q - self.spot.at).dot(self.spot.out);
            distance.max(up - 0.3 * self.strength * self.width)
        }
    }

    /// The distance that [`Brush::Flat`] is after, like [`keen`](Self::keen).
    fn level(&self, q: Vec3, distance: f32) -> f32 {
        let (at, out) = self.flanks[0];
        let up = (q - at).dot(out);
        if self.strength > 0.0 {
            distance.max(up)
        } else {
            distance.min(up)
        }
    }

    /// Where a brush that [grabs](Brush::grabs) brings what ends up at a place from.
    fn source(&self, q: Vec3) -> Vec3 {
        if let Some(flow) = &self.flow {
            return flow.source(q);
        }
        (0..self.steps).rev().fold(q, |q, step| {
            let at = self.spot.at + self.pull * step as f32;
            q - self.pull * fade(q.distance(at) / self.width)
        })
    }

    /// How far off [`Brush::Smooth`] looks for what to even out.
    fn blur(&self) -> f32 {
        self.blur * self.width
    }

    /// Whether it makes the skin more even.
    fn is_evening(&self) -> bool {
        self.evens || self.brush == Brush::Smooth
    }

    /// How much of the way it goes at each node of a page that starts at `corner`.
    fn evens(&self, corner: Vec3, voxel: f32) -> Box<Page> {
        let mut shares = Box::new(EMPTY);
        let strength = self.strength.abs() * 0.7;
        let Spot { at, out, .. } = self.spot;
        let step = voxel / self.width;
        for (row, shares) in shares.as_chunks_mut::<NODES>().0.iter_mut().enumerate() {
            let start = Vec3::new(0.0, (row % NODES) as f32, (row / NODES) as f32);
            let from = (corner + start * voxel - at) / self.width;
            let across = from.y * from.y + from.z * from.z;
            let up = from.dot(out);
            for (i, share) in shares.iter_mut().enumerate() {
                let along = i as f32 * step;
                let up = (up + along * out.x).abs();
                let depth = ((up - 0.2) / 0.4).clamp(0.0, 1.0);
                let depth = 1.0 - depth * depth;
                let x = from.x + along;
                let near = 1.0 - (x * x + across).min(1.0);
                *share = near * near * depth * depth * strength;
            }
        }
        shares
    }
}

impl Clay {
    /// How far apart the points of a stroke should be.
    pub fn spacing(width: f32) -> f32 {
        width * SPACING
    }

    /// The same for a stroke, where a pen presses this hard.
    pub fn spacing_for(scar: &Scar, press: f32) -> f32 {
        if let Some(recipe) = scar.recipe() {
            return recipe.manner().spacing * scar.width();
        }
        let brush = scar.brush().map_or(Brush::Clay, |(brush, _)| brush);
        Self::spacing_of(brush, scar.width_for(press))
    }

    /// The same for one brush.
    pub fn spacing_of(brush: Brush, width: f32) -> f32 {
        match brush {
            Brush::Vein => width * VEIN_SPACING,
            _ => Self::spacing(width),
        }
    }

    /// Bare skin on this body, which has to be at rest.
    pub fn new(mold: Field) -> Self {
        let (_, radius) = mold.bounding_sphere();
        let mut mold = mold;
        mold.set_clay(None);
        Self::with_voxel(
            None,
            Mold::Body(Box::new(mold.with_shortcuts())),
            radius / RESOLUTION,
        )
    }

    /// Whether it is on the bones inside of a creature, and not on its skin. Then it takes the
    /// strokes that are [in the bone](Scar::is_in_bone), and no others.
    pub fn is_on_bones(&self) -> bool {
        self.mold.body().is_some_and(Field::is_bones)
    }

    /// Paint for a mask of this name instead of clay, on the same places.
    pub(crate) fn for_mask(self, mask: Arc<str>) -> Self {
        Self::with_voxel(Some(mask), self.mold, self.voxel)
    }

    /// Bare skin for a mask on the very body that this clay is on.
    pub(crate) fn blank_mask(&self, mask: Arc<str>) -> Self {
        Self::with_voxel(Some(mask), self.mold.clone(), self.voxel)
    }

    /// Bare skin on the very body that this clay is on, for the sculpting that comes and goes
    /// with a slider of this name. Only strokes of that slider are [under](Self::is_under) it,
    /// and they are in it in full however the slider stands: a [`Stack`] shows as much of it
    /// as that says.
    pub fn sheet(&self, name: Arc<str>) -> Self {
        let mut clay = Self::with_voxel(None, self.mold.clone(), self.voxel);
        clay.sheet = Some(name);
        clay
    }

    /// The same sheet for a slider of another name.
    pub fn rename_sheet(&mut self, name: Arc<str>) {
        if self.sheet.is_some() {
            self.sheet = Some(name);
        }
    }

    /// The slider whose sculpting this is, or `None` for what is always there.
    pub fn sheet_name(&self) -> Option<&Arc<str>> {
        self.sheet.as_ref()
    }

    /// Whether this is on the very body that other clay is on, and as fine.
    pub fn is_sheet_of(&self, other: &Self) -> bool {
        self.shares_mold(other) && self.voxel == other.voxel
    }

    /// Whether the skin is all that it is on: no plate, no bones, and no paint.
    fn is_skin(&self) -> bool {
        self.mask.is_none() && self.plate().is_none() && !self.is_on_bones()
    }

    /// Whether both are on the very same body.
    pub(crate) fn shares_mold(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.mold, &other.mold)
    }

    /// The body that it is on, unless that is a plate.
    pub(crate) fn body(&self) -> Option<&Field> {
        self.mold.body()
    }

    /// A bare plate.
    pub fn on_plate(plate: &PosedPlate) -> Self {
        let voxel = plate.radius / PLATE_RESOLUTION;
        Self::with_voxel(None, Mold::plate(plate), voxel)
    }

    fn with_voxel(mask: Option<Arc<str>>, mold: impl Into<Arc<Mold>>, voxel: f32) -> Self {
        let mold = mold.into();
        let brick = voxel * SIDE as f32;
        // Room for what is pulled out of it.
        let (low, high) = match &*mold {
            Mold::Body(body) => {
                let (center, radius) = body.bounding_sphere();
                let around = Vec3::splat(radius * 1.25);
                (center - around, center + around)
            }
            Mold::Plate(plate) => {
                let around = Vec3::splat(plate.thickness + 0.6 * plate.radius);
                let points = || plate.path.iter().map(|p| plate.on_sheet(*p));
                let low = points().fold(Vec3::ZERO, Vec3::min);
                let high = points().fold(Vec3::ZERO, Vec3::max);
                (low - around, high + around)
            }
        };
        let (low, high) = (low - 2.0 * brick, high + 2.0 * brick);
        let size = ((high - low) / brick).ceil().to_array().map(|n| n as usize);
        let body = mold.body().map_or(Vec::new(), bones);
        // No two are made at the same time, or a copy of one could pass for the other.
        let made = MADE.fetch_add(1 << 32, Ordering::Relaxed);
        Self {
            mask,
            sheet: None,
            bones: body,
            mold,
            voxel,
            coarser: 1.0,
            low,
            first: [0; 3],
            size,
            index: vec![0; size.iter().product()],
            cells: Vec::new(),
            tables: Vec::new(),
            pages: Vec::new(),
            highs: Vec::new(),
            lows: Vec::new(),
            slopes: Vec::new(),
            grids: Vec::new(),
            stamps: Vec::new(),
            births: Vec::new(),
            free: Vec::new(),
            laid: 1,
            clock: made,
            made,
            tops: [[0.0; 3]; 3],
            high: 0.0,
            deepest: 0.0,
            slope: 0.0,
            strokes: Vec::new(),
            cuts: Vec::new(),
            patch: Patch::default(),
            others: Vec::new(),
            spared: Vec::new(),
            shown: None,
            print: None,
            own: None,
            hardness: SOLID,
            folds: None,
            owed: Vec::new(),
            known: Arc::default(),
            bony: Arc::default(),
            straight: HashMap::new(),
            floor: None,
            is_stopping: false,
            dug: BTreeSet::new(),
            is_sketch: false,
        }
    }

    /// The plate that it is on, or `None` for the skin.
    pub fn plate(&self) -> Option<&Arc<str>> {
        match &*self.mold {
            Mold::Body(_) => None,
            Mold::Plate(plate) => Some(&plate.name),
        }
    }

    /// Whether a stroke is sculpting, not a scar, and some of it is on this clay. If this is
    /// paint, the same for strokes of the same mask.
    pub fn is_under(&self, stroke: &[Scar]) -> bool {
        self.is_under_where(stroke, |name| self.mold.has(name))
    }

    /// The names of what this clay is on, or will be once it is on another body.
    fn parts_on<'a>(&'a self, body: Option<&'a Field>) -> HashSet<&'a str> {
        match (&*self.mold, body) {
            (Mold::Plate(plate), _) => HashSet::from([&*plate.name]),
            (Mold::Body(own), body) => {
                let parts = body.unwrap_or(own).parts().iter();
                parts.map(|part| &*part.name).collect()
            }
        }
    }

    fn is_under_where(&self, stroke: &[Scar], is_there: impl Fn(&str) -> bool) -> bool {
        let is_here = |scar: &Scar| {
            let anchors = scar.points().iter().flatten();
            let is_kind = match &self.mask {
                Some(mask) => scar.mask() == Some(mask) || scar.is_vein_on(mask),
                // Sculpting on the skin that comes and goes with a slider has clay to itself.
                None => {
                    scar.is_shaping()
                        && scar.is_in_bone() == self.is_on_bones()
                        && (!self.is_skin() || scar.slider() == self.sheet.as_ref())
                }
            };
            is_kind && anchors.into_iter().any(|a| is_there(&a.bone))
        };
        stroke.iter().any(is_here)
    }

    /// What belongs in this clay: this tight skin and these creases, and those of the strokes
    /// that are on it, or that will be once it is on another body.
    fn tasks<'a>(
        &self,
        body: Option<&Field>,
        tight: Option<&'a Tight>,
        creases: &'a [Crease],
        strokes: impl IntoIterator<Item = &'a Vec<Scar>>,
    ) -> Vec<Task<'a>> {
        // Paint and plates have neither.
        let tight = tight.filter(|_| self.has_creases());
        let creases = creases.iter().filter(|_| self.has_creases());
        let names = self.parts_on(body);
        let strokes = strokes.into_iter();
        let strokes =
            strokes.filter(|stroke| self.is_under_where(stroke, |name| names.contains(name)));
        let creases = creases.map(Task::Crease);
        let tight = tight.into_iter().map(Task::Tight);
        tight
            .chain(creases)
            .chain(strokes.map(Task::Stroke))
            .collect()
    }

    fn has_creases(&self) -> bool {
        self.is_skin() && self.sheet.is_none()
    }

    /// Whether there is anything to put on this body: tight skin, creases, or strokes that belong here.
    pub fn is_wanted(&self, rest: &Field, strokes: &[Vec<Scar>]) -> bool {
        !self
            .tasks(
                Some(rest),
                rest.tight(strokes).as_ref(),
                rest.creases(),
                strokes,
            )
            .is_empty()
    }

    /// Whether it has the creases of this body, and no others, and its skin is as tight over
    /// the bones, with what these strokes did to those.
    pub fn is_creased_like(&self, body: &Field, strokes: &[Vec<Scar>]) -> bool {
        let own = self.strokes.iter().map(|(deed, _)| deed);
        let own: Vec<_> = own.filter(|d| !matches!(d, Deed::Stroke(_))).collect();
        let tight = body.tight(strokes);
        let creases = self.tasks(None, tight.as_ref(), body.creases(), &[]);
        own.len() == creases.len() && own.iter().zip(creases).all(|(a, b)| a.is(b))
    }

    /// Whether there is nothing on the skin.
    pub fn is_bare(&self) -> bool {
        self.slope == 0.0
    }

    /// Whether this clay can go on a body, which has to be at rest. It can if the bones
    /// are the same, not much longer or thicker, and in much the same place next to each
    /// other, with the same muscles on them and webs between them. A plate has to have the
    /// same shape, but may be anywhere.
    pub fn fits(&self, rest: &Field) -> bool {
        if let Mold::Plate(plate) = &*self.mold {
            let there = rest.plate(&plate.name);
            return there.is_some_and(|there| plate.has_shape_of(there));
        }
        let bones = rest.parts().iter().filter(|part| !part.is_muscle);
        let near = |a: f32, b: f32, most: f32| (a - b).abs() <= most * a.max(b);
        let grows = |deed: &Deed| match deed {
            Deed::Stroke(stroke) => stroke.iter().any(|scar| scar.girth().is_some()),
            Deed::Tight(_) | Deed::Crease(_) => false,
        };
        let grows = self.strokes.iter().any(|(deed, _)| grows(deed));
        let thick = if grows { SWELLING } else { STRETCH };
        let fits = |part: &Part, bone: &Bone| {
            let [a, b] = [&part.rest, &bone.rest].map(|bone| (bone.length(), bone.radii()));
            part.name == bone.name
                && near(a.0, b.0, STRETCH)
                && near(a.1[0], b.1[0], thick)
                && near(a.1[1], b.1[1], thick)
        };
        let bones: Vec<_> = bones.collect();
        let is_near = |(i, bone): (usize, &Bone)| {
            bone.around.iter().all(|j| {
                let then = self.bones[*j].rest.start() - bone.rest.start();
                let now = bones[*j].rest.start() - bones[i].rest.start();
                let size = then.length().max(bone.rest.radii()[0]);
                then.distance(now) <= 2.0 * STRETCH * size
            })
        };
        bones.len() == self.bones.len()
            && bones
                .iter()
                .zip(&self.bones)
                .all(|(part, bone)| fits(part, bone))
            && self.bones.iter().enumerate().all(is_near)
            && self.has_muscles_of(rest)
            && self.has_webs_of(rest)
    }

    /// Whether the muscles of a body are the ones that it was made on, wherever their bones
    /// have gone since.
    fn has_muscles_of(&self, rest: &Field) -> bool {
        let Some(mold) = self.mold.body() else {
            return true;
        };
        let [then, now]: [Vec<&Part>; 2] = [mold, rest].map(|body| {
            let parts = body.parts().iter();
            parts.filter(|part| part.is_muscle).collect()
        });
        let bones: HashMap<_, _> = rest
            .parts()
            .iter()
            .filter(|part| !part.is_muscle)
            .map(|part| (&*part.name, &part.rest))
            .collect();
        let is_same = |(then, now): (&&Part, &&Part)| {
            let marks = |part: &Part| {
                [0.0, 0.5, 1.0].map(|t| {
                    [0.0, 0.25, 0.5, 0.75].map(|turn| {
                        let (skin, _) = part.rest.skin_at(t, turn * std::f32::consts::TAU);
                        skin
                    })
                })
            };
            let [old, new] = [*then, *now].map(marks);
            if old == new {
                return true;
            }
            let near = |bone: &Bone, p: Vec3| {
                let (t, away) = axis(&bone.rest, p);
                away - radius(&bone.rest, t)
            };
            old.iter().zip(&new).all(|(old, new)| {
                let middle = old.iter().sum::<Vec3>() / old.len() as f32;
                let owner = self
                    .bones
                    .iter()
                    .min_by(|a, b| near(a, middle).total_cmp(&near(b, middle)));
                let Some((owner, bone)) =
                    owner.and_then(|owner| Some((owner, bones.get(&*owner.name)?)))
                else {
                    return false;
                };
                let slack = STRETCH * now.rest.thickest();
                let mut both = old.iter().zip(new);
                both.all(|(old, new)| carry(&owner.rest, bone, *old).distance(*new) <= slack)
            })
        };
        then.len() == now.len() && then.iter().zip(&now).all(is_same)
    }

    /// Whether the webs of a body are the ones that it was made on, wherever their bones have
    /// gone since.
    fn has_webs_of(&self, rest: &Field) -> bool {
        let Some(mold) = self.mold.body() else {
            return true;
        };
        let is_same = |(then, now): (&WebPanel, &WebPanel)| {
            let (old, new) = (&then.panel, &now.panel);
            let bones = |i: usize| {
                let then = mold.parts().get(then.bones[i])?;
                let now = rest.parts().get(now.bones[i])?;
                (then.name == now.name).then_some((&then.rest, &now.rest))
            };
            // The first two corners are on the first bone and the others on the second.
            let stays = |i: usize| {
                bones(i / 2).is_some_and(|(then, now)| {
                    let (t, _) = axis(now, new.corners[i]);
                    let away = carry(then, now, old.corners[i]).distance(new.corners[i]);
                    away <= STRETCH * radius(now, t)
                })
            };
            let near = |a: f32, b: f32| (a - b).abs() <= STRETCH * a.max(b);
            then.is_frill == now.is_frill
                && (0..4).all(stays)
                && (0..2).all(|i| near(old.thick[i], new.thick[i]))
                && (old.hang - new.hang).abs() <= STRETCH * old.radius.max(new.radius)
        };
        let [then, now] = [mold, rest].map(Field::webs);
        then.len() == now.len() && then.iter().zip(now).all(is_same)
    }

    /// Whether it can stay on a body. What holds the skin out from inside has to be right below
    /// it, so then it takes the very same one.
    fn goes_on(&self, rest: &Field, strokes: &[Vec<Scar>]) -> bool {
        let is_same = || {
            let own = self.mold.body();
            own.is_none_or(|own| stamp(own) == stamp(rest))
        };
        self.fits(rest) && (!self.has_creases() || rest.tight(strokes).is_none() || is_same())
    }

    /// Whether these strokes, and no others, are in it. Scars do not count.
    pub fn holds(&self, strokes: &[Vec<Scar>]) -> bool {
        self.holds_on(None, strokes)
    }

    /// The same, for a caller who knows already which strokes can be on it.
    pub fn holds_these<'a>(&self, strokes: impl IntoIterator<Item = &'a Vec<Scar>>) -> bool {
        self.holds_on(None, strokes)
    }

    /// The same for the strokes that belong on a body, in any pose. Strokes on bones that this
    /// clay has never seen are missing then.
    pub fn holds_all_of(&self, body: &Field, strokes: &[Vec<Scar>]) -> bool {
        self.holds_on(Some(body), strokes)
    }

    fn holds_on<'a>(
        &self,
        body: Option<&Field>,
        strokes: impl IntoIterator<Item = &'a Vec<Scar>>,
    ) -> bool {
        let is_stroke = |deed: &&Deed| matches!(deed, Deed::Stroke(_));
        let own: Vec<_> = self.strokes.iter().map(|(deed, _)| deed).collect();
        let own: Vec<_> = own.into_iter().filter(is_stroke).collect();
        let strokes = self.tasks(body, None, &[], strokes);
        own.len() == strokes.len() && own.iter().zip(strokes).all(|(a, b)| a.is(b))
    }

    /// Which strokes in the clay these do not have, and which of these take their place. All
    /// before and after them are the same.
    fn compare(&self, strokes: &[Task<'_>], floor: Option<&Floor>) -> [Range<usize>; 2] {
        let old = &self.strokes;
        // On other bones a stroke that ends there is not the same anymore.
        let is_on = LazyCell::new(|| self.stands_on(floor));
        let is = |old: &Deed, new: &Task<'_>| {
            let stops = matches!(new, Task::Stroke(stroke) if stroke.iter().any(Scar::stops));
            old.is(*new) && (!stops || *is_on)
        };
        let both = old.iter().zip(strokes);
        let first = both.take_while(|((old, _), new)| is(old, new)).count();
        let both = old[first..].iter().rev().zip(strokes[first..].iter().rev());
        let last = both.take_while(|((old, _), new)| is(old, new)).count();
        [old.len(), strokes.len()].map(|count| first..count - last)
    }

    /// Makes the clay hold the sculpting in these strokes and no other. If one of them is
    /// different, only those on top of it are done again. `rest` is the body at rest, to make
    /// the clay on if it has to be made anew.
    pub fn follow(&mut self, rest: &Field, strokes: &[Vec<Scar>]) {
        self.catch_up(Some(rest), strokes, &|| false);
    }

    /// Like [`follow`](Self::follow) on the body that it is on already, whatever has become
    /// of that. Returns false if `stop` says so before it is done, which leaves it in pieces.
    pub fn follow_here(&mut self, strokes: &[Vec<Scar>], stop: &dyn Fn() -> bool) -> bool {
        self.catch_up(None, strokes, stop)
    }

    /// Like [`follow`](Self::follow), but gives up when `stop` says so.
    pub fn followed(
        mut self,
        rest: &Field,
        strokes: &[Vec<Scar>],
        stop: &dyn Fn() -> bool,
    ) -> Option<Self> {
        self.catch_up(Some(rest), strokes, stop).then_some(self)
    }

    /// Without `rest` it stays on the mold that it is on, with the creases that it has. Returns
    /// false if it was stopped, which leaves the clay in pieces.
    fn catch_up(
        &mut self,
        rest: Option<&Field>,
        strokes: &[Vec<Scar>],
        stop: &dyn Fn() -> bool,
    ) -> bool {
        let creases = match rest {
            Some(rest) => rest.creases().to_vec(),
            None => self.own_creases(),
        };
        let tight = match rest {
            Some(rest) => rest.tight(strokes),
            None => self.own_tight(strokes),
        };
        let all = self.tasks(rest, tight.as_ref(), &creases, strokes);
        let floor = self.floor_for(rest, strokes);
        let [old, new] = self.compare(&all, floor.as_deref());
        self.stand_on(floor.clone());
        let fits = rest.is_none_or(|rest| self.goes_on(rest, strokes));
        if let Some(rest) = rest.filter(|rest| !fits && self.can_move_to(rest)) {
            let shift = self.shift_to(rest);
            // If it is most of it anyway, a grid that was made for the new body is better.
            // Tight skin is a single pull, but measuring the body for it takes far longer.
            let is_mostly_same = 2 * shift.len() < self.cells.len();
            if is_mostly_same || 2 * self.moved_by(&shift) < self.strokes.len() {
                return self.replace(old, &all[new], Some(shift), stop);
            }
        }
        let own = all.iter().filter_map(|task| match task {
            Task::Stroke(stroke) => Some(stroke.iter()),
            _ => None,
        });
        let own: Vec<_> = own.flatten().collect();
        let is_fine_enough = self.too_fine_for(own.iter().copied()).is_none();
        if !self.is_bare() && fits && is_fine_enough && self.remembers(old.start) {
            if old.end == self.strokes.len() {
                for (_, patch) in self.strokes.split_off(old.start).into_iter().rev() {
                    self.revert(patch.unwrap_or_default());
                }
                self.measure();
            } else {
                return self.replace(old, &all[new], None, stop);
            }
        } else {
            self.renew(rest);
            self.floor = floor;
            if let Some(by) = self.too_fine_for(own.into_iter()) {
                self.coarsen(by);
            }
        }
        for task in &all[self.strokes.len()..] {
            if stop() {
                return false;
            }
            self.carry_out(*task);
        }
        self.fill_in(stop)
    }

    /// The creases that are in it.
    fn own_creases(&self) -> Vec<Crease> {
        let deeds = self.strokes.iter().map(|(deed, _)| deed);
        let creases = deeds.filter_map(|deed| match deed {
            Deed::Crease(crease) => Some(crease.clone()),
            Deed::Tight(_) | Deed::Stroke(_) => None,
        });
        creases.collect()
    }

    /// The same for tight skin, with what these strokes do to the bones under it.
    fn own_tight(&self, strokes: &[Vec<Scar>]) -> Option<Tight> {
        let own = self.strokes.iter().find_map(|(deed, _)| match deed {
            Deed::Tight(tight) => Some(tight.over(strokes)),
            _ => None,
        });
        own.unwrap_or_else(|| self.mold.body()?.tight(strokes))
    }

    /// Like [`is_behind`](Self::is_behind) on the body that it is on already.
    pub fn is_behind_here(&self, strokes: &[Vec<Scar>]) -> Option<usize> {
        let (tight, creases) = (self.own_tight(strokes), self.own_creases());
        let all = self.tasks(None, tight.as_ref(), &creases, strokes);
        let floor = self.floor_for(None, strokes);
        let [old, new] = self.compare(&all, floor.as_deref());
        if !self.remembers(old.start) {
            return None;
        }
        if old.is_empty() && new.is_empty() {
            return Some(0);
        }
        let marks = Self::marks_of(&self.strokes[old.clone()]);
        let top = Self::on_top(&self.strokes, old.end, marks, |_| false);
        Some(new.len() + top.len())
    }

    /// Whether all strokes from this one on can be taken back.
    fn remembers(&self, from: usize) -> bool {
        self.strokes[from..]
            .iter()
            .all(|(_, patch)| patch.is_some())
    }

    /// Those of the strokes after `from` that have to be done again after others with these
    /// marks, or after each other. `is_out` tells which are not in the clay.
    fn on_top(
        strokes: &[Done],
        from: usize,
        mut marks: Marks,
        is_out: impl Fn(usize) -> bool,
    ) -> Vec<usize> {
        let mut found = Vec::new();
        for (i, (_, patch)) in strokes.iter().enumerate().skip(from) {
            if let Some(patch) = patch.as_ref().filter(|_| !is_out(i))
                && patch.marks.meets(&marks)
            {
                found.push(i);
                marks.add(&patch.marks);
            }
        }
        found
    }

    /// The marks of some of the strokes together.
    fn marks_of(strokes: &[Done]) -> Marks {
        let mut marks = Marks::default();
        for (_, patch) in strokes {
            if let Some(patch) = patch {
                marks.add(&patch.marks);
            }
        }
        marks
    }

    /// Puts strokes in the place of others that have more after them. Those stay as they are
    /// unless they are on top of something that changes, or on what is different about the body
    /// that the clay [moves](Shift) to. Returns false if it was stopped.
    fn replace(
        &mut self,
        old: Range<usize>,
        new: &[Task<'_>],
        shift: Option<Shift>,
        stop: &dyn Fn() -> bool,
    ) -> bool {
        let mut line = std::mem::take(&mut self.strokes);
        let mut marks = Marks::default();
        let mut top = Vec::new();
        for (i, (deed, patch)) in line.iter().enumerate() {
            let Some(patch) = patch else {
                continue;
            };
            let is_moved = |shift: &Shift| shift.moves(deed, &patch.marks);
            let is_out = old.contains(&i) || shift.as_ref().is_some_and(is_moved);
            if is_out || patch.marks.meets(&marks) {
                top.push(i);
                marks.add(&patch.marks);
            }
        }
        for i in top.iter().rev() {
            self.revert(line[*i].1.take().unwrap_or_default());
        }
        if let Some(shift) = shift {
            self.move_to(shift);
        }
        let count = new.len();
        let start = old.start;
        let mut to_do: BTreeSet<usize> = (start..start + count).collect();
        let others = top.into_iter().filter(|i| !old.contains(i));
        to_do.extend(others.map(|i| if i < start { i } else { i + count - old.len() }));
        line.splice(old.clone(), new.iter().map(|task| (task.deed(), None)));
        while let Some(i) = to_do.first().copied() {
            if stop() {
                return false;
            }
            self.begin();
            self.work_on(line[i].0.task());
            // It can get to more than it did before.
            let is_out = |i: usize| to_do.contains(&i);
            let above = Self::on_top(&line, i + 1, self.patch.marks.clone(), is_out);
            if above.is_empty() {
                line[i].1 = Some(std::mem::take(&mut self.patch));
                self.folds = None;
                to_do.pop_first();
                continue;
            }
            let patch = std::mem::take(&mut self.patch);
            self.revert(patch);
            for i in above {
                to_do.insert(i);
            }
            // The last one first.
            for i in to_do.iter().rev() {
                if let Some(patch) = line[*i].1.take() {
                    self.revert(patch);
                }
            }
        }
        self.strokes = line;
        self.fill_in(&|| false);
        self.measure();
        self.limit();
        true
    }

    /// How many strokes there are to do before the clay holds these and no other, or `None` if
    /// all of it has to be made anew.
    pub fn is_behind(&self, rest: &Field, strokes: &[Vec<Scar>]) -> Option<usize> {
        let tight = rest.tight(strokes);
        let all = self.tasks(Some(rest), tight.as_ref(), rest.creases(), strokes);
        let floor = self.floor_for(Some(rest), strokes);
        let [old, new] = self.compare(&all, floor.as_deref());
        if !self.remembers(old.start) || !self.goes_on(rest, strokes) {
            return None;
        }
        if old.is_empty() && new.is_empty() {
            return Some(0);
        }
        let marks = Self::marks_of(&self.strokes[old.clone()]);
        let top = Self::on_top(&self.strokes, old.end, marks, |_| false);
        Some(new.len() + top.len())
    }

    /// Takes the place of other clay, for whoever keeps a copy of that.
    pub fn succeed(&mut self, other: &Self) {
        let made = self.clock.max(other.clock) + 1;
        (self.clock, self.made) = (made, made);
    }

    /// Bare skin on another body, or the same plate in another shape. Without `rest` it is
    /// the same body.
    fn renew(&mut self, rest: Option<&Field>) {
        let made = self.clock + 1;
        let mask = self.mask.take();
        let sheet = self.sheet.take();
        let coarser = rest.map_or(self.coarser, |_| 1.0);
        *self = match (&*self.mold, rest) {
            (_, None) => Self::with_voxel(None, self.mold.clone(), self.voxel),
            // The same body does not need to be made ready again.
            (Mold::Body(body), Some(rest)) if std::ptr::eq(&**body, rest) => {
                Self::with_voxel(None, self.mold.clone(), self.voxel)
            }
            (Mold::Body(_), Some(rest)) => Self::new(rest.clone()),
            (Mold::Plate(plate), Some(rest)) => {
                Self::on_plate(rest.plate(&plate.name).unwrap_or(plate))
            }
        };
        (self.mask, self.coarser) = (mask, coarser);
        self.sheet = sheet;
        (self.clock, self.made) = (made, made);
    }

    /// Does a whole stroke, as it was saved.
    pub fn add(&mut self, stroke: &[Scar]) {
        if let Some(by) = self.too_fine_for(stroke.iter()) {
            self.coarsen(by);
        }
        self.begin();
        self.repeat(stroke);
        self.finish(stroke);
        self.fill_in(&|| false);
    }

    fn carry_out(&mut self, task: Task<'_>) {
        if let Task::Stroke(stroke) = task
            && let Some(by) = self.too_fine_for(stroke.iter())
        {
            self.coarsen(by);
        }
        self.begin();
        self.work_on(task);
        self.conclude(task.deed());
    }

    fn work_on(&mut self, task: Task<'_>) {
        match task {
            Task::Tight(tight) => self.tighten(tight),
            Task::Crease(crease) => self.engrave(crease),
            Task::Stroke(stroke) => self.repeat(stroke),
        }
    }

    /// Does what has not been finished yet once more from the start, as `stroke`.
    pub fn redo(&mut self, stroke: &[Scar]) {
        self.take_back();
        self.repeat(stroke);
    }

    /// The same for flesh that is still being [dragged](Brush::grabs). It leaves out what makes
    /// it even, so this has to be redone once the hand lets go.
    pub fn sketch(&mut self, stroke: &[Scar]) {
        self.is_sketch = true;
        self.redo(stroke);
        self.is_sketch = false;
    }

    fn repeat(&mut self, stroke: &[Scar]) {
        let dose = stroke.first().map_or(1.0, Scar::dose);
        if dose == 0.0 {
            return;
        }
        for scar in stroke {
            let scar = self.fitted(scar);
            // On the mask of all veins they are paint.
            let paint = self.mask.as_ref().filter(|mask| scar.is_vein_on(mask));
            let paint = paint.map(|mask| scar.on_mask(mask.clone()).with_brush(Brush::Paint, 1.0));
            let scar = paint.as_ref().unwrap_or(&scar);
            self.sculpt(scar, 0..scar.points().len());
        }
        if dose != 1.0 {
            self.dilute(dose);
        }
    }

    /// Leaves only so much of what the stroke in hand did, or does the opposite below 0.
    /// Brushes do not go by how strong they are in proportion, and this does.
    fn dilute(&mut self, dose: f32) {
        let new = self.patch.new.iter().map(|(page, _)| (*page, None));
        let old = self.patch.before.iter();
        let old = old.map(|(page, before)| (*page, Some(before.clone())));
        let pages: Vec<_> = new.chain(old).collect();
        let mixed = pages.into_par_iter().map(|(page, before)| {
            let mut values = *self.pages[page as usize - 1];
            let before = before.as_deref().unwrap_or(&EMPTY);
            for (value, before) in values.iter_mut().zip(before) {
                *value = before + dose * (*value - before);
            }
            (page, Arc::new(values))
        });
        for (page, values) in mixed.collect::<Vec<_>>() {
            self.write(page, values);
            self.count(page as usize - 1);
        }
    }

    /// Starts a stroke. Until it is [finished](Self::finish), [`take_back`](Self::take_back)
    /// undoes it.
    pub fn begin(&mut self) {
        self.patch = Patch {
            before: HashMap::new(),
            new: Vec::new(),
            since: self.clock,
            marks: Marks::default(),
        };
        self.straight.clear();
        self.others.clear();
    }

    /// Does some of the points of the `i`th other stroke that goes along with the one in hand.
    pub fn along(&mut self, i: usize, scar: &Scar, which: Range<usize>) {
        if self.others.len() <= i {
            self.others.resize_with(i + 1, Marks::default);
        }
        std::mem::swap(&mut self.patch.marks, &mut self.others[i]);
        self.sculpt(scar, which);
        std::mem::swap(&mut self.patch.marks, &mut self.others[i]);
    }

    /// Ends the stroke in hand and those that went [along](Self::along), one after the other,
    /// if that is the same as if they had been done like that. Otherwise it changes nothing
    /// and returns false.
    pub fn finish_all(&mut self, strokes: &[&[Scar]]) -> bool {
        let own = std::mem::take(&mut self.patch.marks);
        let others = std::mem::take(&mut self.others);
        let mut marks = vec![own];
        marks.extend(others);
        let apart = |i: usize| marks[i + 1..].iter().all(|other| !marks[i].meets(other));
        if marks.len() != strokes.len() || !(0..marks.len()).all(apart) {
            let mut all = Marks::default();
            for marks in &marks {
                all.add(marks);
            }
            self.patch.marks = all;
            return false;
        }
        let mut patch = std::mem::take(&mut self.patch);
        let since = patch.since;
        for (stroke, marks) in strokes.iter().zip(marks) {
            let new = patch.new.iter().copied();
            let is_here =
                |(_, at): &(u32, [i32; 3]), grid| marks.changed.contains(&Self::cell_of(*at, grid));
            let grid = |page: u32| usize::from(self.grids[page as usize - 1]);
            let new = new.filter(|page| is_here(page, grid(page.0))).collect();
            let cells = marks.changed.iter().filter_map(|at| self.cell_at(*at));
            let pages = cells.flat_map(|cell| self.pages_of(cell));
            let before = pages.filter_map(|page| Some((page, patch.before.remove(&page)?)));
            let part = Patch {
                before: before.collect(),
                new,
                since,
                marks,
            };
            self.strokes
                .push((Deed::Stroke(stroke.to_vec()), Some(part)));
        }
        self.measure();
        self.folds = None;
        self.limit();
        true
    }

    /// All clay in a coarse brick.
    fn pages_of(&self, cell: &Cell) -> Vec<u32> {
        let finest = self.table(cell.finest).into_iter().flatten();
        let finest = finest.filter_map(|table| self.table(*table)).flatten();
        let pages = cell.fine.iter().chain(finest).copied();
        let pages = pages.chain([cell.height]);
        pages.filter(|page| *page > 0).collect()
    }

    /// Undoes what was done since the stroke began, and leaves it open.
    pub fn take_back(&mut self) {
        let patch = std::mem::take(&mut self.patch);
        self.put_back(patch);
        self.begin();
    }

    /// Ends a stroke that is now in the clay.
    pub fn finish(&mut self, stroke: &[Scar]) {
        self.conclude(Deed::Stroke(stroke.to_vec()));
    }

    fn conclude(&mut self, deed: Deed) {
        let patch = std::mem::take(&mut self.patch);
        self.measure();
        self.folds = None;
        self.strokes.push((deed, Some(patch)));
        self.limit();
    }

    /// Forgets what strokes long ago replaced, and makes the clay coarser if it is too much.
    fn limit(&mut self) {
        let mut kept = 0;
        for (i, (_, patch)) in self.strokes.iter_mut().rev().enumerate() {
            let Some(known) = patch else {
                break;
            };
            kept += known.before.len();
            if i >= REMEMBERED && kept > MOST_KEPT {
                *patch = None;
            }
        }
        let most = match *self.mold {
            Mold::Body(_) => MOST_PAGES,
            Mold::Plate(_) => MOST_ON_PLATE,
        };
        if self.pages.len() - self.free.len() > most {
            // Coarser clay goes further.
            self.coarsen(1.5);
        }
    }

    /// Does everything once more on a grid that is coarser by this much.
    fn coarsen(&mut self, by: f32) {
        let deeds: Vec<_> = self.strokes.drain(..).map(|(deed, _)| deed).collect();
        let made = self.clock + 1;
        let (voxel, coarser) = (self.voxel * by, self.coarser * by);
        let sheet = self.sheet.take();
        *self = Self::with_voxel(self.mask.clone(), self.mold.clone(), voxel);
        (self.coarser, self.sheet) = (coarser, sheet);
        (self.clock, self.made) = (made, made);
        for deed in deeds {
            self.carry_out(deed.task());
        }
    }

    /// How much coarser a plate has to be for the widest of these brushes that swell it.
    fn too_fine_for<'a>(&self, scars: impl Iterator<Item = &'a Scar>) -> Option<f32> {
        if self.plate().is_none() || self.mask.is_some() {
            return None;
        }
        let scars =
            scars.filter(|scar| scar.brush().is_some_and(|brush| brush.0 == Brush::Inflate));
        let widths = scars.map(|scar| self.fitted(scar).width());
        let widest = widths.fold(0.0, f32::max);
        let mut by = 1.0;
        while widest > WIDEST_ON_PLATE * self.voxel * by {
            by *= 1.5;
        }
        (by > 1.0).then_some(by)
    }

    /// The most that something known about each page adds up to in a coarse brick.
    fn most(&self, cell: &Cell, of: &[f32]) -> f32 {
        let of = |page: u32| page.checked_sub(1).map_or(0.0, |page| of[page as usize]);
        let most = |pages: &Table| pages.iter().map(|page| of(*page)).fold(0.0, f32::max);
        let finest = self.table(cell.finest).into_iter().flatten();
        let finest = finest.filter_map(|table| self.table(*table)).map(most);
        of(cell.height) + most(&cell.fine) + finest.fold(0.0, f32::max)
    }

    /// Whether a page has any clay. An even layer of it is not steep, but still there.
    fn holds_any(&self, page: u32) -> bool {
        let i = page as usize - 1;
        self.highs[i] > 0.0 || self.lows[i] < 0.0
    }

    /// Whether any page of a coarse brick has clay.
    fn has_any(&self, cell: &Cell) -> bool {
        let holds = |page: &u32| *page > 0 && self.holds_any(*page);
        let finest = self.table(cell.finest).into_iter().flatten();
        let mut finest = finest.filter_map(|table| self.table(*table)).flatten();
        holds(&cell.height) || cell.fine.iter().any(holds) || finest.any(holds)
    }

    fn table(&self, number: u32) -> Option<&Table> {
        self.tables.get(number.checked_sub(1)? as usize)
    }

    /// Where the clay stands out from the mold: spheres around its bricks, and how high it is
    /// in each.
    pub fn heaps(&self) -> Vec<Heap> {
        let brick = self.voxel * SIDE as f32;
        let heap = |(slot, cell): (usize, &u32)| {
            let cell = &self.cells[cell.checked_sub(1)? as usize];
            let height = self.most(cell, &self.highs);
            let at = self.brick_of(slot).map(|i| i as f32 + 0.5);
            (height > 0.0).then(|| Heap {
                center: self.low + Vec3::from_array(at) * brick,
                // Half the diagonal.
                radius: 0.87 * brick,
                height,
            })
        };
        self.index.iter().enumerate().filter_map(heap).collect()
    }

    /// How far a brick reaches from its [middle](Self::sculpted_bricks), rounded up.
    pub(crate) fn brick_radius(&self) -> f32 {
        (0.5 * 3f32.sqrt() * SIDE as f32 + 1.0) * self.voxel
    }

    /// The middle of each coarse brick that has any clay.
    pub(crate) fn sculpted_bricks(&self) -> Vec<Vec3> {
        let brick = self.voxel * SIDE as f32;
        let cells = self.index.iter().enumerate();
        let sculpted = cells.filter(|(_, cell)| {
            let cell = cell.checked_sub(1).map(|cell| &self.cells[cell as usize]);
            cell.is_some_and(|cell| self.has_any(cell))
        });
        let middle = |slot: usize| self.brick_of(slot).map(|i| i as f32 + 0.5);
        sculpted
            .map(|(slot, _)| self.low + Vec3::from_array(middle(slot)) * brick)
            .collect()
    }

    /// What a ray may expect around each coarse brick. Above 0 it is the most that the clay
    /// changes per unit travelled there and in the bricks next to it. Below 0 there is
    /// none, for as many bricks as it says.
    pub fn outlook(&self) -> Vec<f32> {
        const FAR: i32 = 4;
        const SPAN: i32 = 2 * FAR + 1;
        let mut outlook = vec![-FAR as f32; self.index.len()];
        for (slot, cell) in self.index.iter().enumerate() {
            let Some(cell) = cell.checked_sub(1).map(|cell| &self.cells[cell as usize]) else {
                continue;
            };
            let here = self.most(cell, &self.slopes);
            if here == 0.0 {
                continue;
            }
            let at = self.brick_of(slot);
            for i in 0..SPAN.pow(3) {
                let way = [i % SPAN - FAR, i / SPAN % SPAN - FAR, i / SPAN / SPAN - FAR];
                let away = way.map(i32::abs).into_iter().fold(0, i32::max);
                let value = if away < 2 { here } else { (1 - away) as f32 };
                if let Some(near) = self.slot([0, 1, 2].map(|axis| at[axis] + way[axis])) {
                    outlook[near] = value.max(outlook[near]);
                }
            }
        }
        outlook
    }

    fn put_back(&mut self, patch: Patch) {
        self.revert(patch);
        self.measure();
    }

    /// Like [`put_back`](Self::put_back), but leaves how high it is at most too high.
    fn revert(&mut self, patch: Patch) {
        self.clock += 1;
        for (page, before) in patch.before {
            self.write(page, before);
        }
        for (page, at) in patch.new {
            let grid = usize::from(self.grids[page as usize - 1]);
            if let Some(place) = self.page_mut(at, grid) {
                *place = 0;
            }
            // Nothing refers to it, but it counts for the highest and steepest.
            self.write(page, Arc::new(EMPTY));
            self.free.push(page);
            self.laid = self.clock;
        }
    }

    /// Does some of the points of a stroke. A point is best left until the one after it
    /// is known, which tells where the brush was heading.
    pub fn sculpt(&mut self, scar: &Scar, which: Range<usize>) {
        let is_end = which.end == scar.points().len();
        self.down_to_bone(scar, |clay| {
            clay.sculpt_freely(scar, which);
            if is_end {
                clay.even_out_freely(scar);
            }
        });
    }

    /// Does what is left to do at the end of a stroke that was sculpted
    /// [roughly](Self::sculpt_roughly).
    pub fn even_out(&mut self, scar: &Scar) {
        self.down_to_bone(scar, |clay| clay.even_out_freely(scar));
    }

    /// Like [`sculpt`](Self::sculpt), but leaves out what evens out the end of a stroke. That can
    /// take as long as a few dabs.
    pub fn sculpt_roughly(&mut self, scar: &Scar, which: Range<usize>) {
        self.down_to_bone(scar, |clay| clay.sculpt_freely(scar, which));
    }

    /// Does something for a stroke, which can't cut into the bones if it stops at them.
    fn down_to_bone(&mut self, scar: &Scar, work: impl FnOnce(&mut Self)) {
        self.is_stopping = scar.stops() && self.floor.is_some();
        work(self);
        self.lay_bare();
        self.is_stopping = false;
    }

    fn even_out_freely(&mut self, scar: &Scar) {
        let is_one = |(brush, _): (Brush, f32)| brush.grabs() || brush == Brush::Trim;
        if !scar.brush().is_none_or(is_one) {
            self.round_off(scar.eases());
        }
    }

    fn sculpt_freely(&mut self, scar: &Scar, which: Range<usize>) {
        let Some((brush, strength)) = scar.brush() else {
            return;
        };
        // Only at the start of a stroke, because the grid gets made anew.
        if self.patch.new.is_empty()
            && self.patch.before.is_empty()
            && let Some(by) = self.too_fine_for(std::iter::once(scar))
        {
            self.coarsen(by);
            self.begin();
        }
        let width = scar.width();
        // Plates are too hard to wrinkle, and have no bones.
        if matches!(brush, Brush::Folds | Brush::Bone) && self.plate().is_some() {
            return;
        }
        let place = |anchors: &Vec<Anchor>| self.mold.place(anchors);
        let mut points: Vec<_> = scar.points().iter().map(place).collect();
        if brush.grabs() {
            if let [Some(from), Some(to)] = points[..] {
                if brush == Brush::Move {
                    self.pull(width, from, to);
                } else {
                    self.drag(brush, width, strength, [from, to]);
                }
                self.round_off(false);
            }
            return;
        }
        if brush == Brush::Trim {
            // Half a cut is none.
            if let ([Some(a), Some(b), Some(deep), Some(gone)], true) =
                (&points[..], which.end == 4)
            {
                self.trim([*a, *b, *deep, *gone]);
            }
            return;
        }
        let spared = match brush {
            _ if !brush.crosses() => vec![(Vec::new(), false); points.len()],
            Brush::Own if scar.recipe().is_none_or(|own| !own.manner().spares) => {
                vec![(Vec::new(), false); points.len()]
            }
            _ => self.spared_by(scar, &points),
        };
        for (i, (_, is_on_one)) in spared.iter().enumerate() {
            if *is_on_one {
                points[i] = None;
            }
        }
        let near = |i: usize| points.get(i).copied().flatten();
        if brush == Brush::Edge {
            self.sharpen(&points, which, scar, strength, &spared);
            self.spared.clear();
            return;
        }
        let recipe = scar.recipe().cloned();
        let width_at = |i: usize| match &recipe {
            Some(_) => own::width(scar, i),
            None => scar.width_for(scar.press(i)),
        };
        let asks_for = |given: &str| recipe.as_ref().is_some_and(|own| own.asks_for(given));
        let looks_at = |here| recipe.as_ref().is_some_and(|own| own.looks_at(here));
        let spots = which.filter_map(|i| {
            let p = near(i)?;
            let width = width_at(i);
            // The surface as it was before the stroke, or the clay would climb up on
            // itself.
            let is_level = brush == Brush::Flat || looks_at(Here::Level);
            let span = if is_level { 0.7 } else { 0.4 };
            let (at, out) = self.land(p, span * width);
            let along = near(i + 1).unwrap_or(p) - i.checked_sub(1).and_then(near).unwrap_or(p);
            let along = own::turned(scar, i, along, out);
            let gape = if brush == Brush::Scar || asks_for("gape") {
                self.gape(at, width, along)
            } else {
                0.0
            };
            Some((i, p, Spot { at, out, along }, gape))
        });
        let dabs: Vec<_> = spots.collect();
        // Each point of a vein is joined to those next to it.
        let mut landed: HashMap<usize, (Vec3, Vec3)> = HashMap::new();
        if brush == Brush::Vein {
            let known = dabs.iter().map(|(i, _, spot, _)| (*i, (spot.at, spot.out)));
            landed.extend(known);
            let ends = [
                dabs.first().and_then(|dab| dab.0.checked_sub(1)),
                dabs.last().map(|dab| dab.0 + 1),
            ];
            for i in ends.into_iter().flatten() {
                if let Some(p) = near(i) {
                    landed.insert(i, self.land(p, 0.4 * width));
                }
            }
        }
        let body = self.mold.body();
        let body = body.filter(|_| brush == Brush::Bone || looks_at(Here::Bony));
        let bones = body.map(Bones::new);
        // From here on it is paint like any other, which only looks different.
        let paints = recipe.as_ref().is_some_and(|own| own.paints());
        let brush = match paints && self.mask.is_some() {
            true => Brush::Paint,
            false => brush,
        };
        let tip = scar.tip();
        let is_stamped = brush == Brush::Paint && !tip.is_plain();
        self.hardness = (f32::from(tip.hardness) / 100.0).min(0.99);
        for (i, p, mut spot, gape) in dabs {
            let mut width = width_at(i);
            let mut strength = match recipe {
                Some(_) => strength,
                None => strength * scar.press(i),
            };
            if is_stamped {
                if !tip.lands_at(i, SPACING) {
                    continue;
                }
                let run = i as f32 * SPACING;
                let print = tip.print(i, run, 1.5 * self.step(1) / width);
                let [across, along] = print.aside;
                let aside = spot.across() * print.side * across + spot.ahead() * along;
                self.look(p, spot.at, 2.8 * width);
                if aside != Vec3::ZERO {
                    let (at, out) = self.land(spot.at + aside * width, 0.4 * width);
                    spot = Spot { at, out, ..spot };
                }
                width *= print.size;
                strength *= print.strength;
                self.print = Some(Arc::new(print));
            }
            // Smoothing evens out with what is around it.
            self.look(p, spot.at, 1.3 * width);
            self.spare(&spared[i].0, scar);
            let steep = if brush == Brush::Inflate || asks_for("steep") {
                self.steep(spot)
            } else {
                1.0
            };
            self.shown = bones
                .as_ref()
                .map(|bones| bones.under(spot.at, spot.out, width));
            let run = match brush {
                Brush::Vein => i as f32,
                _ => i as f32 * SPACING,
            };
            // What has slid far away is not joined to this any more.
            let next = |i: Option<usize>| {
                let next = i.and_then(|i| landed.get(&i)).copied();
                next.filter(|(at, _)| at.distance(spot.at) < 2.0 * width)
                    .unwrap_or((spot.at, spot.out))
            };
            let flanks = match brush {
                Brush::Vein => [next(i.checked_sub(1)), next(Some(i + 1))],
                Brush::Own if !looks_at(Here::Level) => [(spot.at, spot.out); 2],
                Brush::Flat | Brush::Own => [self.level(spot, width, strength < 0.0); 2],
                _ => [(spot.at, spot.out); 2],
            };
            let manner = recipe.as_ref().map(|own| own.manner());
            let dab = Dab {
                brush,
                spot,
                width,
                strength,
                pull: Vec3::ZERO,
                steps: 1,
                run,
                gape,
                flanks,
                steep,
                blur: manner.map_or(0.3, |own| own.blur),
                thick: manner.map_or(0.6, |own| own.thick),
                detail: manner.map_or(1.0, |own| own.detail),
                ..Dab::still(brush, width)
            };
            self.own = self.own_dab(scar, i, &dab).map(Arc::new);
            self.dab(dab);
            self.lay_bare();
        }
        self.own = None;
        self.spared.clear();
        self.shown = None;
        self.print = None;
    }

    /// For each point of a stroke, the parts that the brush has to spare there, and whether
    /// the point itself is on one of them. Those are thin, and the stroke only crosses them:
    /// it did not begin on them, and never ran along them. It goes by the points before
    /// that one alone, so it is the same while the stroke is drawn as afterwards.
    fn spared_by(&self, scar: &Scar, points: &[Option<Vec3>]) -> Vec<(Vec<usize>, bool)> {
        let Some(body) = self.mold.body() else {
            return vec![(Vec::new(), false); points.len()];
        };
        let parts = body.parts();
        let slopes = slopes(scar);
        let is_thin = |i: usize| {
            let [a, b] = parts[i].rest.radii();
            // The bones of a fin are part of its skin.
            let mut webs = body.webs().iter();
            let has_web = webs.any(|web| web.bones.contains(&i));
            let is_thin = match slopes {
                true => slimness(&parts[i].rest, scar.width()) > 0.0,
                false => a.max(b) < THIN * scar.width(),
            };
            !parts[i].is_muscle && is_thin && !has_web
        };
        let mut thin: Vec<usize> = (0..parts.len()).filter(|i| is_thin(*i)).collect();
        let runs_along = |i: usize, along: Vec3, least: f32| {
            let [_, axis, _] = parts[i].rest.frame();
            axis.dot(along).abs() > least
        };
        // The limb that the last points were on, and where they got to it.
        let mut run: Option<(usize, Vec3)> = None;
        let spared = scar.points().iter().enumerate().map(|(i, anchors)| {
            let most = anchors.iter().max_by(|a, b| a.weight.total_cmp(&b.weight));
            let holder = most.and_then(|most| parts.iter().position(|part| part.name == most.bone));
            let (Some(holder), false) = (holder, thin.is_empty()) else {
                return (Vec::new(), false);
            };
            let is_first = run.is_none();
            let here = points[i].unwrap_or_default();
            let start = run
                .filter(|(on, _)| *on == holder)
                .map_or(here, |run| run.1);
            run = Some((holder, start));
            let [a, b] = parts[holder].rest.radii();
            // Shorter than that it may just as well go across.
            let is_long = here.distance(start) > 2.0 * a.max(b);
            let along = (here - start).normalize_or_zero();
            let is_along = is_long && runs_along(holder, along, 0.8);
            if is_first || !thin.contains(&holder) || is_along {
                // What carries on from there is worked on too.
                thin.retain(|other| {
                    let carries_on = scar::touches(&parts[*other].rest, &parts[holder].rest)
                        && runs_along(*other, along, 0.6);
                    *other != holder && !carries_on
                });
            }
            let is_slim = || !slopes || slimness(&parts[holder].rest, scar.width()) > 0.5;
            (thin.clone(), thin.contains(&holder) && is_slim())
        });
        spared.collect()
    }

    /// Leaves these parts alone from now on.
    fn spare(&mut self, parts: &[usize], scar: &Scar) {
        let body = self.mold.body();
        let width = scar.width();
        let parts = parts.iter().filter_map(|i| {
            let limb = body?.parts()[*i].rest.clone();
            let [much, least] = match slopes(scar) {
                true => [slimness(&limb, width), EASED * limb.thickest()],
                false => [1.0, 0.0],
            };
            Some(Spared {
                limb,
                much,
                reach: least,
            })
        });
        self.spared = parts.collect();
    }

    /// Does the dabs of [`Brush::Edge`] at some of the points of a stroke.
    fn sharpen(
        &mut self,
        points: &[Option<Vec3>],
        which: Range<usize>,
        scar: &Scar,
        strength: f32,
        spared: &[(Vec<usize>, bool)],
    ) {
        let near = |i: usize| points.get(i).copied().flatten();
        let along = |i: usize| {
            let p = near(i)?;
            let before = i.checked_sub(1).and_then(near).unwrap_or(p);
            let width = scar.width_for(scar.press(i));
            Some((p, near(i + 1).unwrap_or(p) - before, width))
        };
        // The dabs before this one count too, which keeps a shaky line straight.
        let first = which.start.saturating_sub(STEADY - 1);
        let known: Vec<_> = (first..which.end).filter_map(along).collect();
        let rims = spread(&known, |(p, along, width)| self.rim(*p, *along, *width));
        for ((p, _, width), [top, ..]) in known.iter().zip(&rims) {
            self.look(*p, *top, 2.1 * width);
        }
        let mut rims = rims.into_iter();
        let rims: Vec<_> = (first..which.end)
            .map(|i| near(i).and_then(|_| rims.next()))
            .collect();
        for i in which {
            let strength = strength * scar.press(i);
            let (Some([top, ..]), Some((_, along, width))) = (rims[i - first], along(i)) else {
                continue;
            };
            let steady = &rims[(i + 1 - first).saturating_sub(STEADY)..=i - first];
            let steady: Vec<_> = steady.iter().flatten().collect();
            // The tops say best which way the edge runs.
            let run = top - steady[0][0];
            let is_long = run.dot(along) > 0.0 && run.length() > 0.2 * width;
            let along = if is_long { run } else { along };
            let line = along.normalize_or_zero();
            // Those before are behind, so only their height and side count.
            let [at, a, b] = [0, 1, 2].map(|k| {
                let level = |rim: &&[Vec3; 3]| rim[k] + line * (top - rim[k]).dot(line);
                steady.iter().map(level).sum::<Vec3>() / steady.len() as f32
            });
            let Some(out) = (at - (a + b) / 2.0).try_normalize() else {
                continue;
            };
            let spot = Spot { at, out, along };
            let across = spot.across();
            let top = at + out * (0.04 + 0.2 * strength.abs()) * width;
            let flanks = [a, b].map(|side| {
                let way = (top - side).cross(spot.ahead()).normalize_or(out);
                (top, if way.dot(out) < 0.0 { -way } else { way })
            });
            // A side that leans over the edge would cut the other one off.
            if flanks[0].1.dot(across) >= 0.0 || flanks[1].1.dot(across) <= 0.0 {
                continue;
            }
            self.spare(&spared[i].0, scar);
            self.dab(Dab {
                spares: scar.spares(),
                spot,
                strength,
                flanks,
                ..Dab::still(Brush::Edge, width)
            });
        }
    }

    /// The top of the rim that is next to a point, and the skin on both sides of it. Where
    /// all is flat it is the point itself.
    fn rim(&self, p: Vec3, along: Vec3, width: f32) -> [Vec3; 3] {
        // Steps in each direction, and how many of them the brush covers.
        const STEPS: usize = 15;
        const COVER: usize = 6;
        let step = 0.8 * width / COVER as f32;
        let (at, out) = self.land(p, step);
        let ahead = Spot { at, out, along }.ahead();
        // Over the skin and square to the stroke, first one way and then the other.
        let walk = |side: f32| {
            let mut spot = (at, out);
            let walked = (0..STEPS).map(move |_| {
                let way = spot.1.cross(ahead).normalize_or_zero();
                spot = self.land(spot.0 + way * side * step, step);
                spot
            });
            walked.collect::<Vec<_>>()
        };
        let mut path = walk(-1.0);
        path.reverse();
        path.push((at, out));
        path.extend(walk(1.0));

        // How far the skin turns from each place to the next, where it is round.
        let turn = |k: usize| {
            let [a, b] = [path[k].1, path[k + 1].1];
            b.cross(a).dot(ahead).atan2(a.dot(b)).max(0.0)
        };
        let turns: Vec<f32> = (0..2 * STEPS).map(turn).collect();
        let place = |k: usize| k as f32 + 0.5 - STEPS as f32;
        // What is turned near a place, and around where. A window that starts wide and
        // closes in does not leap from one corner to the other as the rim gets thicker.
        let around = |middle: f32, window: f32| {
            let mut sum = [0.0; 2];
            for (k, turn) in turns.iter().enumerate() {
                let share = turn * fade((place(k) - middle) / (window * COVER as f32));
                sum[0] += share;
                sum[1] += share * place(k);
            }
            sum
        };
        let mut middle = 0.0;
        for window in [2.2, 1.6, 1.6, 1.2] {
            let [turned, sum] = around(middle, window);
            middle = if turned > 0.0 { sum / turned } else { 0.0 };
        }
        // Hardly a rim. Nor is a round limb one: that turns as much everywhere, and the edge
        // goes where the hand is. But it is when the brush reaches around to the other side.
        let ease = |x: f32| 1.0 - fade(x.max(0.0));
        let [near, turned, whole] = [0.6, 1.0, 1.8].map(|window| around(middle, window)[0]);
        let keen = ease((near / whole.max(1e-6) - 0.42) / 0.2);
        let sure = ease((turned - 0.1) / 0.4) * keen.max(ease((whole - 1.7) / 0.3));
        let limit = (STEPS - COVER) as f32;
        let middle = (middle * sure).clamp(-limit, limit) + STEPS as f32;
        [0.0, -(COVER as f32), COVER as f32].map(|offset| {
            let k = middle + offset;
            let i = (k as usize).min(2 * STEPS - 1);
            path[i].0.lerp(path[i + 1].0, k - i as f32)
        })
    }

    /// How far a cut this way opens up, from 0 along the limb to 1 across it.
    fn gape(&self, at: Vec3, width: f32, along: Vec3) -> f32 {
        let mut limb = Vec3::ZERO;
        let body = self.mold.body();
        for (part, weight) in body.map_or(Vec::new(), |body| body.weights(at, width)) {
            let way = part.rest.end() - part.rest.start();
            limb += way.normalize_or_zero() * weight;
        }
        let (Some(limb), Some(along)) = (limb.try_normalize(), along.try_normalize()) else {
            return 0.5;
        };
        1.0 - limb.dot(along).powi(2)
    }

    /// Pulls a lump from one place to another, in steps too short to tear it.
    fn pull(&mut self, width: f32, from: Vec3, to: Vec3) {
        self.look(from, to, width);
        let steps = ((to - from).length() / (0.35 * width)).ceil().max(1.0);
        let spot = Spot {
            at: from,
            out: Vec3::Y,
            along: Vec3::X,
        };
        self.dab(Dab {
            steep: 1.0,
            spares: false,
            brush: Brush::Move,
            spot,
            width,
            strength: 1.0,
            pull: (to - from) / steps,
            steps: steps as usize,
            flow: None,
            run: 0.0,
            gape: 0.0,
            flanks: [(from, spot.out); 2],
            ..Dab::still(Brush::Move, width)
        });
    }

    /// The nearest place on the surface as it was when the stroke began, and the way out
    /// of it, evened out over `span`.
    fn land(&self, p: Vec3, span: f32) -> (Vec3, Vec3) {
        let distance = |p: Vec3| match self.mask {
            // Paint is not thick.
            Some(_) => self.mold.distance(p),
            None => self.mold.distance(p) - self.lookup(p, true),
        };
        let gradient = |p: Vec3, h: f32| {
            let along = |e: Vec3| distance(p + e * h) - distance(p - e * h);
            Vec3::new(along(Vec3::X), along(Vec3::Y), along(Vec3::Z)) / (2.0 * h)
        };
        let mut at = p;
        for _ in 0..6 {
            let value = distance(at);
            if value.abs() < 0.02 * self.voxel {
                break;
            }
            let slope = gradient(at, 0.5 * self.voxel);
            at -= slope * (value / slope.length_squared().max(0.25));
        }
        (at, gradient(at, span).normalize_or(Vec3::Y))
    }

    fn steep(&self, Spot { at, out, .. }: Spot) -> f32 {
        let distance = |p: Vec3| self.mold.distance(p) - self.lookup(p, true);
        let step = out * self.voxel;
        (distance(at + step) - distance(at - step)) / (2.0 * self.voxel)
    }

    /// The plane that the skin under a brush was nearest to before the stroke, as a place on it
    /// and its direction.
    fn level(&self, spot: Spot, width: f32, is_filling: bool) -> (Vec3, Vec3) {
        // As many places all around, near and far.
        const RINGS: [f32; 2] = [0.35, 0.7];
        const AROUND: usize = 6;
        let (across, ahead) = (spot.across(), spot.ahead());
        // A plane through all of them, as near as it gets.
        let (mut squares, mut sums) = (Mat3::ZERO, Vec3::ZERO);
        for i in 0..RINGS.len() * AROUND {
            let turn =
                (i as f32 + 0.5 * (i / AROUND) as f32) * std::f32::consts::TAU / AROUND as f32;
            let (y, x) = turn.sin_cos();
            let place = Vec3::new(x, y, 0.0) * RINGS[i / AROUND];
            let q = spot.at + (across * place.x + ahead * place.y) * width;
            let height = (self.lookup(q, true) - self.mold.distance(q)) / width;
            // What is far below, behind a rim, is no part of it. A wall beside it is, or the
            // brush would dig into that. Filling is the other way around.
            let off = if is_filling { height } else { -height };
            let share = fade(((off - 0.3) / 0.25).max(0.0));
            let height = height.clamp(-0.7, 0.7);
            let place = place.with_z(1.0);
            squares += Mat3::from_cols(place * place.x, place * place.y, place * place.z) * share;
            sums += place * height * share;
        }
        // With little to go by, it rather stays as level as the skin.
        squares += Mat3::from_diagonal(Vec3::new(0.2, 0.2, 0.05));
        let plane = squares.inverse() * sums;
        // Beside something else, what is there is no reason to dig a hole here.
        let tilt = plane.with_z(0.0).clamp_length_max(1.0);
        let out = spot.out - across * tilt.x - ahead * tilt.y;
        let at = spot.at + spot.out * plane.z.max(-0.2) * width;
        (at, out.normalize_or(spot.out))
    }

    /// Whether a dab brings the skin to a [`level`](Self::level). That shows every little mistake.
    fn is_flattening(&self, dab: &Dab) -> bool {
        dab.brush == Brush::Flat || !dab.evens && self.own_looks_at(Here::Level)
    }

    /// Marks that the stroke in hand looks at the clay between two places and as far from
    /// there as `reach`.
    fn look(&mut self, from: Vec3, to: Vec3, reach: f32) {
        let brick = self.voxel * SIDE as f32;
        let [from, to] = [from, to].map(|p| (p - self.low) / brick);
        // It looks at the neighbors of nodes too.
        let reach = (reach + self.voxel) / brick;
        let way = to - from;
        let [low, high] = [from.min(to) - reach, from.max(to) + reach];
        let [low, high] = [low, high].map(|p| p.floor().as_ivec3());
        for z in low.z..=high.z {
            for y in low.y..=high.y {
                for x in low.x..=high.x {
                    let middle = Vec3::new(x as f32, y as f32, z as f32) + 0.5;
                    let t = (middle - from).dot(way) / way.length_squared().max(1e-12);
                    let away = middle.distance(from + way * t.clamp(0.0, 1.0));
                    // Half the diagonal.
                    if away < reach + 0.87 {
                        self.patch.marks.seen.insert([x, y, z]);
                    }
                }
            }
        }
    }

    /// Whether the finest grid may not grow any more.
    fn is_full(&self) -> bool {
        self.pages.len() - self.free.len() > MOST_FINEST
    }

    /// The coarsest grid that shows something this wide, for a brush that takes the coarse one
    /// from `broad` voxels on.
    fn grid_for(&self, width: f32, broad: f32) -> usize {
        match width / self.voxel {
            wide if wide >= broad => 0,
            wide if wide >= NARROW || self.is_full() => 1,
            _ => 2,
        }
    }

    fn dab(&mut self, dab: Dab) {
        self.clock += 1;
        self.make_room(&dab);
        let Dab { brush, width, .. } = dab;
        let grid = |broad: f32| self.grid_for(width, broad);
        match brush {
            Brush::Clay | Brush::Inflate => self.work(dab, grid(BROAD)),
            Brush::Flat => {
                self.work(dab, grid(BROAD));
                self.polish(&dab);
            }
            // A line is much narrower than the brush, and so is an edge.
            Brush::Crease | Brush::Scar => self.work(dab, grid(4.0 * BROAD)),
            Brush::Edge => self.work(dab, grid(4.0 * BROAD)),
            Brush::Folds | Brush::Bone => self.work(dab, grid(BROAD_FOLDS)),
            Brush::Smooth => {
                for grid in [2, 0] {
                    self.work(dab, grid);
                }
                self.polish(&dab);
            }
            Brush::Vein => {
                let is_thin = width < THREAD * self.voxel && !self.is_full();
                let grid = match width / self.voxel {
                    wide if wide >= BROAD => 0,
                    _ if is_thin => 2,
                    _ => 1,
                };
                self.work(dab, grid);
            }
            Brush::Paint => {
                // A broad brush covers the fine paint too. Paint never needs the finest grid.
                self.work(dab, 1);
                if self.is_broad(width * dab.detail) && self.print.is_none() {
                    self.work(dab, 0);
                }
            }
            Brush::Own => {
                let Some(own) = self.own.clone() else {
                    return;
                };
                if own.recipe.only_drags() {
                    self.carry(dab);
                } else if own.recipe.shapes() {
                    self.work(dab, grid(BROAD / dab.detail));
                    if self.is_flattening(&dab) {
                        self.polish(&dab);
                    }
                }
                if own.recipe.evens() {
                    let dab = Dab { evens: true, ..dab };
                    for grid in [2, 0] {
                        self.work(dab, grid);
                    }
                    self.polish(&dab);
                }
            }
            Brush::Hair | Brush::Feathers | Brush::Trim => {}
            Brush::Move | Brush::Tug | Brush::Twist | Brush::Swell | Brush::Pinch => {
                self.carry(dab);
            }
        }
        self.add_up();
    }

    /// Pulls the skin tight.
    fn tighten(&mut self, tight: &Tight) {
        let mold = self.mold.clone();
        let Some(body) = mold.body() else {
            return;
        };
        let mut snug = tight.pull(body);
        snug.level(|p| self.mold.distance(p));
        self.clock += 1;
        let brick = self.voxel * SIDE as f32;
        let mut bricks = BTreeSet::new();
        // Those where bones push it out. Looking for them everywhere takes far longer.
        let mut pushed = HashSet::new();
        for place in snug.places() {
            if place.height.abs().max(place.pushed) < LEAST * self.voxel {
                continue;
            }
            // From above the higher surface to below the lower one, and what is next to that.
            let around = 0.5 * brick + snug.gap() * place.apart();
            let low = place.height.min(0.0);
            // What pushes it out can stand out further between two places.
            let high = match place.pushed > 0.0 {
                true => place.height.max(place.pushed + snug.gap()),
                false => place.height.max(0.0),
            };
            let steps = ((high - low) / (0.5 * brick)).ceil().max(1.0);
            for step in 0..=steps as usize {
                let up = low + (high - low) * step as f32 / steps;
                let at = (place.at + place.out * up - self.low) / brick;
                let reach = Vec3::splat(around / brick);
                let [from, to] = [at - reach, at + reach].map(|at| at.floor().as_ivec3());
                for z in from.z..=to.z {
                    for y in from.y..=to.y {
                        for x in from.x..=to.x {
                            bricks.insert([x, y, z]);
                            if place.pushed > 0.0 {
                                pushed.insert([x, y, z]);
                            }
                        }
                    }
                }
            }
        }
        let bricks: Vec<_> = bricks.into_iter().collect();
        // Guts can hold the skin further out than there was a grid for.
        let ends = |pick: fn(i32, i32) -> i32| {
            let all = bricks.iter().copied();
            all.reduce(|a, b| [0, 1, 2].map(|i| pick(a[i], b[i])))
        };
        if let Some((low, high)) = ends(i32::min).zip(ends(i32::max)) {
            self.make_room_for(low, high);
        }
        let bricks: Vec<_> = bricks
            .into_iter()
            .filter(|at| self.slot(*at).is_some())
            .collect();
        self.reserve(&bricks, 0, 0.0);
        let this = &*self;
        let inside = snug.inside();
        // It is smooth, so every other node is enough.
        const HALF: usize = SIDE / 2;
        let rough = spread(&bricks, |at| {
            let corner = this.low + Vec3::from_array(at.map(|i| i as f32)) * brick;
            let mut rough = [0.0; HALF * HALF * HALF];
            for (i, height) in rough.iter_mut().enumerate() {
                let node = [i % HALF, i / HALF % HALF, i / HALF / HALF];
                let node = Vec3::from_array(node.map(|i| i as f32));
                *height = this.height_of(&snug, corner + node * 2.0 * this.voxel);
            }
            rough
        });
        let rough: HashMap<_, _> = bricks.iter().zip(rough).collect();
        let pages = spread(&bricks, |at| {
            // The nodes of this brick and one more all around. Straight lines between them would
            // show as facets in the light.
            const WIDE: usize = HALF + 3;
            let next = |[x, y, z]: [i32; 3]| rough.get(&[at[0] + x, at[1] + y, at[2] + z]);
            let mut wide = [0.0; WIDE * WIDE * WIDE];
            for (i, height) in wide.iter_mut().enumerate() {
                let node = [i % WIDE, i / WIDE % WIDE, i / WIDE / WIDE].map(|i| i as i32 - 1);
                let half = HALF as i32;
                let index = |node: [i32; 3]| (node[0] + half * (node[1] + half * node[2])) as usize;
                *height = match next(node.map(|i| i.div_euclid(half))) {
                    Some(there) => there[index(node.map(|i| i.rem_euclid(half)))],
                    // The skin is not that close to where the bricks end.
                    None => rough[at][index(node.map(|i| i.clamp(0, half - 1)))],
                };
            }
            let base = this.cell_at(*at)?.base;
            let base = &this.pages[base as usize - 1];
            let corner = this.low + Vec3::from_array(at.map(|i| i as f32)) * brick;
            // That hardly changes within a brick.
            let inside = inside.as_ref().filter(|_| pushed.contains(at));
            let thick = inside.map(|inside| {
                let corners = [0, 1, 2, 3, 4, 5, 6, 7].map(|i| {
                    let to = [i & 1, i >> 1 & 1, i >> 2].map(|on| on as f32);
                    inside.thickness(corner + Vec3::from_array(to) * brick)
                });
                (inside, corners)
            });
            let mut page = Box::new(EMPTY);
            let mut most = 0.0f32;
            for (i, height) in page.iter_mut().enumerate() {
                let node = [i % NODES, i / NODES % NODES, i / NODES / NODES];
                let shares = node.map(|i| match i % 2 {
                    0 => [1.0 / 6.0, 4.0 / 6.0, 1.0 / 6.0, 0.0],
                    _ => [1.0 / 48.0, 23.0 / 48.0, 23.0 / 48.0, 1.0 / 48.0],
                });
                let from = node.map(|i| i / 2);
                let mut sum = 0.0;
                for (z, c) in shares[2].iter().enumerate() {
                    for (y, b) in shares[1].iter().enumerate() {
                        for (x, a) in shares[0].iter().enumerate() {
                            if a * b * c > 0.0 {
                                let row = from[1] + y + WIDE * (from[2] + z);
                                sum += a * b * c * wide[from[0] + x + WIDE * row];
                            }
                        }
                    }
                }
                if let Some((inside, corners)) = &thick {
                    let to = Vec3::from_array(node.map(|i| i as f32)) * this.voxel;
                    let thick = || {
                        let [x, y, z] = (to / brick).to_array();
                        let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
                        let [a, b, c, d] = [0, 2, 4, 6].map(|i| mix(corners[i], corners[i + 1], x));
                        mix(mix(a, b, y), mix(c, d, y), z)
                    };
                    sum = inside.over_bones(corner + to, base[i], sum, thick);
                }
                // Far below the skin it can come from either side, and does not matter.
                *height = sum.min(base[i] + BELOW * this.voxel);
                most = most.max(height.abs());
            }
            (most >= LEAST * this.voxel).then_some((*at, page))
        });
        let pages = pages.into_iter().flatten().collect();
        self.commit(Outcome { grid: 0, pages });
        self.add_up();
    }

    /// How far out tight skin went, seen from a point near it.
    fn height_of(&self, snug: &Snug, at: Vec3) -> f32 {
        let (away, slope) = self.below(at);
        let (there, known) = snug.height_there(at, away, slope.normalize_or(Vec3::Y));
        if known >= 1.0 {
            return there;
        }
        let (foot, out) = self.foot(at);
        known * there + (1.0 - known) * snug.height(foot, out)
    }

    /// How far a point is from the mold, and how that changes there.
    fn below(&self, p: Vec3) -> (f32, Vec3) {
        self.base(p).unwrap_or_else(|| {
            let step = 0.5 * self.voxel;
            let slope = [Vec3::X, Vec3::Y, Vec3::Z].map(|axis| {
                let [a, b] = [1.0, -1.0].map(|way| self.mold.distance(p + axis * way * step));
                (a - b) / (2.0 * step)
            });
            (self.mold.distance(p), Vec3::from_array(slope))
        })
    }

    /// The place on the mold that a point is above or below, and the way out of it there.
    fn foot(&self, q: Vec3) -> (Vec3, Vec3) {
        let mut foot = q;
        let mut out = Vec3::Y;
        for _ in 0..4 {
            let (away, slope) = self.below(foot);
            out = slope;
            if away.abs() < 0.05 * self.voxel {
                break;
            }
            foot -= slope * (away / slope.length_squared().max(0.25));
        }
        (foot, out.normalize_or(Vec3::Y))
    }

    fn engrave(&mut self, crease: &Crease) {
        let Some(body) = self.mold.body() else {
            return;
        };
        let lines = crease.lines(body);
        self.clock += 1;
        for grid in 0..3 {
            let voxel = self.step(grid);
            let is_here = |line: &&Line| {
                let own = match line.width / self.voxel {
                    wide if wide >= BROAD => 0,
                    wide if wide >= 0.25 * BROAD => 1,
                    _ => 2,
                };
                own == grid
            };
            let lines: Vec<_> = lines.iter().filter(is_here).collect();
            let mut bricks = BTreeSet::new();
            let widest = lines.iter().map(|line| line.width).fold(0.0, f32::max);
            for line in &lines {
                for [at, out, ahead] in line.spots() {
                    let mut dab = Dab::still(Brush::Clay, line.width);
                    dab.spot = Spot {
                        at,
                        out,
                        along: ahead,
                    };
                    self.make_room(&dab);
                    bricks.extend(self.reached(&dab, grid));
                }
            }
            let bricks: Vec<_> = bricks.into_iter().collect();
            self.reserve(&bricks, grid, widest);
            let this = &*self;
            let brick = voxel * SIDE as f32;
            let pages = spread(&bricks, |at| {
                let corner = this.low + Vec3::from_array(at.map(|i| i as f32)) * brick;
                let middle = corner + 0.5 * brick;
                let near = lines.iter().map(|line| line.near(middle, 0.87 * brick));
                let near: Vec<_> = near.collect();
                if near.iter().all(Vec::is_empty) {
                    return None;
                }
                let old = this.page_at(*at, grid);
                let mut page = Box::new(old.map_or(EMPTY, |i| *this.pages[i as usize - 1]));
                let mut most = 0.0f32;
                for (i, height) in page.iter_mut().enumerate() {
                    let node = [i % NODES, i / NODES % NODES, i / NODES / NODES];
                    let q = corner + Vec3::from_array(node.map(|i| i as f32)) * voxel;
                    let lines = lines.iter().zip(&near);
                    // Where lines meet, they are no deeper than the deepest of them.
                    let heights = lines.map(|(line, near)| line.height(near, q, voxel));
                    let (deep, high) = heights.fold((0.0f32, 0.0f32), |(deep, high), more| {
                        (deep.min(more), high.max(more))
                    });
                    let more = deep + high;
                    *height += more;
                    most = most.max(more.abs());
                }
                (most >= LEAST * voxel).then_some((*at, page))
            });
            let pages = pages.into_iter().flatten().collect();
            self.commit(Outcome { grid, pages });
        }
        self.add_up();
    }

    /// Whether the coarse grid is fine enough for a brush.
    fn is_broad(&self, width: f32) -> bool {
        width >= BROAD * self.voxel
    }

    fn work(&mut self, dab: Dab, grid: usize) {
        let outcome = self.outcome(dab, grid);
        if grid > 0 || self.is_full() || matches!(dab.brush, Brush::Paint | Brush::Hair) {
            self.commit(outcome);
            return;
        }
        self.keep_straight(&outcome);
        self.commit(outcome);
        // These go on from what is there, and the others can wait until the end of the stroke.
        if dab.is_evening() || self.is_flattening(&dab) {
            self.round_off(false);
        }
    }

    /// Takes the clay of all grids along.
    fn carry(&mut self, dab: Dab) {
        // All have to see the clay as it was before another one moved.
        for outcome in [2, 1, 0].map(|grid| self.outcome(dab, grid)) {
            if outcome.grid == 0 && !self.is_full() && !self.is_sketch {
                self.keep_straight(&outcome);
            }
            self.commit(outcome);
        }
    }

    /// Remembers what the coarse grid was like where it is about to change, for
    /// [`round_off`](Self::round_off).
    fn keep_straight(&mut self, outcome: &Outcome) {
        for (at, _) in &outcome.pages {
            if !self.straight.contains_key(at) {
                let page = self.page_at(*at, 0);
                let page = page.map(|page| self.pages[page as usize - 1].clone());
                self.straight.insert(*at, page);
            }
        }
    }

    /// Makes up for the straight lines between the nodes of the coarse grid, wherever that has
    /// changed since the last time.
    fn round_off(&mut self, is_soft: bool) {
        let straight: Vec<_> = std::mem::take(&mut self.straight).into_iter().collect();
        let changes = spread(&straight, |(at, old)| {
            let new = self.page_at(*at, 0);
            let mut change = Box::new(new.map_or(EMPTY, |page| *self.pages[page as usize - 1]));
            if let Some(old) = old {
                let both = change.iter_mut().zip(&**old);
                both.for_each(|(new, old)| *new -= old);
            }
            (*at, change)
        });
        let rounded = self.rounded(&changes.into_iter().collect(), is_soft);
        self.commit(rounded);
    }

    /// Whether a brush that takes along what is there does it to the skin of the body itself on
    /// this grid. Each of the others only brings what is on it. Moving always does it on the
    /// coarse one, and has nothing to look out for.
    fn is_own(&self, dab: &Dab, grid: usize) -> bool {
        match dab.brush {
            Brush::Pinch => grid == self.grid_for(dab.width, 2.0 * BROAD),
            Brush::Own => {
                self.own_carries().is_some() && grid == self.grid_for(dab.width, BROAD / dab.detail)
            }
            _ => dab.flow.is_some() && grid > 0 && grid == self.grid_for(dab.width, BROAD),
        }
    }

    /// What a dab makes of each page of one grid that it reaches.
    fn outcome(&mut self, dab: Dab, grid: usize) -> Outcome {
        let fine = grid > 0;
        // Where the skin of the body itself gets pinched.
        let is_own = self.is_own(&dab, grid);
        let carries = self.own_carries();
        let is_pinching = dab.brush == Brush::Pinch || carries.is_some();
        let brings = (dab.brush.grabs() || dab.is_evening() || is_pinching) && !is_own;
        let bricks = match grid {
            2 if brings => self.reached_finest(&dab),
            1 if brings && dab.brush.grabs() => {
                self.reached_fine(&dab, |cell| cell.fine.iter().any(|page| *page > 0))
            }
            _ => self.reached(&dab, grid),
        };
        let voxel = self.step(grid);
        let brick = voxel * SIDE as f32;
        let corner = |at: [i32; 3]| self.low + Vec3::from_array(at.map(|i| i as f32)) * brick;

        // Smoothing has nothing to do where there is nothing, and moving only where there
        // is something to bring.
        let reach = match dab.brush {
            // A wide one evens out what is there with nothing around it, which does not
            // have to spread.
            _ if dab.is_evening() && fine && dab.blur() > brick => Some(0.0),
            _ if dab.is_evening() && fine => Some(dab.blur().max(voxel)),
            // Nothing in a ball that turns or swells comes from further off than its size.
            Brush::Twist | Brush::Swell if fine && !is_own => Some(dab.width),
            brush if brush.grabs() && fine && !is_own => Some(dab.pull.length() * dab.steps as f32),
            Brush::Pinch if !is_own => Some(PINCH / OVERLAP * dab.width),
            Brush::Own if !is_own && carries.is_some() => carries.map(|far| far * dab.width),
            Brush::Paint
                if fine && self.is_broad(dab.width * dab.detail) && self.print.is_none() =>
            {
                Some(0.0)
            }
            _ => None,
        };
        let mut bricks = bricks;
        if dab.brush == Brush::Paint {
            if reach.is_some() {
                bricks = self.near_clay(bricks, 0.0, grid);
            }
            if fine {
                // Whole coarse bricks at once, because it takes a while to find out how far
                // the mold is.
                let mut near = HashMap::new();
                let size = self.voxel * SIDE as f32;
                bricks.retain(|at| {
                    let (above, _) = parent(*at);
                    *near.entry(above).or_insert_with(|| {
                        let above = Vec3::from_array(above.map(|i| i as f32 + 0.5));
                        self.rough_base(self.low + above * size).abs() < 1.5 * size
                    })
                });
            }
        }
        // Where there is nothing, and nothing gets there, nothing changes.
        let matters = |at: &[i32; 3]| {
            let middle = corner(*at) + 0.5 * brick;
            if dab.brush == Brush::Paint {
                // It is only ever looked up right on the surface.
                let is_near = self.rough_base(middle).abs() < 1.2 * (0.87 * brick + self.voxel);
                let own = self.own.as_deref().filter(|_| is_near);
                return is_near
                    && own.is_none_or(|own| !self.own_skips(own, &dab, corner(*at), voxel));
            }
            if let Some(own) = &self.own {
                return !self.own_skips(own, &dab, corner(*at), voxel);
            }
            if dab.flow.is_some() && is_own {
                let source = dab.source(middle);
                let far = 1.0 - self.dragged(&dab, middle, source, 2.0 * 0.87 * brick).1;
                return far < 1.0;
            }
            if dab.brush != Brush::Edge {
                return true;
            }
            let distance = self.rough_base(middle) - self.lookup(middle, false);
            let wanted = dab.keen(middle, distance);
            // Half the diagonal, and some more because clay can be steep.
            let far = self.keen_reach(dab.width) + 1.5 * 0.87 * brick;
            distance.min(wanted) < far && distance.max(wanted) > -far
        };
        let mut bricks: Vec<_> = if dab.flow.is_some() || self.own.is_some() {
            bricks.into_par_iter().filter(matters).collect()
        } else {
            bricks.into_iter().filter(matters).collect()
        };
        if let Some(reach) = reach {
            bricks = self.near_clay(bricks, reach, grid);
        }
        if dab.brush.grabs() && fine && !is_own {
            // Most of those get nothing, because it was not pulled exactly there.
            let has_clay = |at: [i32; 3]| {
                let page = self.page_at(at, grid);
                page.is_some_and(|page| self.holds_any(page))
            };
            bricks.retain(|at| self.is_brought(&dab, *at, grid, has_clay));
        }
        self.reserve(&bricks, grid, dab.width);
        if dab.is_evening() && !fine {
            // It looks across to what is next to them.
            let next = bricks.iter().flat_map(|at| {
                (0..6).map(|k| {
                    let mut at = *at;
                    at[k / 2] += if k % 2 == 0 { 1 } else { -1 };
                    at
                })
            });
            let next: BTreeSet<_> = next.collect();
            self.measure_mold(&next.into_iter().collect::<Vec<_>>());
        }
        let own = self.own.clone();
        let own = own.as_deref();
        let looks_at = |here| self.own_looks_at(here);
        if dab.brush == Brush::Folds || looks_at(Here::Folds) {
            self.fold(&bricks, dab.width, voxel);
        }
        let this = &*self;
        let is_evening = dab.is_evening() && !fine;
        let evening = is_evening.then(|| {
            let reach = (dab.blur() / voxel).ceil() as i32;
            let stands = this.stands(&bricks, reach);
            let changes = spread(&bricks, |at| {
                let stands_here = &stands[at].all;
                let mut change = this.evened(*at, reach, grid, Some(&stands));
                let both = change.iter_mut().zip(&**stands_here);
                both.for_each(|(evened, stands)| *evened -= stands);
                (*at, change)
            });
            let kept = this.sinks(&dab, &bricks, reach, &stands);
            (changes.into_iter().collect::<HashMap<_, _>>(), kept)
        });
        let results = spread(&bricks, |at| {
            let (evened, exact);
            let base = if grid == 1 && this.is_flattening(&dab) {
                exact = this.true_base(*at);
                Some(&*exact)
            } else if fine {
                let needs = match dab.brush {
                    Brush::Clay | Brush::Folds | Brush::Bone | Brush::Edge | Brush::Flat => true,
                    Brush::Inflate => dab.steep > PILED,
                    Brush::Own => this.own_looks_at(Here::Depth) || this.own_looks_at(Here::Body),
                    _ => false,
                };
                evened = needs.then(|| this.even_base(*at, grid));
                evened.as_deref()
            } else {
                let cell = this.cell_at(*at).expect("it has a page");
                Some(&*this.pages[cell.base as usize - 1])
            };
            let corner = this.low + Vec3::from_array(at.map(|i| i as f32)) * brick;
            let old = this.page_at(*at, grid);
            let old = old.map_or(&EMPTY, |page| &*this.pages[page as usize - 1]);
            let folds = this
                .folds
                .as_ref()
                .and_then(|(_, folds)| folds.pages.get(at));
            let folds = folds.map(|page| &**page);
            let is_new = this.page_at(*at, grid).is_none();
            let new = match dab.brush {
                Brush::Paint => this.paint(&dab, grid, corner, old, this.start_of(*at, grid)),
                Brush::Vein => this.cord(&dab, grid, corner, old, this.start_of(*at, grid)),
                _ if dab.is_evening() => {
                    let evening = evening.as_ref();
                    let evening = evening.map(|(changes, sinks)| (&*changes[at], *sinks));
                    this.smooth(&dab, grid, *at, old, evening)
                }
                Brush::Own => this.own_shape(own?, &dab, grid, corner, old, base, folds),
                _ => this.shape(&dab, grid, corner, old, base, folds),
            }?;
            let least = if is_new { LEAST * voxel } else { 0.0 };
            new.iter()
                .any(|value| value.abs() >= least)
                .then_some((*at, new))
        });
        Outcome {
            grid,
            pages: results.into_iter().flatten().collect(),
        }
    }

    /// Whether moving brings something to a brick of a grid, or takes it away. `has_clay` tells
    /// where there is any.
    fn is_brought(
        &self,
        dab: &Dab,
        at: [i32; 3],
        grid: usize,
        has_clay: impl Fn([i32; 3]) -> bool,
    ) -> bool {
        let brick = self.step(grid) * SIDE as f32;
        let ends: [Vec3; 8] = std::array::from_fn(|i| {
            let end = [0, 1, 2].map(|axis| (at[axis] + (i as i32 >> axis & 1)) as f32);
            let corner = self.low + Vec3::from_array(end) * brick;
            (dab.source(corner) - self.low) / brick
        });
        // The way there is not straight.
        let low = ends.into_iter().fold(ends[0], Vec3::min) - 0.5;
        let high = ends.into_iter().fold(ends[0], Vec3::max) + 0.5;
        let [low, high] = [low, high].map(|p| p.floor().as_ivec3());
        has_clay(at)
            || (low.z..=high.z)
                .any(|z| (low.y..=high.y).any(|y| (low.x..=high.x).any(|x| has_clay([x, y, z]))))
    }

    /// How much further out the skin of the body is at a place where flesh was dragged to from
    /// `source`, and how close the surface is, now or before: from 0 to 1. What is within `slack`
    /// of it counts as close too.
    fn dragged(&self, dab: &Dab, q: Vec3, source: Vec3, slack: f32) -> (f32, f32) {
        let [here, there] = [q, source].map(|q| self.rough_base(q));
        let [old, new] = [(here, q), (there, source)].map(|(base, q)| base - self.lookup(q, false));
        let far = old.min(new).max(-old.max(new)) - slack;
        let near = fade(((far / dab.width - 0.1) / 0.2).max(0.0));
        (here - there, near)
    }

    /// The bricks of the fine grid in reach of a brush that [grabs](Brush::grabs), but for those
    /// that get nothing from any cell that `matters`. Most creatures have fine clay in few
    /// places, and it takes far longer to ask for each fine brick.
    fn reached_fine(&self, dab: &Dab, matters: impl Fn(&Cell) -> bool) -> Vec<[i32; 3]> {
        let has_any = |at: [i32; 3]| self.cell_at(at).is_some_and(&matters);
        let cells = self.reached(dab, 0).into_iter();
        let cells: HashSet<_> = cells
            .filter(|at| self.is_brought(dab, *at, 0, has_any))
            .collect();
        if cells.is_empty() {
            return Vec::new();
        }
        let mut bricks = self.reached(dab, 1);
        bricks.retain(|at| cells.contains(&parent(*at).0));
        bricks
    }

    /// The bricks of the finest grid that smoothing or moving can change. There are far too many
    /// to go through all that are in reach.
    fn reached_finest(&self, dab: &Dab) -> Vec<[i32; 3]> {
        if self.tables.is_empty() {
            return Vec::new();
        }
        let has_any = |at: [i32; 3]| {
            let (cell, child) = parent(at);
            let table = self.cell_at(cell).and_then(|cell| self.table(cell.finest));
            table.is_some_and(|table| table[child] > 0)
        };
        let is_near = |at: &[i32; 3]| match dab.brush {
            brush if brush.grabs() => self.is_brought(dab, *at, 1, has_any),
            _ => (0..27).any(|i| {
                let way = [i % 3 - 1, i / 3 % 3 - 1, i / 9 - 1];
                has_any([0, 1, 2].map(|axis| at[axis] + way[axis]))
            }),
        };
        let fine = if dab.brush.grabs() {
            self.reached_fine(dab, |cell| cell.finest > 0)
        } else {
            self.reached_within(dab, |at| {
                (0..27).any(|i| {
                    let way = [i % 3 - 1, i / 3 % 3 - 1, i / 9 - 1];
                    let at = [0, 1, 2].map(|axis| at[axis] + way[axis]);
                    self.cell_at(at).is_some_and(|cell| cell.finest > 0)
                })
            })
        };
        let fine = fine.into_iter().filter(is_near);
        fine.flat_map(children).collect()
    }

    /// What [`Brush::Smooth`] makes of each node of the page that starts at `first`. The finer
    /// grids even out what is on them. The coarse one evens out the whole surface, and so the
    /// creases of the flesh under the clay too.
    fn evened(
        &self,
        at: [i32; 3],
        reach: i32,
        grid: usize,
        stands: Option<&HashMap<[i32; 3], Stand>>,
    ) -> Box<Page> {
        average(reach, |axis, step| {
            let mut there = at;
            there[axis] += step;
            match stands {
                Some(stands) => Some(&*stands[&there].all),
                None => {
                    let page = self.page_at(there, grid);
                    page.map(|page| &*self.pages[page as usize - 1])
                }
            }
        })
    }

    /// How far each node of these coarse bricks, and of what is up to `reach` nodes from them
    /// along an axis, is inside the surface.
    fn stands(&self, bricks: &[[i32; 3]], reach: i32) -> HashMap<[i32; 3], Stand> {
        let side = SIDE as i32;
        let key = |at: &[i32; 3]| [at[2], at[1], at[0]];
        debug_assert!(bricks.is_sorted_by_key(key));
        let [back, ahead] = [(-reach).div_euclid(side), (side + reach).div_euclid(side)];
        let next = bricks.iter().flat_map(|at| {
            (0..3).flat_map(move |axis| {
                (back..=ahead).map(move |step| {
                    let mut at = *at;
                    at[axis] += step;
                    at
                })
            })
        });
        let next: BTreeSet<_> = next.collect();
        let stands = spread(&next.into_iter().collect::<Vec<_>>(), |at| {
            let page = |page: u32| (page > 0).then(|| &*self.pages[page as usize - 1]);
            // Around them, a look at some of it is enough, whatever happens to be known.
            let is_inside = bricks.binary_search_by_key(&key(at), key).is_ok();
            let base = self.cell_at(*at).filter(|cell| cell.is_exact && is_inside);
            let base = base.and_then(|cell| page(cell.base));
            let sketched;
            let base = match base {
                Some(base) => base,
                None => {
                    sketched = self.sketched_base(*at);
                    &*sketched
                }
            };
            let height = self.page_at(*at, 0).and_then(page);
            const MORE: usize = FINER + 1;
            let fine: [_; MORE * MORE * MORE] = std::array::from_fn(|i| {
                let child = [i % MORE, i / MORE % MORE, i / MORE / MORE];
                let child = [0, 1, 2].map(|axis| at[axis] * FINER as i32 + child[axis] as i32);
                self.page_at(child, 1).and_then(page)
            });
            let stands = std::array::from_fn(|i| {
                let node = [i % NODES, i / NODES % NODES, i / NODES / NODES].map(|i| i * FINER);
                let [x, y, z] = node.map(|i| i / SIDE);
                let fine = fine[x + MORE * (y + MORE * z)];
                let [x, y, z] = node.map(|i| i % SIDE);
                let fine = fine.map_or(0.0, |fine| fine[x + NODES * (y + NODES * z)]);
                height.map_or(0.0, |height| height[i]) + fine - base[i]
            });
            let stand = Stand {
                all: Box::new(stands),
                body: Box::new(*base),
            };
            (*at, stand)
        });
        stands.into_iter().collect()
    }

    /// About how far the skin of the body is from each node of a coarse brick, from a few of
    /// them.
    fn sketched_base(&self, at: [i32; 3]) -> Box<Page> {
        let near = (0..27).map(|i| {
            let node = [i % 3, i / 3 % 3, i / 9].map(|i| i * SIDE as i32 / 2);
            self.base_node([0, 1, 2].map(|axis| at[axis] * SIDE as i32 + node[axis]))
        });
        let shares: [[f32; 3]; NODES] = std::array::from_fn(|i| {
            let x = i as f32 / (SIDE / 2) as f32;
            [
                0.5 * (x - 1.0) * (x - 2.0),
                x * (2.0 - x),
                0.5 * x * (x - 1.0),
            ]
        });
        finer(near.collect(), &[&shares; 3])
    }

    /// What is on the coarse grid at each node of a fine brick, or was `before` the stroke.
    fn coarse_height(&self, at: [i32; 3], before: bool) -> Box<Page> {
        const NEAR: usize = SIDE / FINER + 1;
        let above = parent(at).0;
        let page = self.page_at(above, 0);
        let Some(page) = page.and_then(|page| self.values(page, before)) else {
            return Box::new(EMPTY);
        };
        let steps = SIDE / FINER;
        let first = at.map(|i| i.rem_euclid(FINER as i32) as usize * steps);
        let near = (0..NEAR * NEAR * NEAR).map(|i| {
            let [x, y, z] = [i % NEAR, i / NEAR % NEAR, i / NEAR / NEAR];
            page[first[0] + x + NODES * (first[1] + y + NODES * (first[2] + z))]
        });
        let shares: [[f32; NEAR]; NODES] = std::array::from_fn(|i| {
            let x = i as f32 / FINER as f32;
            std::array::from_fn(|k| (1.0 - (x - k as f32).abs()).max(0.0))
        });
        finer(near.collect(), &[&shares; 3])
    }

    /// How far from the skin [`Brush::Edge`] works. A wide one needs no more than what rays go
    /// by next to the skin.
    fn keen_reach(&self, width: f32) -> f32 {
        (KEEN * width).min(2.0 * self.voxel)
    }

    /// Whether what is in a coarse brick may be this near to the surface.
    fn is_by_surface(&self, at: &[i32; 3], reach: f32) -> bool {
        let size = self.voxel * SIDE as f32;
        let middle = Vec3::from_array(at.map(|i| i as f32 + 0.5));
        let middle = self.low + middle * size;
        let away = (self.rough_base(middle) - self.lookup(middle, false)).abs();
        // Half the diagonal, and some more because clay can be steep.
        away < reach + 2.0 * 0.87 * size
    }

    /// What the fine grid has to add to a change of the coarse one. That goes in straight lines
    /// from node to node, and where it takes away much of the shape of the body, those show as
    /// facets. This makes the change a smooth one.
    ///
    /// One curve goes through all nodes, and ripples along edges that are steep for the grid. A
    /// soft one passes them by and does not.
    fn rounded(&self, changes: &HashMap<[i32; 3], Box<Page>>, is_soft: bool) -> Outcome {
        // It spans two coarse voxels. This is one more on each side.
        const NEAR: usize = SIDE / FINER + 3;
        let side = SIDE as i32;
        let voxel = self.step(1);
        let brick = voxel * SIDE as f32;
        let mut above: Vec<_> = changes.keys().copied().collect();
        above.sort_unstable();
        let bricks = spread(&above, |at| {
            self.is_by_surface(at, 4.0 * brick).then(|| children(*at))
        });
        let bricks: Vec<_> = bricks.into_iter().flatten().flatten().collect();
        // How much of each of those each node gets, less what it has anyway.
        let steps = FINER as i32;
        let round: [[f32; NEAR]; NODES] = std::array::from_fn(|i| {
            let first = (i / FINER).min(1);
            let x = i as f32 / FINER as f32 - first as f32;
            let mut shares = [0.0; NEAR];
            let of = curve(x, is_soft);
            for (k, share) in of.into_iter().enumerate() {
                shares[first + k] = share;
            }
            shares
        });
        let straight: [[f32; NEAR]; NODES] = std::array::from_fn(|i| {
            let first = (i / FINER).min(1);
            let x = i as f32 / FINER as f32 - first as f32;
            let mut shares = [0.0; NEAR];
            shares[first + 1] = 1.0 - x;
            shares[first + 2] = x;
            shares
        });
        let pages = spread(&bricks, |at| {
            // Whether the skin can be in it. Dragged clay can be so steep that the middle alone
            // does not tell.
            let mut inside = [f32::INFINITY, f32::NEG_INFINITY];
            for i in 0..8 {
                let corner = [i & 1, i >> 1 & 1, i >> 2];
                let node = [0, 1, 2].map(|axis| (at[axis] + corner[axis]) as f32);
                let q = self.low + Vec3::from_array(node) * brick;
                let here = self.lookup(q, false) - self.rough_base(q);
                inside = [inside[0].min(here), inside[1].max(here)];
            }
            let more = 0.5 * (inside[1] - inside[0]).max(brick);
            if inside[0] > more || inside[1] < -more {
                return None;
            }
            let first = at.map(|i| i * side / steps - 1);
            // They are on two pages at most along each axis.
            let low = first.map(|i| i.div_euclid(side));
            let there: [_; 8] = std::array::from_fn(|i| {
                changes.get(&[
                    low[0] + (i & 1) as i32,
                    low[1] + (i >> 1 & 1) as i32,
                    low[2] + (i >> 2) as i32,
                ])
            });
            if there.iter().all(Option::is_none) {
                return None;
            }
            let near: [f32; NEAR * NEAR * NEAR] = std::array::from_fn(|i| {
                let offset = [i % NEAR, i / NEAR % NEAR, i / NEAR / NEAR];
                let node =
                    [0, 1, 2].map(|axis| (first[axis] - low[axis] * side) as usize + offset[axis]);
                let [x, y, z] = node.map(|i| i / SIDE);
                let page = there[x + 2 * (y + 2 * z)];
                let [x, y, z] = node.map(|i| i % SIDE);
                page.map_or(0.0, |page| page[x + NODES * (y + NODES * z)])
            });
            // Where it hardly bends, straight lines are as good.
            let strides = [1, NEAR, NEAR * NEAR];
            let bends = |i: usize| {
                strides.iter().any(|stride| {
                    let k = i / stride % NEAR;
                    k > 0 && k + 1 < NEAR && {
                        let bend = near[i - stride] + near[i + stride] - 2.0 * near[i];
                        bend.abs() > 2.0 * FACET * voxel
                    }
                })
            };
            if !(0..near.len()).any(bends) {
                return None;
            }
            let near = near.to_vec();
            let round = finer(near.clone(), &[&round; 3]);
            let straight = finer(near, &[&straight; 3]);
            let old = self.page_at(*at, 1);
            let mut new = Box::new(old.map_or(EMPTY, |page| *self.pages[page as usize - 1]));
            let mut most: f32 = 0.0;
            for (i, value) in new.iter_mut().enumerate() {
                let change = round[i] - straight[i];
                *value += change;
                most = most.max(change.abs());
            }
            let least = if old.is_some() { 0.0 } else { FACET * voxel };
            (most > least).then_some((*at, new))
        });
        Outcome {
            grid: 1,
            pages: pages.into_iter().flatten().collect(),
        }
    }

    /// Every other dab does the work of two, because it takes a while.
    fn polish(&mut self, dab: &Dab) {
        if (dab.run / SPACING).round() as i64 % 2 == 0 {
            let polished = self.polished(dab);
            self.commit(polished);
        }
    }

    /// What [`Brush::Smooth`] does last. What it did on the coarse grid goes in straight lines
    /// from node to node, which shows as facets where a small round part has lost much of its
    /// shape. The fine grid gets rid of those.
    fn polished(&self, dab: &Dab) -> Outcome {
        const GRID: usize = 1;
        let voxel = self.step(GRID);
        let brick = voxel * SIDE as f32;
        let corner = |at: [i32; 3]| self.low + Vec3::from_array(at.map(|i| i as f32)) * brick;
        let page = |at: [i32; 3], grid: usize| {
            let page = self.page_at(at, grid)?;
            Some(&*self.pages[page as usize - 1])
        };
        let is_full = self.is_full();
        let bricks = self.reached_within(dab, |at| {
            let is_exact = self.cell_at(*at).is_some_and(|cell| cell.is_exact);
            is_exact && self.is_by_surface(at, brick)
        });
        let is_near = |at: &[i32; 3], reach: f32| {
            let middle = corner(*at) + 0.5 * brick;
            (self.rough_base(middle) - self.lookup(middle, false)).abs() < reach * brick
        };
        let is_wanted = |at: &[i32; 3]| !(is_full && page(*at, GRID).is_none()) && is_near(at, 1.0);
        let bricks = spread(&bricks, |at| is_wanted(at).then_some(*at));
        let bricks: Vec<_> = bricks.into_iter().flatten().collect();
        let next = bricks.iter().flat_map(|at| {
            (0..7).map(|k| {
                let mut at = *at;
                if k < 6 {
                    at[k / 2] += if k % 2 == 0 { 1 } else { -1 };
                }
                at
            })
        });
        let next: BTreeSet<_> = next.collect();
        let next: Vec<_> = next.into_iter().collect();
        // How far each node is inside the surface.
        let stands = spread(&next, |at| {
            let base = match is_near(at, 1.15) {
                true => self.true_base(*at),
                false => self.even_base(*at, GRID).into(),
            };
            let own = page(*at, GRID).unwrap_or(&EMPTY);
            let coarse = self.coarse_height(*at, false);
            let stands = std::array::from_fn(|i| own[i] + coarse[i] - base[i]);
            (*at, Box::new(stands))
        });
        let stands: HashMap<_, Box<Page>> = stands.into_iter().collect();
        // One coarse voxel to either side.
        let reach = ((dab.blur() / voxel).round() as i32).clamp(1, FINER as i32);
        let pages = spread(&bricks, |at| {
            let evened = average(reach, |axis, step| {
                let mut there = *at;
                there[axis] += step;
                Some(&*stands[&there])
            });
            let old = page(*at, GRID);
            let mut new = Box::new(*old.unwrap_or(&EMPTY));
            let mut most: f32 = 0.0;
            let (shares, stands) = (self.evens(dab, corner(*at), voxel), &stands[at]);
            for (i, value) in new.iter_mut().enumerate() {
                let rest = 1.0 - shares[i];
                let change = (evened[i] - stands[i]) * (1.0 - rest * rest);
                *value += change;
                most = most.max(change.abs());
            }
            let least = if old.is_some() { 0.0 } else { FACET * voxel };
            (most > least).then_some((*at, new))
        });
        Outcome {
            grid: GRID,
            pages: pages.into_iter().flatten().collect(),
        }
    }

    /// Finds out how the skin folds on pages that this stroke has not been to.
    fn fold(&mut self, bricks: &[[i32; 3]], width: f32, voxel: f32) {
        let Some(body) = self.mold.body() else {
            return;
        };
        let known = self.folds.take().filter(|(made_for, _)| *made_for == width);
        let mut folds = known.map_or_else(
            || Folds {
                wrinkles: Wrinkles::new(body, width, voxel),
                pages: HashMap::new(),
            },
            |(_, folds)| folds,
        );
        let is_new = |at: &&[i32; 3]| !folds.pages.contains_key(*at);
        let new: Vec<_> = bricks.iter().filter(is_new).copied().collect();
        let brick = voxel * SIDE as f32;
        let made = spread(&new, |at| {
            let corner = self.low + Vec3::from_array(at.map(|i| i as f32)) * brick;
            let near = folds.wrinkles.near(corner + 0.5 * brick, 0.87 * brick);
            let mut heights = Box::new([0.0; PAGE]);
            let mut parted = Vec::new();
            for (i, height) in heights.iter_mut().enumerate() {
                let node = [i % NODES, i / NODES % NODES, i / NODES / NODES];
                let q = corner + Vec3::from_array(node.map(|i| i as f32)) * voxel;
                *height = folds.wrinkles.height(q, &near, &mut parted);
            }
            (*at, heights)
        });
        folds.pages.extend(made);
        self.folds = Some((width, folds));
    }

    /// One page of a mask after a dab, or `None` if that changes nothing. `start` is the page
    /// as it was before the stroke, if there was one.
    ///
    /// Every dab goes from there, and the one that does the most at a place counts. So a
    /// stroke is as strong as its strength says, no matter how the hand shakes.
    fn paint(
        &self,
        dab: &Dab,
        grid: usize,
        corner: Vec3,
        old: &Page,
        start: Option<&Page>,
    ) -> Option<Box<Page>> {
        let Spot { at, out, .. } = dab.spot;
        let voxel = self.step(grid);
        let fine = grid > 0;
        let goal = if dab.strength > 0.0 { 1.0 } else { 0.0 };
        // The coarse grid is too coarse for a stamp.
        let print = self.print.as_deref();
        let is_broad = self.is_broad(dab.width * dab.detail) && print.is_none();
        let cover = self
            .own
            .as_deref()
            .map(|own| self.own_cover(own, dab, corner, voxel));
        let [across, ahead] = [dab.spot.across(), dab.spot.ahead()];
        let mut new: Option<Box<Page>> = None;
        for (i, &now) in old.iter().enumerate() {
            let node = [i % NODES, i / NODES % NODES, i / NODES / NODES];
            let q = corner + Vec3::from_array(node.map(|i| i as f32)) * voxel;
            let away = q.distance(at) / dab.width;
            if away >= 1.0 {
                continue;
            }
            let before = start.map_or(0.0, |start| start[i]);
            let under = if fine && !is_broad {
                self.sample(q, 0, true)
            } else {
                0.0
            };
            let after = |weight: f32| {
                if fine && is_broad {
                    // The coarse grid gets the paint, and this fades out under it.
                    let after = before * (1.0 - weight);
                    return if after.abs() < now.abs() { after } else { now };
                }
                let after = before + (goal - before - under) * weight;
                if goal > 0.0 {
                    after.max(now)
                } else {
                    after.min(now)
                }
            };
            let shape = match (print, &cover) {
                (_, Some(cover)) => cover[i].max(0.0),
                (Some(print), _) => {
                    let off = (q - at) / dab.width;
                    print.at(off.dot(across), off.dot(ahead))
                }
                _ => fade(((away - self.hardness) / (1.0 - self.hardness)).max(0.0)),
            };
            let weight = match cover {
                Some(_) => shape,
                None => shape * dab.strength.abs().min(1.0),
            };
            // Most of it is done already by the dab before.
            if after(weight) == now {
                continue;
            }
            // Not on the other side of something thin, or across a gap.
            let facing = self
                .base(q)
                .map_or(1.0, |(_, slope)| slope.normalize_or(out).dot(out));
            let after = after(weight * fade(((0.3 - facing) / 0.4).max(0.0)));
            if after != now {
                new.get_or_insert_with(|| Box::new(*old))[i] = after;
            }
        }
        new
    }

    /// One page after a dab of [`Brush::Vein`], or `None` if that changes nothing. `start` is
    /// the page as it was before the stroke, if there was one.
    ///
    /// As with paint, the dab that does the most at a place counts, so a vein is as high where
    /// its dabs overlap, and where it meets itself, as anywhere else.
    fn cord(
        &self,
        dab: &Dab,
        grid: usize,
        corner: Vec3,
        old: &Page,
        start: Option<&Page>,
    ) -> Option<Box<Page>> {
        let Spot { at, out, .. } = dab.spot;
        let (width, voxel) = (dab.width, self.step(grid));
        let mut new: Option<Box<Page>> = None;
        for (i, &now) in old.iter().enumerate() {
            let node = [i % NODES, i / NODES % NODES, i / NODES / NODES];
            let q = corner + Vec3::from_array(node.map(|i| i as f32)) * voxel;
            if q.distance_squared(at) >= width * width {
                continue;
            }
            // The nearest place on the line, going along the surface.
            let near = dab.flanks.map(|(end, end_out)| {
                let way = end - at;
                let t = (q - at).dot(way) / way.length_squared().max(1e-12);
                let t = t.clamp(0.0, 1.0);
                let gap = q - (at + way * t);
                let up = gap.dot(out.lerp(end_out, t).normalize_or(out));
                let aside = (gap.length_squared() - up * up).max(0.0).sqrt();
                (aside / width, up / width, t)
            });
            let side = usize::from(near[1].0 < near[0].0);
            let (aside, up, t) = near[side];
            if aside >= 1.0 {
                continue;
            }
            let run = dab.run + if side == 0 { -t } else { t };
            let rise = ((run + 0.5) / RISE).clamp(0.0, 1.0);
            // Round on top, and it runs out softly into the skin.
            let round = fade(aside);
            let depth = fade(((up.abs() - 0.6) / 0.4).max(0.0));
            let height = CORD * width * dab.strength * round * rise * depth;
            let before = start.map_or(0.0, |start| start[i]);
            let after = if dab.strength > 0.0 {
                now.max(before + height)
            } else {
                now.min(before + height)
            };
            if after == now {
                continue;
            }
            // Not on the other side of something thin.
            let facing = self
                .base(q)
                .map_or(1.0, |(_, slope)| slope.normalize_or(out).dot(out));
            let height = height * fade(((0.3 - facing) / 0.4).max(0.0));
            let after = if dab.strength > 0.0 {
                now.max(before + height)
            } else {
                now.min(before + height)
            };
            if after != now {
                new.get_or_insert_with(|| Box::new(*old))[i] = after;
            }
        }
        new
    }

    /// Limbs that are spared and close enough to a dab to matter somewhere on the page that
    /// starts at `corner`.
    fn spared_near(&self, dab: &Dab, corner: Vec3, voxel: f32) -> Sparing<'_> {
        let side = SIDE as f32 * voxel;
        let middle = corner + 0.5 * side;
        // Half the diagonal, and a little more.
        let around = 0.88 * side;
        let least = SPARED * dab.width;
        let near = self.spared.iter().filter_map(|spared| {
            let limb = &spared.limb;
            let reach = spared.reach.max(least);
            let (center, radius) = limb.bounding_sphere();
            if center.distance(dab.spot.at) >= radius + dab.width + reach {
                return None;
            }
            let away = limb.distance(middle).value;
            (away - limb.slope_bound() * around < reach).then_some((spared, middle, away))
        });
        Sparing {
            limbs: near.collect(),
            reach: least,
        }
    }

    /// The heads near a stroke whose mouths it does not fill, since it did not start in there. Without that, what swells a lip goes on over the gums, up to a torn edge where
    /// the clay ends.
    fn mouths_near(&self, dab: &Dab) -> Vec<&PosedHead> {
        let Some(body) = self.mold.body().filter(|_| !dab.brush.grabs()) else {
            return Vec::new();
        };
        let at = dab.spot.at;
        let is_near = |head: &&PosedHead| {
            let (center, radius) = head.bounding_sphere();
            head.mouth.is_some()
                && center.distance(at) < radius + dab.width
                && head.in_mouth(at) < 0.5
        };
        body.heads().iter().filter(is_near).collect()
    }

    /// What [`Brush::Smooth`] makes of a page. On the coarse grid it evens out how far the nodes
    /// are inside the surface, which is what `stands` has.
    /// How far a dab of [`Brush::Smooth`] would sink the body around what is under it. All that
    /// is round sinks when it is evened out, and a limb would get thinner with each stroke.
    /// Only the body counts, so that a lump of clay goes however wide it is. What counts of
    /// that are its flatter places, or a bulge of the body itself would stay too.
    fn sinks(
        &self,
        dab: &Dab,
        bricks: &[[i32; 3]],
        reach: i32,
        stands: &HashMap<[i32; 3], Stand>,
    ) -> f32 {
        /// So many places tell enough.
        const MOST: usize = 300;
        /// This share of them sinks more than what counts. With half of them a wide bulge
        /// hardly gets lower, and with most of them a limb gets thinner again.
        const FLATTER: f32 = 0.65;
        let voxel = self.voxel;
        let side = SIDE as i32;
        let mut found = Vec::new();
        for at in bricks {
            let corner = self.low + Vec3::from_array(at.map(|i| i as f32)) * SIDE as f32 * voxel;
            for (i, stands) in stands[at].all.iter().enumerate() {
                let node = [i % NODES, i / NODES % NODES, i / NODES / NODES];
                // The last ones are the first of the next page.
                if stands.abs() > voxel || node.contains(&SIDE) {
                    continue;
                }
                let q = corner + Vec3::from_array(node.map(|i| i as f32)) * voxel;
                let from = (q - dab.spot.at) / dab.width;
                let is_around = (0.4..1.0).contains(&from.length());
                if is_around && from.dot(dab.spot.out).abs() < 0.6 {
                    found.push([0, 1, 2].map(|axis| at[axis] * side + node[axis] as i32));
                }
            }
        }
        let body = |node: [i32; 3]| {
            let brick = node.map(|i| i.div_euclid(side));
            let [x, y, z] = node.map(|i| i.rem_euclid(side) as usize);
            stands[&brick].body[x + NODES * (y + NODES * z)]
        };
        let every = found.len().div_ceil(MOST).max(1);
        let sinks = found.iter().step_by(every).map(|node| {
            let near = (0..3).flat_map(|axis| {
                (-reach..=reach).map(move |step| {
                    let mut node = *node;
                    node[axis] += step;
                    node
                })
            });
            body(*node) - near.map(body).sum::<f32>() / (3 * (2 * reach + 1)) as f32
        });
        let mut sinks: Vec<_> = sinks.collect();
        if sinks.is_empty() {
            return 0.0;
        }
        let one = (FLATTER * (sinks.len() - 1) as f32) as usize;
        sinks.select_nth_unstable_by(one, f32::total_cmp).1.min(0.0)
    }

    /// How much of the way a dab goes to being even, at each node of a page.
    fn evens(&self, dab: &Dab, corner: Vec3, voxel: f32) -> Box<Page> {
        match &self.own {
            Some(own) if dab.evens => self.own_evens(own, dab, corner, voxel),
            _ => dab.evens(corner, voxel),
        }
    }

    fn smooth(
        &self,
        dab: &Dab,
        grid: usize,
        at: [i32; 3],
        old: &Page,
        evened: Option<(&Page, f32)>,
    ) -> Option<Box<Page>> {
        let voxel = self.step(grid);
        let corner = Vec3::from_array(at.map(|i| i as f32)) * SIDE as f32 * voxel + self.low;
        let mut spared = self.spared_near(dab, corner, voxel);
        let own;
        let (change, sinks) = match evened {
            Some(evened) => evened,
            None => {
                // What is on the finest grid is narrow, and gets even without looking any
                // further.
                let reach = ((dab.blur() / voxel).ceil() as i32).min(2 * FINER as i32);
                let mut change = self.evened(at, reach, grid, None);
                let both = change.iter_mut().zip(old);
                both.for_each(|(evened, old)| *evened -= old);
                own = change;
                (&*own, 0.0)
            }
        };
        let shares = self.evens(dab, corner, voxel);
        let mut new = Box::new(*old);
        for (i, value) in new.iter_mut().enumerate() {
            let mut share = shares[i];
            if share > 0.0 && !spared.is_empty() {
                let node = [i % NODES, i / NODES % NODES, i / NODES / NODES];
                let q = corner + Vec3::from_array(node.map(|i| i as f32)) * voxel;
                share *= spared.share(q);
            }
            *value += (change[i] - sinks) * share;
        }
        (*new != *old).then_some(new)
    }

    /// One page after a dab, or `None` if that changes nothing.
    fn shape(
        &self,
        dab: &Dab,
        grid: usize,
        corner: Vec3,
        old: &Page,
        base: Option<&Page>,
        folds: Option<&Page>,
    ) -> Option<Box<Page>> {
        let Spot { at, out, .. } = dab.spot;
        let along = dab.spot.ahead();
        let across = out.cross(along);
        let (width, strength) = (dab.width, dab.strength);
        let fine = grid > 0;
        let voxel = self.step(grid);
        let mut spared = self.spared_near(dab, corner, voxel);
        let mouths = self.mouths_near(dab);
        let ways = dab.flow.map(|flow| {
            // Nobody sees what is deep inside, or was. Twisted flesh can be steep.
            let far = if self.is_sketch { 1.5 } else { 2.5 };
            let middle = corner + 0.5 * SIDE as f32 * voxel;
            let is_near = [middle, flow.source(middle)].into_iter().any(|q| {
                let away = self.rough_base(q) - self.lookup(q, false);
                away.abs() < far * SIDE as f32 * voxel
            });
            flow.sources(corner, voxel, is_near, is_near && !self.is_sketch)
        });
        // What is on the other grids, for a whole page at once where that is possible.
        let brick = ((corner - self.low) / (SIDE as f32 * voxel)).round();
        let brick = brick.to_array().map(|x| x as i32);
        let is_plain = grid == 1
            && !dab.brush.grabs()
            && children(brick)
                .iter()
                .all(|at| self.page_at(*at, 2).is_none());
        let coarse = is_plain.then(|| self.coarse_height(brick, false));
        let others = |i: usize, q: Vec3| match &coarse {
            Some(coarse) => coarse[i],
            None => self.others(q, grid),
        };
        // What there was in all when the stroke began.
        let began = (is_plain && dab.spares).then(|| {
            let mut began = self.coarse_height(brick, true);
            let own = self.page_at(brick, grid);
            if let Some(own) = own.and_then(|page| self.values(page, true)) {
                began.iter_mut().zip(own).for_each(|(sum, own)| *sum += own);
            }
            began
        });
        let mut new: Option<Box<Page>> = None;
        for (i, &before) in old.iter().enumerate() {
            let node = [i % NODES, i / NODES % NODES, i / NODES / NODES];
            let q = corner + Vec3::from_array(node.map(|i| i as f32)) * voxel;
            let from = (q - at) / width;
            let away = from.length_squared();
            if away >= 1.0 && !dab.brush.grabs() {
                continue;
            }
            let up = from.dot(out);
            let after = match dab.brush {
                Brush::Clay => {
                    // Strips have an edge to either side, but thin out where they start and
                    // end, so that short ones run into each other.
                    let [side, ahead] = [across, along].map(|way| from.dot(way).abs());
                    let weight = 0.35
                        * fade(((side - 0.2) / 0.65).max(0.0))
                        * fade(((ahead - 0.3) / 0.6).max(0.0))
                        // Nothing further out than the width gets worked on.
                        * fade(((away.sqrt() - 0.7) / 0.3).max(0.0))
                        * fade(((up.abs() - 0.2) / 0.4).max(0.0));
                    if weight <= 0.0 {
                        continue;
                    }
                    let base = base.map_or_else(|| self.mold.distance(q), |base| base[i]);
                    let other = others(i, q);
                    let distance = base - before - other;
                    // Nothing for a pen that hardly touches.
                    let least = 0.05 * (10.0 * strength.abs()).min(1.0);
                    // The soft start takes a fifth of it away again.
                    let lift = 1.25 * strength.signum() * (least + 0.3 * strength.abs());
                    let plane = (up - lift * fade(ahead)) * width;
                    // How much is missing up to there. It starts softly, or the edge of what each
                    // dab lays down would show as a rib.
                    let missing = strength.signum() * (distance - plane);
                    if missing <= 0.0 {
                        continue;
                    }
                    let laid = missing * missing / (missing + 0.3 * lift.abs() * width);
                    before + strength.signum() * laid * weight
                }
                Brush::Crease => {
                    let side = from.dot(across);
                    let band = fade(side / LINE) * fade(((up.abs() - 0.2) / 0.4).max(0.0));
                    let weight = fade(away.sqrt()) * band / OVERLAP;
                    if weight <= 0.0 {
                        continue;
                    }
                    // Rounded at the bottom, by what the grid can hold without making beads of it.
                    let round = 3.0 * voxel / width;
                    let edge = (side * side + round * round).sqrt() - round;
                    let cut = 0.35 * width * strength * (-4.5 * edge).exp();
                    let draw = 0.4 * width * strength.abs() * side * weight;
                    let source = q + across * draw;
                    // Only the difference counts, so the grid's idea of the mold will do.
                    let drawn = self.rough_base(q) - self.rough_base(source);
                    // Not based on what was here, or rounding would grow into seams.
                    self.lookup(source, false) - others(i, q) + drawn - cut * weight
                }
                Brush::Pinch => {
                    let side = from.dot(across);
                    let weight = fade(away.sqrt()) * fade(((up.abs() - 0.2) / 0.4).max(0.0));
                    if weight <= 0.0 {
                        continue;
                    }
                    let draw = PINCH * width * strength * side * weight / OVERLAP;
                    let source = q + across * draw;
                    // Each grid brings what is on it, and one of them the body too.
                    let brought = self.sample(source, grid, false);
                    if grid == self.grid_for(width, 2.0 * BROAD) {
                        brought + self.rough_base(q) - self.rough_base(source)
                    } else {
                        brought
                    }
                }
                Brush::Edge => {
                    let [side, ahead] = [across, along].map(|way| from.dot(way));
                    let weight = 0.5
                        * fade(((side.abs() - 0.45) / 0.4).max(0.0))
                        * fade(ahead / 0.6)
                        * fade(((up.abs() - 0.45) / 0.4).max(0.0));
                    let base = base.map_or_else(|| self.mold.distance(q), |base| base[i]);
                    if weight <= 0.0 {
                        continue;
                    }
                    let distance = base - before - others(i, q);
                    let mut wanted = dab.keen(q, distance);
                    if strength > 0.0 && dab.spares {
                        // What bulges beside the edge is not to be planed off, only cut into a
                        // bit, and every dab has to agree on how far.
                        let height = began.as_ref().map(|began| began[i]);
                        let start = base - height.unwrap_or_else(|| self.lookup(q, true));
                        let most = SHAVED * width;
                        let cut = (wanted - start).max(0.0) / most;
                        wanted = wanted.min(start + most * cut.tanh());
                    }
                    // Where both are far out or deep inside nothing has to change.
                    let far = distance.min(wanted).max(-distance.max(wanted));
                    let near = fade(((4.0 * far / self.keen_reach(width) - 1.0) / 3.0).max(0.0));
                    before + (distance - wanted) * weight * near
                }
                Brush::Flat => {
                    // What towers over the place is beside it, and is not to be dug into.
                    let off = match up > 0.0 && strength > 0.0 {
                        true => (up - 0.2) / 0.3,
                        false => (up.abs() - 0.45) / 0.4,
                    };
                    let weight = 0.4 * strength.abs() * fade(away.sqrt()) * fade(off.max(0.0));
                    if weight <= 0.0 {
                        continue;
                    }
                    let base = base.map_or_else(|| self.mold.distance(q), |base| base[i]);
                    let distance = base - before - others(i, q);
                    let wanted = dab.level(q, distance);
                    // Where both are far out or deep inside nothing has to change.
                    let far = distance.min(wanted).max(-distance.max(wanted));
                    let near = fade(((far / width - 0.05) / (KEEN - 0.05)).max(0.0));
                    before + (distance - wanted) * weight * near
                }
                Brush::Scar => {
                    let depth = fade(((up.abs() - 0.2) / 0.4).max(0.0));
                    let weight = fade(away.sqrt()) * depth * strength.abs() / OVERLAP;
                    if weight <= 0.0 {
                        continue;
                    }
                    let run = dab.run + from.dot(along);
                    let is_fresh = strength < 0.0;
                    let height = wound(from.dot(across), run, dab.gape, is_fresh);
                    before + height * width * weight
                }
                Brush::Folds => {
                    let (Some(folds), Some(base)) = (folds, base) else {
                        continue;
                    };
                    // All the way around a thin limb, as far as the brush gets.
                    let depth = fade(((base[i] / width).abs() / 0.45 - 0.4).max(0.0));
                    before + folds[i] * fade(away.sqrt()) * depth * strength / OVERLAP
                }
                Brush::Bone => {
                    let (Some(shown), Some(base)) = (&self.shown, base) else {
                        continue;
                    };
                    let depth = fade(((base[i] / width).abs() / 0.45 - 0.4).max(0.0));
                    before + shown.height(q) * fade(away.sqrt()) * depth * strength / OVERLAP
                }
                Brush::Inflate => {
                    // The other side of a thin limb is not swollen too.
                    let depth = fade(((-up - 0.2) / 0.4).max(0.0));
                    let weight = fade(away.sqrt()) * depth / OVERLAP;
                    let mut change = SWELL * width * strength;
                    if dab.steep > PILED {
                        // What is measured from the skin far below grows steeper with each
                        // layer, and would let the next one rise less. So it is brought back
                        // to a distance from the clay, which leaves the surface where it is.
                        let base = base.map_or_else(|| self.mold.distance(q), |base| base[i]);
                        let distance = base - before - others(i, q);
                        change += distance * (1.0 - 1.0 / dab.steep);
                    }
                    before + change * weight
                }
                // See `smooth`.
                Brush::Smooth => before,
                // See `paint`.
                Brush::Paint
                | Brush::Hair
                | Brush::Feathers
                | Brush::Trim
                | Brush::Vein
                | Brush::Own => before,
                Brush::Move | Brush::Tug | Brush::Twist | Brush::Swell => {
                    // Back through all steps at once. Taking the clay from where each step
                    // left it would blur it every time.
                    let source = ways
                        .as_ref()
                        .map_or_else(|| dab.source(q), |ways| q + ways[i]);
                    if source == q {
                        continue;
                    }
                    if self.is_own(dab, grid) {
                        // Only near the surface, or there would be far too many pages.
                        let (change, near) = self.dragged(dab, q, source, 0.0);
                        let brought = self.sample(source, grid, false);
                        before + (brought + change - before) * near
                    } else if fine || dab.flow.is_some() && self.grid_for(width, BROAD) > 0 {
                        self.sample(source, grid, false)
                    } else {
                        let base = base.map_or(0.0, |base| base[i]);
                        let brought = self.sample(source, grid, false);
                        let mut under = self.rough_base(source);
                        // What is known already goes in straight lines, and the skin that it
                        // meets would show where that begins.
                        if !self.is_sketch && (under - brought).abs() < 3.0 * voxel {
                            under = self.mold.distance(source);
                        }
                        base - under + brought
                    }
                }
            };
            let after = if spared.is_empty() || after == before {
                after
            } else {
                before + (after - before) * spared.share(q)
            };
            let after = if mouths.is_empty() || after <= before {
                after
            } else {
                let inside = mouths.iter().map(|head| head.within_lips(q));
                before + (after - before) * (1.0 - inside.fold(0.0, f32::max))
            };
            if after != before {
                new.get_or_insert_with(|| Box::new(*old))[i] = after;
            }
        }
        new
    }

    fn commit(&mut self, outcome: Outcome) {
        let bounds = spread(&outcome.pages, |(_, page)| Bounds::of(page));
        for ((at, new), bounds) in outcome.pages.into_iter().zip(bounds) {
            if self.is_stopping {
                self.dug.insert((outcome.grid, at));
            }
            let cell = Self::cell_of(at, outcome.grid);
            self.patch.marks.changed.insert(cell);
            self.patch.marks.seen.insert(cell);
            let page = self.page_at(at, outcome.grid);
            let page = page.unwrap_or_else(|| {
                // Bricks get their pages only now, because most that a brush reaches stay
                // empty.
                let page = self.new_page(Arc::new(EMPTY), outcome.grid);
                self.patch.new.push((page, at));
                if let Some(place) = self.page_mut(at, outcome.grid) {
                    *place = page;
                }
                page
            });
            if self.births[page as usize - 1] <= self.patch.since {
                let old = &self.pages[page as usize - 1];
                let before = &mut self.patch.before;
                before.entry(page).or_insert_with(|| old.clone());
            }
            self.write_bounded(page, new.into(), bounds);
            self.count(page as usize - 1);
        }
    }

    fn write(&mut self, page: u32, values: Arc<Page>) {
        let bounds = Bounds::of(&values);
        self.write_bounded(page, values, bounds);
    }

    fn write_bounded(&mut self, page: u32, values: Arc<Page>, bounds: Bounds) {
        let i = page as usize - 1;
        self.highs[i] = bounds.high;
        self.lows[i] = bounds.low;
        self.slopes[i] = bounds.steepest / self.step(self.grids[i].into());
        self.stamps[i] = self.clock;
        self.pages[i] = values;
    }

    /// Goes by all pages for how high and how steep the clay is at most.
    fn measure(&mut self) {
        self.tops = [[0.0; 3]; 3];
        for i in 0..self.pages.len() {
            self.count(i);
        }
        self.add_up();
    }

    fn count(&mut self, i: usize) {
        let [high, low, slope] = &mut self.tops[usize::from(self.grids[i])];
        *high = high.max(self.highs[i]);
        *low = low.min(self.lows[i]);
        *slope = slope.max(self.slopes[i]);
    }

    fn add_up(&mut self) {
        let tops = self.tops;
        [self.high, self.deepest, self.slope] =
            [0, 1, 2].map(|i| tops.iter().map(|top| top[i]).sum());
    }

    /// Makes the grid bigger where a dab gets close to where it ends.
    fn make_room(&mut self, dab: &Dab) {
        let brick = self.voxel * SIDE as f32;
        let from = (dab.spot.at - self.low) / brick;
        let to = from + dab.pull * dab.steps as f32 / brick;
        // Some of what is next to it gets a cell too.
        let reach = dab.width / brick + 3.0;
        let low = (from.min(to) - reach).floor().as_ivec3().to_array();
        let high = (from.max(to) + reach).floor().as_ivec3().to_array();
        self.make_room_for(low, high);
    }

    /// Makes the grid bigger if these coarse bricks are not in it.
    fn make_room_for(&mut self, low: [i32; 3], high: [i32; 3]) {
        let last = [0, 1, 2].map(|i| self.first[i] + self.size[i] as i32 - 1);
        if (0..3).all(|i| low[i] >= self.first[i] && high[i] <= last[i]) {
            return;
        }
        // Enough that it does not happen at every dab.
        let more = |i: usize| self.size[i] as i32 / 5;
        let first = [0, 1, 2].map(|i| match low[i] < self.first[i] {
            true => low[i] - more(i),
            false => self.first[i],
        });
        let size = [0, 1, 2].map(|i| {
            let last = if high[i] > last[i] {
                high[i] + more(i)
            } else {
                last[i]
            };
            (last - first[i] + 1) as usize
        });
        if size.iter().product::<usize>() > MOST_BRICKS {
            return;
        }
        self.lay_out(first, size);
    }

    /// Makes the grid this big, which has to be enough for all that is there.
    fn lay_out(&mut self, first: [i32; 3], size: [usize; 3]) {
        let bricks: Vec<_> = (0..self.index.len())
            .map(|slot| self.brick_of(slot))
            .collect();
        let old = std::mem::replace(&mut self.index, vec![0; size.iter().product()]);
        (self.first, self.size) = (first, size);
        for (at, cell) in bricks.into_iter().zip(old).filter(|(_, cell)| *cell > 0) {
            if let Some(slot) = self.slot(at) {
                self.index[slot] = cell;
            }
        }
        self.laid = self.clock;
    }

    /// The bricks of a grid that a dab reaches.
    fn reached(&self, dab: &Dab, grid: usize) -> Vec<[i32; 3]> {
        let (low, high, is_reached) = self.reach_of(dab, grid);
        let mut bricks = Vec::new();
        for z in low[2]..=high[2] {
            for y in low[1]..=high[1] {
                bricks.extend((low[0]..=high[0]).map(|x| [x, y, z]).filter(&is_reached));
            }
        }
        bricks
    }

    /// The same on the grid that is one finer than the coarse one, but only those in coarse
    /// bricks that are wanted.
    fn reached_within(
        &self,
        dab: &Dab,
        is_wanted: impl Fn(&[i32; 3]) -> bool + Sync,
    ) -> Vec<[i32; 3]> {
        let (low, high, is_reached) = self.reach_of(dab, 1);
        let [low, high] = [low, high].map(|at| at.map(|i| i.div_euclid(FINER as i32)));
        let mut bricks = Vec::new();
        for z in low[2]..=high[2] {
            for y in low[1]..=high[1] {
                bricks.extend((low[0]..=high[0]).map(|x| [x, y, z]));
            }
        }
        let bricks = spread(&bricks, |at| {
            let mut within = if is_wanted(at) {
                children(*at)
            } else {
                Vec::new()
            };
            within.retain(&is_reached);
            within
        });
        bricks.into_iter().flatten().collect()
    }

    /// The first and the last brick that a dab may reach, and whether it does reach one.
    fn reach_of(
        &self,
        dab: &Dab,
        grid: usize,
    ) -> ([i32; 3], [i32; 3], impl Fn(&[i32; 3]) -> bool + Sync) {
        let brick = self.step(grid) * SIDE as f32;
        let Spot { at, out, .. } = dab.spot;
        let from = (at - self.low) / brick;
        let reach = dab.width / brick;
        let finer = (FINER as i32).pow(grid as u32);
        let first = self.first.map(|n| n * finer);
        let last = [0, 1, 2].map(|i| first[i] + self.size[i] as i32 * finer - 1);
        // Where the last step is.
        let last_step = from + dab.pull * (dab.steps - 1) as f32 / brick;
        let low = from.min(last_step) - reach;
        let high = from.max(last_step) + reach;
        let [low, high] = [low, high].map(|at| at.to_array().map(|x| x.floor() as i32));
        // Only moving reaches further out or in than this.
        let thick = dab.thick * reach + 0.87;
        let is_flat =
            !matches!(dab.brush, Brush::Edge | Brush::Inflate | Brush::Paint) && !dab.brush.grabs();
        let is_line = dab.brush == Brush::Crease;
        let is_edge = dab.brush == Brush::Edge;
        let ahead = dab.spot.ahead();
        let across = out.cross(ahead);
        let low = [0, 1, 2].map(|i| low[i].max(first[i]));
        let high = [0, 1, 2].map(|i| high[i].min(last[i]));
        let (steps, pull) = (dab.steps, dab.pull);
        let is_reached = move |at: &[i32; 3]| {
            let corner = Vec3::from_array(at.map(|i| i as f32));
            let is_near = (0..steps).any(|step| {
                let from = from + pull * step as f32 / brick;
                from.clamp(corner, corner + 1.0).distance(from) < reach
            });
            let middle = corner + 0.5 - from;
            let is_off = is_flat && middle.dot(out).abs() > thick
                || is_edge && middle.dot(ahead).abs() > 0.6 * reach + 0.87
                || is_line && middle.dot(across).abs() > LINE * reach + 0.87;
            !is_off && is_near
        };
        (low, high, is_reached)
    }

    /// Finds out where the mold is in some bricks. What is around them can wait for
    /// [`fill_in`](Self::fill_in).
    fn reserve(&mut self, bricks: &[[i32; 3]], grid: usize, width: f32) {
        // A flexed muscle carries the skin this far off.
        let margin = (0.5 * width / (self.voxel * SIDE as f32)).ceil().min(2.0) as i32;
        let cells = bricks.iter().map(|brick| Self::cell_of(*brick, grid));
        let is_new = |cell: &[i32; 3]| self.cell_at(*cell).is_none_or(|cell| cell.margin < margin);
        let cells: BTreeSet<_> = cells.filter(is_new).collect();
        let cells: Vec<_> = cells.into_iter().collect();
        self.measure_mold(&cells);
        for at in cells {
            let Some(slot) = self.slot(at) else {
                continue;
            };
            let cell = self.index[slot] as usize - 1;
            self.cells[cell].margin = margin;
            self.owed.push((at, margin));
        }
    }

    /// The coarse brick that a brick of one of the grids is in.
    fn cell_of(brick: [i32; 3], grid: usize) -> [i32; 3] {
        (0..grid).fold(brick, |at, _| parent(at).0)
    }

    /// Gets exact cells for those coarse bricks that have none.
    fn measure_mold(&mut self, bricks: &[[i32; 3]]) {
        let bricks = self.unknown(bricks.iter().copied(), true);
        let known = self.survey(bricks, true).run();
        self.learn(&known);
    }

    /// Those coarse bricks that have no cell, or only a rough one if it has to be exact.
    fn unknown(&self, bricks: impl Iterator<Item = [i32; 3]>, exact: bool) -> Vec<[i32; 3]> {
        let is_known = |cell: &Cell| cell.is_exact || !exact;
        let bricks = bricks.filter(|at| self.slot(*at).is_some());
        bricks
            .filter(|at| !self.cell_at(*at).is_some_and(is_known))
            .collect()
    }

    fn survey(&self, bricks: Vec<[i32; 3]>, is_exact: bool) -> Survey {
        Survey {
            mold: self.mold.clone(),
            low: self.low,
            voxel: self.voxel,
            bricks,
            is_exact,
            fine: Vec::new(),
            known: self.known.clone(),
        }
    }

    /// What to find out before a brush that reaches this far gets to `at`, on the mold, or for
    /// one that `evens` out what is there. After that comes what is by the skin further around.
    /// It makes no difference to the clay, but the brush does not have to wait for it.
    pub fn survey_ahead(&self, at: Vec3, reach: f32, evens: bool) -> Option<Survey> {
        let near = self.survey_near(at, reach, evens, [SURVEY, FINE_SURVEY]);
        near.or_else(|| self.survey_wide(at, reach))
    }

    /// What to find out before a point of a stroke gets into the clay without waiting.
    pub fn survey_for(&self, scar: &Scar, point: usize) -> Option<Survey> {
        let (brush, _) = scar.brush().filter(|(brush, _)| !brush.grabs())?;
        let at = self.mold.place(scar.points().get(point)?)?;
        // All at once, because somebody waits for it.
        let width = scar.width_for(scar.press(point));
        let evens = scar.recipe().map_or(brush.evens(), |own| own.is_exact());
        self.survey_near(at, width, evens, [usize::MAX; 2])
    }

    /// At `most` so many coarse bricks and fine ones.
    fn survey_near(&self, at: Vec3, reach: f32, evens: bool, most: [usize; 2]) -> Option<Survey> {
        // Evening out looks at the bricks next to those that it reaches too, on both grids.
        let [coarse, fine] = [self.voxel, self.step(1)].map(|voxel| voxel * SIDE as f32);
        let next = if evens { coarse } else { 0.0 };
        let mut near = self.around(at, reach + next);
        near.retain(|at| !self.is_measured(*at));
        near.truncate(most[0]);
        if !near.is_empty() {
            return Some(self.survey(near, true));
        }
        if evens {
            let fine = self.uneven(at, reach + 1.9 * fine, most[1]);
            if !fine.is_empty() {
                let mut survey = self.survey(Vec::new(), true);
                survey.fine = fine;
                return Some(survey);
            }
        }
        None
    }

    fn survey_wide(&self, at: Vec3, reach: f32) -> Option<Survey> {
        // What has skin close by goes on in the bricks next to it.
        let size = self.voxel * SIDE as f32;
        let deep = reach.min(3.0 * size);
        let is_by_skin = |at: [i32; 3]| {
            let cell = self.cell_at(at).filter(|cell| cell.is_exact);
            cell.is_some_and(|cell| {
                self.pages[cell.base as usize - 1][PAGE / 2].abs() < deep.max(size)
            })
        };
        let mut wide = self.around(at, WIDE * reach);
        wide.retain(|at| {
            let mut next = (0..6).map(|k| {
                let mut at = *at;
                at[k / 2] += if k % 2 == 0 { 1 } else { -1 };
                at
            });
            !self.is_measured(*at) && next.any(is_by_skin)
        });
        wide.truncate(SURVEY);
        (!wide.is_empty()).then(|| self.survey(wide, true))
    }

    /// The coarse bricks within reach of a place on the mold, nearest first.
    fn around(&self, at: Vec3, reach: f32) -> Vec<[i32; 3]> {
        let brick = self.voxel * SIDE as f32;
        let from = (at - self.low) / brick;
        let reach = reach / brick;
        let [low, high] = [from - reach, from + reach].map(|at| at.floor().as_ivec3());
        let mut near = Vec::new();
        for z in low.z..=high.z {
            for y in low.y..=high.y {
                for x in low.x..=high.x {
                    let corner = Vec3::new(x as f32, y as f32, z as f32);
                    let away = from.clamp(corner, corner + 1.0).distance(from);
                    if away < reach && self.slot([x, y, z]).is_some() {
                        near.push((away, [x, y, z]));
                    }
                }
            }
        }
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        near.into_iter().map(|(_, at)| at).collect()
    }

    fn is_measured(&self, at: [i32; 3]) -> bool {
        self.cell_at(at).is_some_and(|cell| cell.is_exact)
    }

    /// The nearest fine bricks by the skin that nobody [measured](Self::true_base) yet.
    fn uneven(&self, at: Vec3, reach: f32, most: usize) -> Vec<([i32; 3], Box<Page>)> {
        let brick = self.step(1) * SIDE as f32;
        let middle = |at: [i32; 3]| self.low + Vec3::from_array(at.map(|i| i as f32 + 0.5)) * brick;
        let near = self.around(at, reach);
        // All of them are measured by now, whether or not a stroke has been there.
        let stands = |q: Vec3| {
            let base = self.base(q).map(|(value, _)| value);
            base.unwrap_or_else(|| self.mold.distance(q)) - self.lookup(q, false)
        };
        let size = self.voxel * SIDE as f32;
        let near = near.into_iter().filter(|at| {
            let middle = self.low + Vec3::from_array(at.map(|i| i as f32 + 0.5)) * size;
            stands(middle).abs() < brick + 2.0 * 0.87 * size
        });
        let mut fine: Vec<_> = near.flat_map(children).collect();
        fine.retain(|to| middle(*to).distance(at) < reach);
        {
            let known = self.known.lock();
            fine.retain(|at| !known.contains_key(at));
        }
        fine.retain(|to| {
            let away = stands(middle(*to)).abs();
            away < 1.15 * brick
        });
        fine.sort_by(|a, b| {
            let [a, b] = [a, b].map(|to| middle(*to).distance_squared(at));
            a.total_cmp(&b)
        });
        fine.truncate(most);
        spread(&fine, |at| (*at, self.even_base(*at, 1)))
    }

    /// What to find out, roughly, about the mold around what was sculpted. That only matters
    /// when the body moves, and a little even then, so it can wait until after a stroke.
    pub fn survey_around(&mut self) -> Option<Survey> {
        let mut bricks = BTreeSet::new();
        while let Some((cell, margin)) = self.owed.last().copied() {
            let side = 2 * margin + 1;
            let around = (0..side.pow(3)).map(|i| {
                let offset = [i % side, i / side % side, i / side / side];
                [0, 1, 2].map(|axis| cell[axis] + offset[axis] - margin)
            });
            bricks.extend(self.unknown(around, false));
            if bricks.len() > SURVEY {
                break;
            }
            self.owed.pop();
        }
        (!bricks.is_empty()).then(|| self.survey(bricks.into_iter().collect(), false))
    }

    /// Takes in what was found out. Returns false if that was about another body.
    pub fn learn(&mut self, known: &Surveyed) -> bool {
        let Surveyed { survey, pages } = known;
        if !Arc::ptr_eq(&survey.mold, &self.mold) || survey.voxel != self.voxel {
            return false;
        }
        for (at, page) in survey.bricks.iter().zip(pages) {
            let Some(slot) = self.slot(*at) else {
                continue;
            };
            let known = (self.index[slot] as usize).checked_sub(1);
            let base = if let Some(known) = known {
                if !survey.is_exact || self.cells[known].is_exact {
                    continue;
                }
                self.clock += 1;
                self.cells[known].is_exact = true;
                let base = self.cells[known].base;
                self.write(base, page.clone());
                base
            } else {
                let base = self.new_page(page.clone(), 0);
                self.cells.push(Cell {
                    base,
                    height: 0,
                    fine: [0; CHILDREN],
                    finest: 0,
                    margin: -1,
                    is_exact: survey.is_exact,
                });
                self.index[slot] = self.cells.len() as u32;
                base
            };
            // The mold is no clay.
            let i = base as usize - 1;
            (self.highs[i], self.lows[i], self.slopes[i]) = (0.0, 0.0, 0.0);
        }
        true
    }

    /// Finds out all that there is to find out [around](Self::survey_around) what was
    /// sculpted. Returns false if `stop` says so before that is done.
    pub fn fill_in(&mut self, stop: &dyn Fn() -> bool) -> bool {
        while let Some(survey) = self.survey_around() {
            if stop() {
                return false;
            }
            self.learn(&survey.run());
        }
        true
    }

    /// Whether there is nothing left to [fill in](Self::fill_in).
    pub fn is_filled_in(&self) -> bool {
        self.owed.is_empty()
    }

    /// Where the number of a brick's page is kept, if there is a cell for it.
    fn page_mut(&mut self, at: [i32; 3], grid: usize) -> Option<&mut u32> {
        let (above, child) = if grid > 0 { parent(at) } else { (at, 0) };
        let (cell, middle) = if grid > 1 { parent(above) } else { (above, 0) };
        let slot = self.slot(cell)?;
        let cell = self.index[slot].checked_sub(1)?;
        let cell = &mut self.cells[cell as usize];
        match grid {
            0 => return Some(&mut cell.height),
            1 => return Some(&mut cell.fine[child]),
            _ => {}
        }
        if cell.finest == 0 {
            self.tables.push([0; CHILDREN]);
            cell.finest = self.tables.len() as u32;
        }
        let first = cell.finest as usize - 1;
        if self.tables[first][middle] == 0 {
            self.tables.push([0; CHILDREN]);
            self.tables[first][middle] = self.tables.len() as u32;
        }
        let second = self.tables[first][middle] as usize - 1;
        Some(&mut self.tables[second][child])
    }

    /// The mold's distance on a brick of a finer grid, from the coarse one. The nodes next to it
    /// count as well, so that the facets of the coarse grid do not show.
    fn even_base(&self, at: [i32; 3], grid: usize) -> Box<Page> {
        // It spans at most two coarse voxels. This is one more on each side.
        const NEAR: usize = SIDE / FINER + 3;
        let ratio = FINER.pow(grid as u32) as i32;
        let start = at.map(|i| i * SIDE as i32);
        let first = start.map(|i| i.div_euclid(ratio) - 1);
        let near: Vec<f32> = (0..NEAR * NEAR * NEAR)
            .map(|i| {
                let offset = [i % NEAR, i / NEAR % NEAR, i / NEAR / NEAR];
                let at = [0, 1, 2].map(|axis| first[axis] + offset[axis] as i32);
                self.base_node(at)
            })
            .collect();
        let shares = start.map(|start| {
            std::array::from_fn::<[f32; NEAR], NODES, _>(|i| {
                let x = 1.0 + (start.rem_euclid(ratio) + i as i32) as f32 / ratio as f32;
                std::array::from_fn(|k| {
                    let others = (0..NEAR).filter(|other| *other != k);
                    others
                        .map(|other| (x - other as f32) / (k as f32 - other as f32))
                        .product()
                })
            })
        });
        finer(near, &[&shares[0], &shares[1], &shares[2]])
    }

    /// The mold's distance at the nodes of a brick of the fine grid, with everything that the
    /// coarse one is too coarse for.
    fn true_base(&self, at: [i32; 3]) -> Arc<Page> {
        let known = self.known.get(at);
        known.unwrap_or_else(|| {
            let page = self.even_base(at, 1);
            let page = true_page(&self.mold, self.low, self.step(1), at, page);
            self.known.add(at, page.into())
        })
    }

    fn base_node(&self, at: [i32; 3]) -> f32 {
        let side = SIDE as i32;
        let cell = self.cell_at(at.map(|i| i.div_euclid(side)));
        let Some(cell) = cell.filter(|cell| cell.is_exact) else {
            return self.measured_at(at);
        };
        let [x, y, z] = at.map(|i| i.rem_euclid(side) as usize);
        self.pages[cell.base as usize - 1][x + NODES * (y + NODES * z)]
    }

    fn measured_at(&self, at: [i32; 3]) -> f32 {
        node_distance(&self.mold, self.low, self.voxel, at)
    }

    fn new_page(&mut self, values: Arc<Page>, grid: usize) -> u32 {
        self.laid = self.clock;
        if let Some(page) = self.free.pop() {
            let i = page as usize - 1;
            self.grids[i] = grid as u8;
            self.births[i] = self.clock;
            self.write(page, values);
            return page;
        }
        self.pages.push(values);
        self.highs.push(0.0);
        self.lows.push(0.0);
        self.slopes.push(0.0);
        self.grids.push(grid as u8);
        self.stamps.push(self.clock);
        self.births.push(self.clock);
        self.pages.len() as u32
    }

    /// Size of a voxel of one of the grids.
    fn step(&self, grid: usize) -> f32 {
        self.voxel / FINER.pow(grid as u32) as f32
    }

    fn slot(&self, at: [i32; 3]) -> Option<usize> {
        let [x, y, z] =
            [0, 1, 2].map(|i| usize::try_from(at[i] - self.first[i]).unwrap_or(usize::MAX));
        let [w, h, d] = self.size;
        (x < w && y < h && z < d).then(|| x + w * (y + h * z))
    }

    /// The coarse brick that a slot is for.
    fn brick_of(&self, slot: usize) -> [i32; 3] {
        let [x, y, _] = self.size;
        let at = [slot % x, slot / x % y, slot / x / y];
        [0, 1, 2].map(|i| self.first[i] + at[i] as i32)
    }

    fn cell_at(&self, at: [i32; 3]) -> Option<&Cell> {
        let cell = self.index[self.slot(at)?] as usize;
        self.cells.get(cell.checked_sub(1)?)
    }

    fn page_at(&self, at: [i32; 3], grid: usize) -> Option<u32> {
        let page = match grid {
            0 => self.cell_at(at)?.height,
            1 => {
                let (cell, child) = parent(at);
                self.cell_at(cell)?.fine[child]
            }
            _ => {
                let (above, child) = parent(at);
                let (cell, middle) = parent(above);
                let first = self.table(self.cell_at(cell)?.finest)?;
                self.table(first[middle])?[child]
            }
        };
        (page > 0).then_some(page)
    }

    /// Those of some bricks that have clay in them, or within `reach` of them.
    fn near_clay(&self, bricks: Vec<[i32; 3]>, reach: f32, grid: usize) -> Vec<[i32; 3]> {
        let Some(first) = bricks.first() else {
            return bricks;
        };
        let bound = |pick: fn(i32, i32) -> i32| {
            bricks.iter().fold(*first, |bound, at| {
                [0, 1, 2].map(|axis| pick(bound[axis], at[axis]))
            })
        };
        let steps = reach / (self.step(grid) * SIDE as f32);
        // How far to look in each direction.
        let [back, ahead] = [steps.ceil() as usize, steps as usize + 1];
        let low = bound(i32::min).map(|i| i - back as i32);
        let high = bound(i32::max).map(|i| i + ahead as i32);
        let size = [0, 1, 2].map(|axis| (high[axis] - low[axis] + 1) as usize);
        let strides = [1, size[0], size[0] * size[1]];
        let count = strides[2] * size[2];
        let has_clay = |i: usize| {
            let at = [0, 1, 2].map(|axis| low[axis] + (i / strides[axis] % size[axis]) as i32);
            let page = self.page_at(at, grid);
            page.is_some_and(|page| self.holds_any(page))
        };
        let mut near: Vec<bool> = (0..count).map(has_clay).collect();
        if !near.contains(&true) {
            return Vec::new();
        }
        // Spread one direction after the other.
        for axis in 0..3 {
            let mut spread = vec![false; count];
            for i in (0..count).filter(|i| near[*i]) {
                let k = i / strides[axis] % size[axis];
                for to in k.saturating_sub(ahead)..=(k + back).min(size[axis] - 1) {
                    spread[i + to * strides[axis] - k * strides[axis]] = true;
                }
            }
            near = spread;
        }
        let is_near = |at: &[i32; 3]| {
            let i = [0, 1, 2].map(|axis| (at[axis] - low[axis]) as usize * strides[axis]);
            near[i.iter().sum::<usize>()]
        };
        bricks.into_iter().filter(is_near).collect()
    }

    /// The clay at a place on the mold, on one of the grids. `before` is as it was when
    /// the stroke began.
    fn sample(&self, q: Vec3, grid: usize, before: bool) -> f32 {
        let from = (q - self.low) / (self.step(grid) * SIDE as f32);
        let at = from.floor();
        let Some(page) = self.page_at(at.to_array().map(|x| x as i32), grid) else {
            return 0.0;
        };
        self.values(page, before).map_or(0.0, |values| {
            interpolate(values, (from - at) * SIDE as f32).0
        })
    }

    /// What is in a page, or was `before`. None if it was not there yet.
    fn values(&self, page: u32, before: bool) -> Option<&Page> {
        let now: &Page = &self.pages[page as usize - 1];
        if !before {
            return Some(now);
        }
        let is_new = self.births[page as usize - 1] > self.patch.since;
        (!is_new).then(|| self.patch.before.get(&page).map_or(now, |old| &**old))
    }

    fn lookup(&self, q: Vec3, before: bool) -> f32 {
        let coarse = self.sample(q, 0, before) + self.sample(q, 1, before);
        if self.tables.is_empty() {
            return coarse;
        }
        coarse + self.sample(q, 2, before)
    }

    /// The clay at a place on all grids but one.
    fn others(&self, q: Vec3, grid: usize) -> f32 {
        let others = (0..3).filter(|other| *other != grid);
        others.map(|other| self.sample(q, other, false)).sum()
    }

    /// The mold's distance at a place and how it changes, if there is clay around there.
    pub(crate) fn base(&self, q: Vec3) -> Option<(f32, Vec3)> {
        self.base_as(q, |x| x)
    }

    fn base_as(&self, q: Vec3, read: impl Fn(f32) -> f32) -> Option<(f32, Vec3)> {
        let from = (q - self.low) / (self.voxel * SIDE as f32);
        let at = from.floor();
        let cell = self.cell_at(at.to_array().map(|x| x as i32))?;
        let page = &self.pages[cell.base as usize - 1];
        let (value, slope) = interpolate_as(page, (from - at) * SIDE as f32, read);
        Some((value, slope / self.voxel))
    }

    /// The same as if it had been measured there exactly, whether or not it was.
    fn exact_base_as(&self, q: Vec3, read: impl Fn(f32) -> f32) -> Option<(f32, Vec3)> {
        let from = (q - self.low) / (self.voxel * SIDE as f32);
        let brick = from.floor().to_array().map(|x| x as i32);
        if self.is_measured(brick) {
            return self.base_as(q, read);
        }
        self.slot(brick)?;
        // Only the corners of one voxel count.
        let within = (from - from.floor()) * SIDE as f32;
        let low = within.to_array().map(|x| (x as usize).min(SIDE - 1));
        let mut page = EMPTY;
        for i in 0..8 {
            let node = [0, 1, 2].map(|axis| low[axis] + (i >> axis & 1));
            let at = [0, 1, 2].map(|axis| brick[axis] * SIDE as i32 + node[axis] as i32);
            page[node[0] + NODES * (node[1] + NODES * node[2])] = self.measured_at(at);
        }
        let (value, slope) = interpolate_as(&page, within, read);
        Some((value, slope / self.voxel))
    }

    fn rough_base(&self, q: Vec3) -> f32 {
        // What a stroke does must not depend on what happens to be known already.
        let at = ((q - self.low) / (self.voxel * SIDE as f32)).floor();
        let cell = self.cell_at(at.to_array().map(|x| x as i32));
        let base = cell.filter(|cell| cell.margin >= 0).and(self.base(q));
        base.map_or_else(|| self.mold.distance(q), |(value, _)| value)
    }

    /// What a point on or near the mold goes along with.
    pub fn bind(&self, q: Vec3) -> Vec<Anchor> {
        match &*self.mold {
            Mold::Body(body) => scar::bind(body, q),
            Mold::Plate(plate) => vec![scar::bind_to_plate(plate, q)],
        }
    }

    /// How much it stands out at a place on the mold that is `bare` away from the surface
    /// under it. `is_before` tells what it was before the stroke in hand.
    pub(crate) fn height(&self, q: Vec3, bare: f32, is_before: bool) -> f32 {
        if bare >= self.reach() {
            return 0.0;
        }
        self.lookup(q, is_before)
    }

    /// A page as it was before the stroke in hand, or `None` if it was not there.
    fn start_of(&self, at: [i32; 3], grid: usize) -> Option<&Page> {
        let page = self.page_at(at, grid)?;
        if self.births[page as usize - 1] > self.patch.since {
            return None;
        }
        let before = self.patch.before.get(&page);
        Some(before.unwrap_or(&self.pages[page as usize - 1]))
    }

    /// How much paint is on the mold at the place nearest to `q`, from 0 to 1.
    pub(crate) fn paint_at(&self, q: Vec3) -> f32 {
        if self.is_bare() {
            return 0.0;
        }
        let mut q = q;
        for _ in 0..4 {
            let (value, slope) = match self.base(q) {
                Some(base) => base,
                None => {
                    let value = self.mold.distance(q);
                    // There is no paint this near without a brick.
                    if value.abs() < self.voxel {
                        return 0.0;
                    }
                    let h = 0.5 * self.voxel;
                    let along =
                        |e: Vec3| self.mold.distance(q + e * h) - self.mold.distance(q - e * h);
                    let slope = Vec3::new(along(Vec3::X), along(Vec3::Y), along(Vec3::Z));
                    (value, slope / (2.0 * h))
                }
            };
            q -= slope * (value / slope.length_squared().max(0.25));
            if value.abs() < 0.05 * self.voxel {
                break;
            }
        }
        self.lookup(q, false).clamp(0.0, 1.0)
    }

    /// How far from the surface under it the clay can still matter. Rounded up, see
    /// [`quantized`].
    pub fn reach(&self) -> f32 {
        quantized(self.high + self.voxel)
    }

    /// The most that the clay stands out anywhere.
    pub fn high(&self) -> f32 {
        self.high
    }

    /// The most that has been dug away anywhere.
    pub fn depth(&self) -> f32 {
        -self.deepest
    }

    /// The most that it changes per unit travelled.
    pub fn slope(&self) -> f32 {
        self.slope
    }

    /// Side of a voxel of the coarse grid.
    pub fn voxel(&self) -> f32 {
        self.voxel
    }

    /// Where the grid starts, how many coarse bricks it has along each side, and for each
    /// of them its cell, counted from 1.
    pub fn index(&self) -> (Vec3, [usize; 3], &[u32]) {
        let first = Vec3::from_array(self.first.map(|n| n as f32));
        let brick = self.voxel * SIDE as f32;
        (self.low + first * brick, self.size, &self.index)
    }

    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }

    /// Where the finest grid is, see [`Cell::finest`].
    pub fn tables(&self) -> &[Table] {
        &self.tables
    }

    pub fn pages(&self) -> &[Arc<Page>] {
        &self.pages
    }

    /// When a brick was last given a page.
    pub fn laid(&self) -> u64 {
        self.laid
    }

    /// When each page last changed, by [`clock`](Self::clock).
    pub fn stamps(&self) -> &[u64] {
        &self.stamps
    }

    pub fn clock(&self) -> u64 {
        self.clock
    }

    /// When all of it was last made anew. What was copied from it before is of no use.
    pub fn made(&self) -> u64 {
        self.made
    }
}

/// The clay on a creature in some pose.
#[derive(Clone, Debug)]
pub struct Coat {
    clay: Arc<Clay>,
    bones: Vec<CoatBone>,
    /// Those whose jaws are not as they are at rest.
    jaws: Vec<PosedHead>,
    /// Whether everything is where it was on the mold.
    is_still: bool,
    /// Whether to show the clay as it was when the last stroke began.
    is_before: bool,
    /// The clay that keeps its shape, where its patches are, and which of them are near the
    /// skin of each bone. Empty where nothing has moved.
    stiff: Option<Arc<Stiff>>,
    held: Vec<StiffNow>,
    near: Vec<Vec<u32>>,
    stretch: f32,
}

/// How one of a creature's parts has moved since the clay was put on.
#[derive(Clone, Debug)]
pub struct CoatBone {
    pub now: TaperedCapsule,
    pub mold: TaperedCapsule,
    /// The parts that pull on its skin, itself included. None if the mold does not have
    /// this part, or if it is a muscle.
    pub around: Vec<usize>,
    /// How hard it pulls, compared with a plain bone.
    pub hold: f32,
    /// How sure it is, from 0 to 1, that the skin near it was skin on the mold too, and not
    /// inside of something. Then no clay is lost there.
    pub firm: f32,
}

/// How badly posed skin has to miss its place on the mold to lose some of its clay, and all of
/// it. The skin of a closed hand stays below the first nearly everywhere.
const LOST: (f32, f32) = (0.35, 0.7);

/// How many cells of the grid skin has to start out below that of the mold to count as covered,
/// and from where on it is for good, see [`Coat::place`]. The shader has it as well.
const COVERED: (f32, f32) = (1.0, 5.0);

/// How often a point is brought closer to where it was on the mold.
pub const TRIES: usize = 4;
/// How much faster places on the mold can go by than here where flesh bends, and at most
/// next to solid clay.
const STRETCHED: f32 = 1.3;
const MOST_STRETCHED: f32 = 2.5;
/// How quickly a bone's pull fades with the distance from it, in its radii.
pub const PULL: f32 = 2.0;
/// How big the ball in a bent joint is, in radii of the bones there, and how hard it holds
/// on to the skin over it.
const BALL: f32 = 1.3;
const HOLD: f32 = 6.0;
/// How far a joint is bent when its ball starts to hold, and when it holds fully, in radians.
const HOLDS: [f32; 2] = [0.1, 0.5];
/// How well the way to the skin has to agree with the way out from the bones to count at all,
/// and to count alone, as the cosine between them. The same as in the shader.
const TURNS: [f32; 2] = [0.5, 0.8];
/// How thick what holds the clay on a head is, relative to its length, and how hard it holds.
const HEAD_WIDE: f32 = 0.17;
const HEAD_HOLD: f32 = 40.0;

impl Coat {
    /// `field` is the creature without this clay.
    pub fn new(clay: Arc<Clay>, field: &Field) -> Self {
        let parts = field.parts();
        let find = |name: &str| parts.iter().position(|part| *part.name == *name);
        let on_mold = |name: &str| clay.bones.iter().find(|bone| *bone.name == *name);
        let bones = parts.iter().map(|part| {
            let bone = on_mold(&part.name).filter(|_| !part.is_muscle);
            let around = bone.map_or(Vec::new(), |bone| {
                let around = bone.around.iter();
                around.filter_map(|i| find(&clay.bones[*i].name)).collect()
            });
            CoatBone {
                now: part.posed.clone(),
                mold: bone.map_or(&part.rest, |bone| &bone.rest).clone(),
                around,
                hold: 1.0,
                firm: 0.0,
            }
        });
        let mut bones: Vec<_> = bones.collect();
        let joints = parts.iter().map(|part| {
            let bone = on_mold(&part.name).filter(|_| !part.is_muscle);
            let joints = bone.into_iter().flat_map(|bone| &bone.joints);
            joints.filter_map(|i| find(&clay.bones[*i].name)).collect()
        });
        hold_joints(&mut bones, &joints.collect::<Vec<_>>());
        if let Some(mold) = clay.mold.body() {
            hold_heads(&mut bones, parts.len(), field.heads(), mold.heads());
        }
        let is_still = clay.mold.body().is_some_and(|mold| field.is_still(mold));
        let jaws = field.heads().iter().filter(|head| !head.is_jaw_at_rest());
        let mut coat = Self {
            clay,
            bones,
            jaws: jaws.cloned().collect(),
            is_still,
            is_before: false,
            stiff: field.stiff().filter(|_| !is_still).cloned(),
            held: Vec::new(),
            near: Vec::new(),
            stretch: if is_still { 1.0 } else { STRETCHED },
        };
        coat.hold(field);
        coat
    }

    /// Finds out where the solid clay goes.
    fn hold(&mut self, field: &Field) {
        let Some(stiff) = self.stiff.clone() else {
            return;
        };
        self.held = spread(stiff.patches(), |patch| {
            let (mut center, turn) = self.out_of_mold(patch.center);
            // Up or down onto the skin as it is now.
            let out = turn * patch.out;
            if self.jaws.is_empty() {
                for _ in 0..2 {
                    center -= out * field.bare_skin(center);
                }
            }
            StiffNow { center, turn }
        });
        let both = || stiff.patches().iter().zip(&self.held);
        let most = both().map(|(patch, now)| now.stretch(patch, |q| self.out_of_mold(q).0));
        self.stretch += most.fold(0.0, f32::max);
        self.stretch = self.stretch.min(MOST_STRETCHED);
        // A bone only has to know those that can reach where it is the nearest.
        let away: Vec<Vec<f32>> = self
            .bones
            .iter()
            .map(|bone| {
                let from = |now: &StiffNow| {
                    let (t, away) = axis(&bone.now, now.center);
                    away - radius(&bone.now, t)
                };
                match bone.around.is_empty() {
                    true => Vec::new(),
                    false => self.held.iter().map(from).collect(),
                }
            })
            .collect();
        let nearest: Vec<f32> = (0..self.held.len())
            .map(|i| away.iter().filter_map(move |away| away.get(i)))
            .map(|away| away.fold(f32::INFINITY, |a, b| a.min(*b)))
            .collect();
        let near = away.iter().map(|away| {
            let can_reach = |i: &usize| away[*i] <= nearest[*i] + 2.4 * stiff.patches()[*i].radius;
            let near = (0..away.len()).filter(can_reach);
            near.map(|i| i as u32).collect()
        });
        self.near = near.collect();
    }

    /// Where solid clay takes a place on the mold, how it is turned there, and how solid it is
    /// from 0 to 1. `None` if it is soft or nothing has moved.
    pub fn held(&self, q: Vec3) -> Option<(Vec3, Quat, f32)> {
        let stiff = self.stiff.as_ref()?;
        let (mut at, mut most, mut total) = (Vec3::ZERO, (Quat::IDENTITY, 0.0), 0.0);
        for (patch, now) in stiff.patches().iter().zip(&self.held) {
            let share = patch.at(q);
            at += (now.center + now.turn * (q - patch.center)) * share;
            total += share;
            if share > most.1 {
                most = (now.turn, share);
            }
        }
        (total > 0.0).then(|| (at / total, most.0, total.min(1.0)))
    }

    /// Where a place on the mold is now, if its clay is soft, and how it is turned.
    fn out_of_mold(&self, q: Vec3) -> (Vec3, Quat) {
        let near = |bone: &CoatBone| {
            let (t, away) = axis(&bone.mold, q);
            away - radius(&bone.mold, t)
        };
        let bones = self.bones.iter().filter(|bone| !bone.around.is_empty());
        let Some(owner) = bones.min_by(|a, b| near(a).total_cmp(&near(b))) else {
            return (q, Quat::IDENTITY);
        };
        let (mut at, mut turn, mut total) = (Vec3::ZERO, Quat::from_array([0.0; 4]), 0.0);
        for i in &owner.around {
            let bone = &self.bones[*i];
            let weight = pull(&bone.mold, q);
            at += carry(&bone.mold, &bone.now, q) * weight;
            let (t, _) = axis(&bone.mold, q);
            let [now, mold] = [&bone.now, &bone.mold].map(|bone| facing(bone, t));
            let turned = now * mold.inverse();
            let side = if turned.dot(turn) < 0.0 {
                -weight
            } else {
                weight
            };
            turn += turned * side;
            total += weight;
        }
        (at / total, turn.normalize())
    }

    /// The clay that keeps its shape, and where each patch of it is. Nothing if the creature
    /// is as it was on the mold.
    pub fn stiff(&self) -> Option<(&Arc<Stiff>, &[StiffNow])> {
        Some((self.stiff.as_ref()?, &self.held))
    }

    /// Which patches of that can be on the skin of each of the [bones](Self::bones).
    pub fn stiff_near(&self) -> &[Vec<u32>] {
        &self.near
    }

    /// The most that places on the mold go by faster than here.
    pub fn stretch(&self) -> f32 {
        self.stretch
    }

    pub fn clay(&self) -> &Arc<Clay> {
        &self.clay
    }

    pub fn bones(&self) -> &[CoatBone] {
        &self.bones
    }

    pub fn is_still(&self) -> bool {
        self.is_still
    }

    /// Whether there is any clay near each of the [bones](Self::bones).
    pub fn touched(&self) -> Vec<bool> {
        let bricks = self.clay.sculpted_bricks();
        let brick = self.clay.voxel * SIDE as f32;
        let bones = self.bones.iter().map(|bone| {
            let (center, reach) = bone.mold.bounding_sphere();
            // The skin may be further out than the bone's own flesh, and clay on it higher.
            let reach = 1.5 * reach + self.clay.high + 3.0 * brick;
            bricks.iter().any(|at| at.distance(center) < reach)
        });
        bones.collect()
    }

    /// How far the clay on it can stand out from each part of the flesh and from each plate.
    /// `field` is the creature that wears it.
    pub fn rises(&self, field: &Field) -> Rises {
        let Some(mold) = self.clay.mold.body() else {
            return Rises::default();
        };
        let heaps = self.clay.heaps();
        // Being carried between the mold and the flesh is not exact.
        let slack = 2.0 * self.clay.voxel * SIDE as f32;
        let rise = |center: Vec3, reach: f32| {
            let near = heaps.iter().filter(|heap| {
                center.distance(heap.center) < reach + heap.radius + heap.height + slack
            });
            near.map(|heap| heap.height).fold(0.0, f32::max)
        };
        // What the mold does not have can be anywhere.
        let parts = field.parts().iter().enumerate().map(|(i, part)| {
            // By number, as the pieces of a muscle share a name.
            let there = mold.parts().get(i).filter(|there| there.name == part.name);
            there.map_or(self.clay.high, |there| {
                let (center, reach) = there.posed.bounding_sphere();
                rise(center, reach + there.softness)
            })
        });
        let plates = field.plates().iter().map(|plate| {
            let there = mold.plate(&plate.name);
            there.map_or(self.clay.high, |there| rise(there.center, there.touches()))
        });
        // Webs and heads are few, so they share one number. They have to be the same ones.
        let is_same =
            field.webs().len() == mold.webs().len() && field.heads().len() == mold.heads().len();
        let webs = mold.webs().iter().map(|web| {
            let reach = web.panel.radius + web.softness;
            rise(web.panel.center, reach)
        });
        let heads = mold.heads().iter().map(|head| {
            let reach = 1.0 + head.map.reach() + head.softness;
            rise(head.posed.origin, reach * head.posed.length)
        });
        let others = webs.chain(heads).fold(0.0, f32::max);
        Rises {
            parts: parts.collect(),
            plates: plates.collect(),
            others: if is_same { others } else { self.clay.high },
        }
    }

    /// How far from the skin the clay can still matter.
    pub fn reach(&self) -> f32 {
        self.clay.reach()
    }

    pub(crate) fn look_back(&mut self, is_before: bool) {
        self.is_before = is_before;
    }

    /// How much the clay stands out at `p`, where the skin is `skin` away.
    pub(crate) fn height(&self, p: Vec3, skin: f32) -> f32 {
        if skin >= self.clay.reach() {
            return 0.0;
        }
        self.place(p, skin).map_or(0.0, |(q, share)| {
            self.clay.lookup(q, self.is_before) * share
        })
    }

    /// Where a point near the skin was on the mold. `skin` is how far it is from the skin,
    /// without clay. `None` if the mold does not have that part of the body.
    pub fn to_mold(&self, p: Vec3, skin: f32) -> Option<Vec3> {
        self.place(p, skin).map(|(q, _)| q)
    }

    /// The same for a point of a stroke. It takes longer, and does not depend on what has been
    /// measured so far, so the same hand always makes the same stroke.
    pub fn bring_to_mold(&self, p: Vec3, skin: f32) -> Option<Vec3> {
        let base = |q| self.clay.exact_base_as(q, as_drawn);
        // Where there can be clay for this skin, whether or not there is any so far.
        let far = self.clay.voxel * SIDE as f32;
        let is_known = |q| base(q).is_some_and(|(base, _)| (base - skin).abs() < far);
        self.place_by(p, skin, base, is_known).map(|(q, _)| q)
    }

    /// Whether clay hardly shows at a point on the skin, because something else covers that skin
    /// on the mold.
    pub fn is_lost(&self, p: Vec3, skin: f32) -> bool {
        self.place(p, skin).is_some_and(|(_, share)| share < 0.5)
    }

    /// [`Coat::to_mold`], and how much of the clay there belongs to this place, from 0 to 1.
    /// Skin that something else covers on the mold, such as the flank behind a leg, has no place
    /// there. It would get torn bits of clay from whatever is close.
    fn place(&self, p: Vec3, skin: f32) -> Option<(Vec3, f32)> {
        let base = |q| self.clay.base_as(q, as_drawn);
        self.place_by(p, skin, base, |q| self.clay.base(q).is_some())
    }

    fn place_by(
        &self,
        p: Vec3,
        skin: f32,
        base: impl Fn(Vec3) -> Option<(f32, Vec3)>,
        is_known: impl Fn(Vec3) -> bool,
    ) -> Option<(Vec3, f32)> {
        if self.is_still {
            return Some((p, 1.0));
        }
        let p = self.jaws.iter().fold(p, |p, head| head.relaxed(p));
        let near = |bone: &CoatBone| {
            let (t, away) = axis(&bone.now, p);
            away - radius(&bone.now, t)
        };
        let there = self.bones.iter().enumerate();
        let there = there.filter(|(_, bone)| !bone.around.is_empty());
        let (number, owner) = there.min_by(|a, b| near(a.1).total_cmp(&near(b.1)))?;
        let start = carry(&owner.now, &owner.mold, p);
        let mut q = start;
        let mut foot = Vec3::ZERO;
        let mut unsettled = 0.0;
        let mut firm = 0.0;
        for _ in 0..TRIES {
            let (mut at, mut back, mut total) = (Vec3::ZERO, Vec3::ZERO, 0.0);
            foot = Vec3::ZERO;
            firm = 0.0;
            for i in &owner.around {
                let bone = &self.bones[*i];
                let weight = bone.hold * pull(&bone.mold, q);
                let place = carry(&bone.mold, &bone.now, q);
                at += place * weight;
                back += turned_back(bone, q, p - place) * weight;
                foot += foot_on(&bone.mold, q) * weight;
                firm += bone.firm * weight;
                total += weight;
            }
            // Every bone says how far off it is, seen from its side.
            let step = back / total;
            foot /= total;
            firm /= total;
            q += step;
            unsettled = step.length() / self.clay.voxel;
            // Where all the bones moved as one, the first guess was right.
            if step.length_squared() < (0.01 * self.clay.voxel).powi(2) {
                break;
            }
        }
        // Solid clay only goes along as a whole.
        if let Some(stiff) = &self.stiff {
            let (mut off, mut total) = (Vec3::ZERO, 0.0);
            for i in &self.near[number] {
                let (patch, now) = (&stiff.patches()[*i as usize], self.held[*i as usize]);
                if p.distance_squared(now.center) < patch.radius * patch.radius {
                    let there = now.to_mold(patch, p);
                    let share = patch.at(there);
                    off += (there - q) * share;
                    total += share;
                }
            }
            q += off / total.max(1.0);
        }
        // Deep in the crook of a bent joint, skin comes from further out than any clay is known.
        // Skin that is not on this bone now is on a limb that the clay has not heard of yet, and
        // must not get what was sculpted on another one.
        let is_on = || near(owner) - skin < radius(&owner.now, axis(&owner.now, p).0);
        if !is_known(q) && is_on() {
            let below = under(&owner.mold, q, skin);
            let is_skin = |(base, _): (f32, Vec3)| (base - skin).abs() < self.clay.voxel * 8.0;
            if base(below).is_none_or(is_skin) {
                q = below;
            }
        }
        // The flesh may be fuller here than it was there. The way to the skin turns at every
        // crease, which would tear apart what is sculpted next to one. The way out from the
        // bones hardly does, so that takes over there. Deep in a fold this can go a long way, and
        // then the card's coarser numbers end up somewhere else. So these are the same.
        let out = (q - foot).normalize_or_zero();
        // Only at the point of a joint, where the way to the skin cannot be trusted.
        let pointed = (4.0 * firm).min(1.0);
        let mut share = 1.0;
        let mut last = None;
        for _ in 0..2 {
            let Some((base, slope)) = base(q) else {
                break;
            };
            let steep = slope.length();
            let agrees = slope.dot(out) / steep.max(1e-6);
            let own = ((agrees - TURNS[0]) / (TURNS[1] - TURNS[0])).clamp(0.0, 1.0);
            let own = 1.0 - (1.0 - own) * pointed;
            let step = out.lerp(slope / (steep * steep).max(0.25), own) * (base - skin);
            // From skin to skin it goes straight along one way, and the first step gets there.
            let way = out.lerp(slope, own);
            if let Some((first_way, first_steep, first_step)) = last {
                let far = Vec3::length(first_step) + self.clay.voxel;
                let turn = way.distance(first_way);
                // Between two parts that melt together the flesh is less steep than by the skin.
                let long = (Vec3::length(first_step) / self.clay.voxel).min(1.0);
                let flat = f32::max(1.0 - first_steep, 0.0) * long;
                let miss = turn + unsettled + 2.0 * (flat + (base - skin).abs() / far);
                // In the crook of a joint the search ends far off as well. But there the skin
                // does have a place. Only what goes along with its bone into other flesh was
                // covered, and that has none even where the search happens to find one far away.
                // And the point of an elbow is out in the open, however far the way to it was.
                if miss > LOST.0 {
                    let lost = ((miss - LOST.0) / (LOST.1 - LOST.0)).clamp(0.0, 1.0);
                    let lost = lost * lost * (3.0 - 2.0 * lost);
                    let deep = self
                        .clay
                        .base(start)
                        .map_or(f32::INFINITY, |(base, _)| skin - base);
                    let deep = (deep / self.clay.voxel - COVERED.0) / (COVERED.1 - COVERED.0);
                    let deep = deep.clamp(0.0, 1.0);
                    share = 1.0 - (1.0 - firm) * lost * deep * deep * (3.0 - 2.0 * deep);
                }
            }
            last = Some((way, steep, step));
            q -= step;
        }
        Some((q, share))
    }
}

impl Coat {
    /// Turns a direction at a place on the mold back with the flesh there.
    pub fn turn_to_mold(&self, q: Vec3, v: Vec3) -> Vec3 {
        if self.is_still {
            return v;
        }
        let v = self.jaws.iter().fold(v, |v, head| head.relaxed_way(q, v));
        let bones = self.bones.iter().filter(|bone| !bone.around.is_empty());
        let near = |bone: &CoatBone| {
            let (t, away) = axis(&bone.mold, q);
            away - radius(&bone.mold, t)
        };
        let Some(owner) = bones.min_by(|a, b| near(a).total_cmp(&near(b))) else {
            return v;
        };
        let bones = owner.around.iter().map(|i| &self.bones[*i]);
        let turned = bones.map(|bone| turned_back(bone, q, v) * (bone.hold * pull(&bone.mold, q)));
        let mut turned = turned.sum::<Vec3>().normalize_or_zero() * v.length();
        if let Some(stiff) = &self.stiff {
            let (soft, mut total) = (turned, 0.0);
            let mut off = Vec3::ZERO;
            for (patch, now) in stiff.patches().iter().zip(&self.held) {
                let share = patch.at(q);
                off += (now.turn.inverse() * v - soft) * share;
                total += share;
            }
            turned = (soft + off / total.max(1.0)).normalize_or_zero() * v.length();
        }
        turned
    }
}

/// Puts a ball in every joint that is bent, turned halfway. What is sculpted over the joint
/// stays with it, so that a bony point keeps its shape and the skin beside it stretches.
/// Without it the point itself would be pulled apart between the two bones. `joints` tells for
/// each bone at the ends of which others a ball can reach it.
fn hold_joints(bones: &mut Vec<CoatBone>, joints: &[Vec<usize>]) {
    let count = bones.len();
    let is_there = |bone: &CoatBone| !bone.around.is_empty();
    for before in 0..count {
        let end = bones[before].mold.end();
        let starts = |i: &usize| {
            let start = bones[*i].mold.start();
            *i != before && is_there(&bones[*i]) && start.distance(end) < 1e-5
        };
        // All that starts at a joint turns alike.
        let Some(after) = (0..count).find(starts) else {
            continue;
        };
        if !is_there(&bones[before]) {
            continue;
        }
        // As the flesh right at the joint is turned, which a twist may wring.
        let turns = [(before, 1.0), (after, 0.0)].map(|(i, t)| {
            let frame =
                |bone: &TaperedCapsule| Mat3::from_cols_array_2d(&bone.frame_at(t).map(Into::into));
            Quat::from_mat3(&(frame(&bones[i].now) * frame(&bones[i].mold).transpose()))
        });
        let bent = turns[0].angle_between(turns[1]);
        let holds = ((bent - HOLDS[0]) / (HOLDS[1] - HOLDS[0])).clamp(0.0, 1.0);
        if holds == 0.0 {
            continue;
        }
        let holds = holds * holds * (3.0 - 2.0 * holds);
        let radius = |bone: &TaperedCapsule| BALL * bone.radii()[1];
        let mold = TaperedCapsule::sphere(end, radius(&bones[before].mold));
        let limbs = [before, after].map(|i| &bones[i].mold);
        let sticks_out = |bone: &&CoatBone| {
            is_there(bone) && sticks_out(&bone.mold, limbs, radius(&bones[before].mold))
        };
        let points = bones[..count].iter().filter(sticks_out);
        let point = points.max_by(|a, b| {
            let [a, b] = [a, b].map(|bone| bone.mold.end().distance(end));
            a.total_cmp(&b)
        });
        let has_point = point.is_some();
        let turn = match point {
            // Held any other way, it would come off what is sculpted on it.
            Some(point) => facing(&point.now, 0.0) * facing(&point.mold, 0.0).inverse(),
            None => turns[0].slerp(turns[1], 0.5),
        };
        let now = TaperedCapsule::sphere(bones[before].now.end(), radius(&bones[before].now));
        let ball = bones.len();
        let there = [before, after].map(|i| bones[i].mold.clone());
        let is_near = |bone: &CoatBone| {
            is_there(bone) && there.iter().any(|there| scar::touches(&bone.mold, there))
        };
        for (bone, joints) in bones.iter_mut().zip(joints) {
            if is_near(bone) || joints.contains(&before) {
                bone.around.push(ball);
            }
        }
        bones.push(CoatBone {
            now: now.carried(now.start(), turn, now.start()),
            mold,
            around: Vec::new(),
            hold: HOLD * holds,
            firm: if has_point { holds } else { 0.0 },
        });
    }
}

/// Whether a bone is the point of a joint, like that of an elbow: it starts there and leaves it
/// where neither of the two limbs of the joint does.
fn sticks_out(bone: &TaperedCapsule, [before, after]: [&TaperedCapsule; 2], near: f32) -> bool {
    let way = |bone: &TaperedCapsule| (bone.end() - bone.start()).normalize_or_zero();
    let [from, to] = [bone.start(), bone.end()].map(|p| p.distance(before.end()));
    let is_beside = |limb: Vec3| limb.dot(way(bone)) > 0.7;
    from < near && to > from && !is_beside(-way(before)) && !is_beside(way(after))
}

/// Puts something into every head that its neck bends under. A head keeps its shape, so what
/// is sculpted on it goes along with it, and not with the bones of the neck beside it.
/// The first `count` bones are the creature's own.
fn hold_heads(bones: &mut Vec<CoatBone>, count: usize, heads: &[PosedHead], mold: &[PosedHead]) {
    for head in heads {
        let Some(before) = mold.iter().find(|before| before.name == head.name) else {
            continue;
        };
        let core = |head: &PosedHead| {
            let radius = HEAD_WIDE * head.posed.length;
            let [start, end] = head::CORE.map(|z| head.posed.outside(Vec3::Z * z));
            let sections = [crate::CrossSection::default(); 2];
            let up = head.posed.turn * Vec3::Y;
            TaperedCapsule::new(start, end, radius, radius, up, sections)
        };
        let [was, now] = [before, head].map(core);
        let (middle, reach) = before.bounding_sphere();
        let is_near = |bone: &CoatBone| {
            let (center, radius) = bone.mold.bounding_sphere();
            !bone.around.is_empty() && center.distance(middle) < radius + reach
        };
        // Nothing to hold where all of them went the same way. The third place is off the
        // head's axis, to notice when it only rolls around that.
        let aside = before.posed.turn * Vec3::Y * was.radii()[0];
        let places = [was.start(), was.end(), was.start() + aside];
        let slips = |bone: &CoatBone| {
            places.into_iter().any(|p| {
                let to = carry(&was, &now, p);
                carry(&bone.mold, &bone.now, p).distance(to) > 1e-5
            })
        };
        let near = |bone: &CoatBone| is_near(bone) && slips(bone);
        if !bones[..count].iter().any(near) {
            continue;
        }
        let holder = bones.len();
        for bone in bones.iter_mut().filter(|bone| is_near(bone)) {
            bone.around.push(holder);
        }
        bones.push(CoatBone {
            now,
            mold: was,
            around: Vec::new(),
            hold: HEAD_HOLD,
            firm: 0.0,
        });
    }
}

/// How strongly a bone of the mold holds on to a point.
fn pull(bone: &TaperedCapsule, q: Vec3) -> f32 {
    let (t, away) = axis(bone, q);
    let away = away / radius(bone, t).max(1e-6);
    // Never quite zero, or a point far out would belong to nothing.
    (-PULL * away * away).exp() + 1e-12
}

/// How a bone is turned `t` of the way along it.
fn facing(bone: &TaperedCapsule, t: f32) -> Quat {
    let [side, axis, front] = bone.frame_at(t);
    Quat::from_mat3(&Mat3::from_cols(side, axis, front))
}

/// Turns a direction with the flesh of a bone at `q` on the mold, from now back to that.
fn turned_back(bone: &CoatBone, q: Vec3, v: Vec3) -> Vec3 {
    let (t, _) = axis(&bone.mold, q);
    let [side, axis, front] = bone.now.frame_at(t);
    let [to_side, to_axis, to_front] = bone.mold.frame_at(t);
    to_side * v.dot(side) + to_axis * v.dot(axis) + to_front * v.dot(front)
}

/// Closest place on a bone, from 0 to 1, and the distance to it.
fn axis(bone: &TaperedCapsule, p: Vec3) -> (f32, f32) {
    let [_, along, _] = bone.frame();
    let from = p - bone.start();
    let t = (from.dot(along) * bone.inv_length()).clamp(0.0, 1.0);
    (t, (from - along * (t * bone.length())).length())
}

/// The closest place on the line of a bone.
fn foot_on(bone: &TaperedCapsule, p: Vec3) -> Vec3 {
    let [_, along, _] = bone.frame();
    bone.start() + along * (axis(bone, p).0 * bone.length())
}

fn radius(bone: &TaperedCapsule, t: f32) -> f32 {
    let [r0, r1] = bone.radii();
    r0 + (r1 - r0) * t
}

/// The place that is `skin` away from a bone, straight below or above a point.
fn under(bone: &TaperedCapsule, p: Vec3, skin: f32) -> Vec3 {
    let (t, away) = axis(bone, p);
    let middle = bone.start().lerp(bone.end(), t);
    middle + (p - middle) * ((radius(bone, t) + skin) / away.max(1e-6))
}

/// Takes a point along from one shape of a bone to another.
fn carry(from: &TaperedCapsule, to: &TaperedCapsule, p: Vec3) -> Vec3 {
    let offset = p - from.start();
    let [_, along, _] = from.frame();
    let y = offset.dot(along);
    let t = (y * from.inv_length()).clamp(0.0, 1.0);
    let [side, _, front] = from.frame_at(t);
    let [to_side, to_along, to_front] = to.frame_at(t);
    let scale = radius(to, t) / radius(from, t).max(1e-6);
    to.start()
        + to_side * (offset.dot(side) * scale)
        + to_front * (offset.dot(front) * scale)
        + to_along * (t * to.length() + (y - t * from.length()) * scale)
}

/// Places in the flesh around a bone at which it is the nearest one or almost.
fn own_flesh<'a>(
    bone: &TaperedCapsule,
    others: impl Iterator<Item = &'a TaperedCapsule> + Clone,
) -> Vec<Vec3> {
    let [side, _, front] = bone.frame();
    let near = |bone: &TaperedCapsule, p: Vec3| {
        let (t, away) = axis(bone, p);
        away - radius(bone, t)
    };
    let mut places = Vec::new();
    for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
        let (middle, thick) = (bone.start().lerp(bone.end(), t), radius(bone, t));
        for i in 0..8 {
            let (sin, cos) = (i as f32 * std::f32::consts::TAU / 8.0).sin_cos();
            // The flesh around a thin bone can be far thicker than the bone.
            for far in [1.0, 2.0, 3.0] {
                let p = middle + (side * cos + front * sin) * (thick * far);
                let own = near(bone, p) - SLACK * thick;
                if others.clone().all(|other| near(other, p) >= own) {
                    places.push(p);
                }
            }
        }
    }
    places
}

/// Whether another bone, that holds on `hold` times as hard, has a say in where the flesh of
/// a bone goes.
fn minds(flesh: &[Vec3], bone: &TaperedCapsule, other: &TaperedCapsule, hold: f32) -> bool {
    let pulls = |p: &Vec3| hold * pull(other, *p) > MINDS * pull(bone, *p);
    flesh.iter().any(pulls)
}

fn bones(mold: &Field) -> Vec<Bone> {
    let parts: Vec<_> = mold.parts().iter().filter(|part| !part.is_muscle).collect();
    let touching: Vec<Vec<usize>> = parts
        .iter()
        .map(|a| {
            let touching = parts.iter().enumerate();
            let touching = touching.filter(|(_, b)| scar::touches(&a.rest, &b.rest));
            touching.map(|(i, _)| i).collect()
        })
        .collect();
    // A limb can start in the middle of a bone. The bone may cut a corner of its curve there.
    let hangs = |a: &TaperedCapsule, b: &TaperedCapsule| {
        let (t, away) = axis(b, a.start());
        away < 0.5 * radius(b, t)
    };
    let joined: Vec<Vec<usize>> = parts
        .iter()
        .zip(&touching)
        .map(|(a, touching)| {
            let joined = parts.iter().enumerate();
            let joined = joined.filter(|(i, b)| {
                touching.contains(i) || hangs(&a.rest, &b.rest) || hangs(&b.rest, &a.rest)
            });
            joined.map(|(i, _)| i).collect()
        })
        .collect();
    let around = |i: usize| {
        let mut around = vec![i];
        for _ in 0..HOPS {
            for j in around.clone() {
                for k in &touching[j] {
                    if !around.contains(k) {
                        around.push(*k);
                    }
                }
            }
        }
        let kept = around.clone();
        // A thick bone further along can reach here too, and one that this one hangs on.
        let own = &parts[i].rest;
        let mut known = BTreeSet::from([i]);
        let mut last = vec![i];
        for _ in 0..FAR_HOPS {
            let next: BTreeSet<_> = last.iter().flat_map(|j| &joined[*j]).copied().collect();
            last = next.difference(&known).copied().collect();
            known.extend(next);
        }
        let others = known.into_iter().filter(|k| !kept.contains(k));
        let flesh = own_flesh(own, parts.iter().map(|part| &part.rest));
        around.extend(others.filter(|k| minds(&flesh, own, &parts[*k].rest, 1.0)));
        let ball = |k: &&usize| {
            let bone = &parts[**k].rest;
            let ball = TaperedCapsule::sphere(bone.end(), BALL * bone.radii()[1]);
            minds(&flesh, own, &ball, HOLD)
        };
        let joints = around.iter().filter(ball).copied().collect();
        (around, joints)
    };
    let bones = parts.iter().enumerate().map(|(i, part)| {
        let (around, joints) = around(i);
        Bone {
            name: part.name.clone(),
            rest: part.rest.clone(),
            around,
            joints,
        }
    });
    bones.collect()
}

/// The brick of the next coarser grid that one is in, and which of its children it is.
fn children(at: [i32; 3]) -> Vec<[i32; 3]> {
    let finer = FINER as i32;
    let child = |i: i32| [i % finer, i / finer % finer, i / finer / finer];
    let child = |i: i32| [0, 1, 2].map(|axis| at[axis] * finer + child(i)[axis]);
    (0..finer.pow(3)).map(child).collect()
}

fn parent(at: [i32; 3]) -> ([i32; 3], usize) {
    let finer = FINER as i32;
    let [x, y, z] = at.map(|i| i.rem_euclid(finer) as usize);
    let child = x + FINER * (y + FINER * z);
    (at.map(|i| i.div_euclid(finer)), child)
}

/// The value at a place in a page, in voxels, and how it changes per voxel.
fn interpolate(page: &Page, at: Vec3) -> (f32, Vec3) {
    interpolate_as(page, at, |x| x)
}

/// A number of a page as the graphics card has it, which gets half the bits.
fn as_drawn(x: f32) -> f32 {
    let split = x * 8193.0;
    split - (split - x)
}

/// The same with every number looked at through `read`.
fn interpolate_as(page: &Page, at: Vec3, read: impl Fn(f32) -> f32) -> (f32, Vec3) {
    let corner = at.floor().clamp(Vec3::ZERO, Vec3::splat(SIDE as f32 - 1.0));
    let t = at - corner;
    let [x, y, z] = corner.to_array().map(|x| x as usize);
    let i = x + NODES * (y + NODES * z);
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let (up, back) = (NODES, NODES * NODES);
    let [a, b] = [page[i], page[i + 1]].map(&read);
    let [c, d] = [page[i + up], page[i + up + 1]].map(&read);
    let [e, f] = [page[i + back], page[i + back + 1]].map(&read);
    let [g, h] = [page[i + back + up], page[i + back + up + 1]].map(&read);
    let [ab, cd, ef, gh] = [
        lerp(a, b, t.x),
        lerp(c, d, t.x),
        lerp(e, f, t.x),
        lerp(g, h, t.x),
    ];
    let [low, high] = [lerp(ab, cd, t.y), lerp(ef, gh, t.y)];
    let dx = lerp(lerp(b - a, d - c, t.y), lerp(f - e, h - g, t.y), t.z);
    let dy = lerp(cd - ab, gh - ef, t.z);
    (lerp(low, high, t.z), Vec3::new(dx, dy, high - low))
}

/// The most that a page changes from one node to the next, in all three directions
/// together.
fn steepest(page: &Page) -> f32 {
    let mut steepest = 0.0f32;
    for z in 0..SIDE {
        for y in 0..SIDE {
            for x in 0..SIDE {
                let i = x + NODES * (y + NODES * z);
                let here = page[i];
                let [a, b, c] = [1, NODES, NODES * NODES].map(|step| page[i + step] - here);
                steepest = steepest.max(a * a + b * b + c * c);
            }
        }
    }
    steepest.sqrt()
}

/// From 1 at zero to 0 at 1 and beyond, without a kink.
pub(crate) fn fade(x: f32) -> f32 {
    let x = x.clamp(-1.0, 1.0);
    let y = 1.0 - x * x;
    y * y
}

/// Does something to every item, on all processors if there are enough of them.
/// The mold's distance at the nodes of a fine brick, given what the coarse grid makes of it.
fn true_page(mold: &Mold, low: Vec3, voxel: f32, at: [i32; 3], mut page: Box<Page>) -> Box<Page> {
    /// How wrong [`Clay::even_base`] may be, in fine voxels.
    const OFF: f32 = 0.005;
    let node = |i: usize| [i % NODES, i / NODES % NODES, i / NODES / NODES];
    let measured = |i: usize| {
        let node = node(i);
        let node = [0, 1, 2].map(|axis| (at[axis] * SIDE as i32 + node[axis] as i32) as f32);
        mold.distance(low + Vec3::from_array(node) * voxel)
    };
    // Most of a body is so smooth that a look at some of them is enough.
    let mut some = (0..PAGE).filter(|i| node(*i).iter().all(|i| i % 3 == 1));
    if !some.any(|i| (measured(i) - page[i]).abs() > OFF * voxel) {
        return page;
    }
    // Where it is not, every other one tells the rest.
    let mut is_known = [false; PAGE];
    let mut measure = |page: &mut Page, i: usize| {
        if !std::mem::replace(&mut is_known[i], true) {
            page[i] = measured(i);
        }
    };
    for i in (0..PAGE).filter(|i| node(*i).iter().all(|i| i % 2 == 0)) {
        measure(&mut page, i);
    }
    between(&mut page);
    // Unless there is a crease. That does not go through all eight corners of the brick.
    for corner in 0..8 {
        let from = [0, 1, 2].map(|axis| (corner >> axis & 1) * SIDE / 2);
        let within = |side: usize| {
            (0..side.pow(3)).map(move |i| {
                let [x, y, z] = [i % side, i / side % side, i / side / side];
                [x, y, z]
            })
        };
        let place = |at: [usize; 3]| {
            let [x, y, z] = [0, 1, 2].map(|axis| from[axis] + at[axis]);
            x + NODES * (y + NODES * z)
        };
        let mut worst: f32 = 0.0;
        for at in within(2) {
            let i = place(at.map(|i| 2 * i + 1));
            let guess = page[i];
            measure(&mut page, i);
            worst = worst.max((guess - page[i]).abs());
        }
        if worst > OFF * voxel {
            for at in within(SIDE / 2 + 1) {
                measure(&mut page, place(at));
            }
        }
    }
    page
}

/// Fills in the nodes of a page that are odd along any axis from the others, on curves of the
/// fourth degree. The nodes on a side only go by others there, so pages next to each other agree.
fn between(page: &mut Page) {
    /// How much each even node counts for each odd one.
    const SHARES: [[f32; 5]; 4] = {
        let mut shares = [[1.0; 5]; 4];
        let mut odd = 0;
        while odd < 4 {
            let mut even = 0;
            while even < 5 {
                let mut other = 0;
                while other < 5 {
                    if other != even {
                        let (at, from) = (odd as f32 + 0.5, other as f32);
                        shares[odd][even] *= (at - from) / (even as f32 - from);
                    }
                    other += 1;
                }
                even += 1;
            }
            odd += 1;
        }
        shares
    };
    for (axis, step) in [1, NODES, NODES * NODES].into_iter().enumerate() {
        for start in 0..PAGE {
            let node = [start % NODES, start / NODES % NODES, start / NODES / NODES];
            // Along the axes that come later only the even ones are known so far.
            if node[axis] != 0 || node[axis + 1..].iter().any(|i| i % 2 == 1) {
                continue;
            }
            let even: [f32; 5] = std::array::from_fn(|i| page[start + 2 * i * step]);
            for (odd, shares) in SHARES.iter().enumerate() {
                let value = shares.iter().zip(even).map(|(share, value)| share * value);
                page[start + (2 * odd + 1) * step] = value.sum();
            }
        }
    }
}

/// Some places where a [`Clay`] does not know yet how far its mold is. That can be found out
/// on another thread.
pub struct Survey {
    mold: Arc<Mold>,
    low: Vec3,
    voxel: f32,
    /// Coarse ones.
    bricks: Vec<[i32; 3]>,
    is_exact: bool,
    /// Fine ones, with what the coarse grid makes of them, and where the result goes.
    fine: Vec<([i32; 3], Box<Page>)>,
    known: Arc<Known>,
}

/// What came out of a [`Survey`], for [`Clay::learn`].
pub struct Surveyed {
    survey: Survey,
    pages: Vec<Arc<Page>>,
}

impl Survey {
    /// Both at once, for the same clay.
    pub fn and(mut self, other: Self) -> Self {
        let own: HashSet<_> = self.bricks.iter().copied().collect();
        let bricks = other.bricks.into_iter();
        self.bricks.extend(bricks.filter(|at| !own.contains(at)));
        let own: HashSet<_> = self.fine.iter().map(|(at, _)| *at).collect();
        let fine = other.fine.into_iter();
        self.fine.extend(fine.filter(|(at, _)| !own.contains(at)));
        self
    }

    pub fn run(self) -> Surveyed {
        let measure = |at: &[i32; 3]| match self.is_exact {
            true => Arc::from(self.exact_page(*at)),
            false => Arc::from(self.rough_page(*at)),
        };
        let pages = share_out(&self.bricks, 2, measure);
        share_out(&self.fine, 2, |(at, page)| {
            let voxel = self.voxel / FINER as f32;
            let page = true_page(&self.mold, self.low, voxel, *at, page.clone());
            self.known.add(*at, page.into());
        });
        Surveyed {
            survey: self,
            pages,
        }
    }

    /// The mold's distance at the nodes of a coarse brick.
    fn exact_page(&self, brick: [i32; 3]) -> Box<Page> {
        // Nobody can tell the difference this far from a plate, and a brush that is much wider
        // reaches a lot of that.
        if self.mold.body().is_none() {
            let middle = self.measured(brick, [SIDE / 2; 3]);
            if middle.abs() > 2.0 * SIDE as f32 * self.voxel {
                return self.rough_page(brick);
            }
        }
        let mut page = Box::new([0.0; PAGE]);
        for (i, value) in page.iter_mut().enumerate() {
            *value = self.measured(brick, [i % NODES, i / NODES % NODES, i / NODES / NODES]);
        }
        page
    }

    /// The same from every other node.
    fn rough_page(&self, brick: [i32; 3]) -> Box<Page> {
        let mut page = Box::new([0.0; PAGE]);
        let place = |[x, y, z]: [usize; 3]| x + NODES * (y + NODES * z);
        let half = NODES.div_ceil(2);
        for i in 0..half.pow(3) {
            let node = [i % half, i / half % half, i / half / half].map(|n| 2 * n);
            page[place(node)] = self.measured(brick, node);
        }
        // One direction after the other, each with what the ones before it filled in.
        for axis in 0..3 {
            for i in 0..PAGE {
                let node = [i % NODES, i / NODES % NODES, i / NODES / NODES];
                if node[axis] % 2 == 1 && node[axis + 1..].iter().all(|n| n % 2 == 0) {
                    let step = NODES.pow(axis as u32);
                    page[i] = 0.5 * (page[i - step] + page[i + step]);
                }
            }
        }
        page
    }

    fn measured(&self, brick: [i32; 3], node: [usize; 3]) -> f32 {
        let at = [0, 1, 2].map(|axis| brick[axis] * SIDE as i32 + node[axis] as i32);
        node_distance(&self.mold, self.low, self.voxel, at)
    }
}

/// The mold's distance at a node of the coarse grid.
fn node_distance(mold: &Mold, low: Vec3, voxel: f32, at: [i32; 3]) -> f32 {
    mold.distance(low + Vec3::from_array(at.map(|i| i as f32)) * voxel)
}

/// How much each of the four nodes around counts at a place between the middle two. A curve
/// goes through them all, unless it is a soft one.
fn curve(x: f32, is_soft: bool) -> [f32; 4] {
    let y = 1.0 - x;
    let middle = |x: f32| (x * x * (3.0 * x - 6.0) + 4.0) / 6.0;
    if is_soft {
        return [y * y * y / 6.0, middle(x), middle(y), x * x * x / 6.0];
    }
    [
        0.5 * (x * (x * (2.0 - x) - 1.0)),
        0.5 * (x * x * (3.0 * x - 5.0) + 2.0),
        0.5 * (x * (x * (4.0 - 3.0 * x) + 1.0)),
        0.5 * (x * x * (x - 1.0)),
    ]
}

/// Whether what a stroke does slopes down to the limbs that it only crosses. What evens out leaves
/// them alone as a whole: it piles nothing up that could end in a cliff, and levelling a thumb
/// would pull the palm beside it down.
fn slopes(scar: &Scar) -> bool {
    let evens = match scar.recipe() {
        Some(own) => own.evens(),
        None => scar.brush().is_some_and(|(brush, _)| brush.evens()),
    };
    scar.eases() && !evens
}

/// How much a brush this wide spares a limb that it only crosses, for a stroke that eases.
fn slimness(limb: &TaperedCapsule, width: f32) -> f32 {
    let off = (limb.thickest() / width - SLIM.0) / (SLIM.1 - SLIM.0);
    let off = off.clamp(0.0, 1.0);
    1.0 - off * off * (3.0 - 2.0 * off)
}

/// Does something with each of many small things, on all cores if that is worth it.
pub(crate) fn spread<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    share_out(items, 16, work)
}

/// The same, on more than one core from this many things on.
pub(crate) fn share_out<T: Sync, R: Send>(
    items: &[T],
    least: usize,
    work: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
    let threads = thread::available_parallelism()
        .map_or(1, NonZero::get)
        .min(16);
    if threads == 1 || items.len() < least {
        return items.iter().map(work).collect();
    }
    // Some take many times as long as others, so everyone takes a few more when done.
    let few = items.len().div_ceil(8 * threads);
    let next = AtomicUsize::new(0);
    let some = || {
        let mut done = Vec::new();
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            let Some(chunk) = items.chunks(few).nth(i) else {
                return done;
            };
            done.push((i, chunk.iter().map(&work).collect::<Vec<_>>()));
        }
    };
    let mut done: Vec<_> = thread::scope(|scope| {
        let hands: Vec<_> = (0..threads).map(|_| scope.spawn(some)).collect();
        let results = hands.into_iter().map(|hand| hand.join());
        results
            .flat_map(|result| result.expect("no dab panics"))
            .collect()
    });
    done.sort_by_key(|(i, _)| *i);
    done.into_iter().flat_map(|(_, results)| results).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CrossSection, Rooting};

    /// A wide stroke had ripples along its steep side.
    #[test]
    fn a_soft_curve_goes_over_a_step_without_ripples() {
        let step = |i: i32| if i < 0 { 0.0 } else { 1.0 };
        let along = |is_soft: bool| -> Vec<f32> {
            let places = (-12..12).map(|i| (i as f32 / 4.0).floor() as i32);
            let places = places.zip((0..4).cycle().map(|i| i as f32 / 4.0));
            let height = |(node, x): (i32, f32)| {
                let shares = curve(x, is_soft).into_iter().zip(node - 1..);
                shares.map(|(share, node)| share * step(node)).sum()
            };
            places.map(height).collect()
        };
        let [soft, before] = [true, false].map(along);
        assert!(
            soft.windows(2).all(|two| two[1] > two[0] - 1e-6),
            "{soft:?}"
        );
        assert!(soft.iter().all(|z| (0.0..=1.000_001).contains(z)));
        assert!(before.iter().any(|z| *z > 1.05), "{before:?}");
        for x in [0.0, 0.3, 1.0] {
            let sum: f32 = curve(x, true).into_iter().sum();
            assert!((sum - 1.0).abs() < 1e-6);
        }
    }

    /// Two limbs across each other, with a sharp crease between them.
    fn cross() -> Field {
        let limb = |name: &str, way: Vec3| {
            let ends = [-0.2 * way, 0.2 * way];
            let section = CrossSection::default();
            let limb = TaperedCapsule::new(ends[0], ends[1], 0.05, 0.03, Vec3::Z, [section; 2]);
            Part {
                name: name.into(),
                rest: limb.clone(),
                posed: limb,
                softness: 0.0,
                detail: None,
                is_muscle: false,
                continues: false,
                is_secondary: false,
                rooting: Rooting::GoesOn,
            }
        };
        Field::new(vec![limb("along", Vec3::X), limb("across", Vec3::Y)])
    }

    #[test]
    fn fine_pages_are_as_good_as_measured() {
        let clay = Clay::new(cross());
        let voxel = clay.step(1);
        let brick = voxel * SIDE as f32;
        let (mut worst, mut count) = (0.0_f32, 0);
        for (x, y) in (0..24).flat_map(|x| (0..24).map(move |y| (x, y))) {
            let from = Vec3::new(x as f32 * 0.004, y as f32 * 0.004, 1.0);
            let Some(p) = cross().raycast(from, -Vec3::Z) else {
                continue;
            };
            let at = ((p - clay.low) / brick).floor().as_ivec3().to_array();
            let empty = Box::new([f32::MAX; PAGE]);
            let page = true_page(&clay.mold, clay.low, voxel, at, empty);
            for (i, value) in page.iter().enumerate() {
                let node = [i % NODES, i / NODES % NODES, i / NODES / NODES];
                let node = [0, 1, 2].map(|k| (at[k] * SIDE as i32 + node[k] as i32) as f32);
                let exact = clay
                    .mold
                    .distance(clay.low + Vec3::from_array(node) * voxel);
                worst = worst.max((value - exact).abs() / voxel);
            }
            count += 1;
        }
        assert!(count > 100, "{count}");
        assert!(worst < 0.05, "{worst}");
    }
}
