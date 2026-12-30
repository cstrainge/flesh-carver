//! Detail that repeats all over the skin: scales, studs, cobbles, shingles, bark.
//!
//! A [`Hide`] says what the pieces look like on the upper side, the flanks and the
//! underside. [`Pelt::lay`] puts them on a body at rest, in rows across each limb, and ties
//! each one to the bones around it. In a pose they go along with the flesh. Every point of
//! the skin then belongs to the nearest piece, so they always meet edge to edge: they fan
//! out where skin stretches and crowd where it is squeezed.

use std::{
    collections::{HashMap, HashSet},
    f32::consts::TAU,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use glam::{IVec3, Quat, Vec2, Vec3};

use crate::{Anchor, Field, Mask, Part, Shades, Stuff, TaperedCapsule, field::descend, scar::bind};

/// A piece matters up to here, in halves of its size.
const REACH: f32 = 1.6;
/// Without a neighbor, a piece ends here.
const END: f32 = 1.3;
/// Two pieces closer than this, in halves of what both take up, are one too many.
const CROWDED: f32 = 0.62;
/// Skin further than this from a bone, relative to how thick it is, is another limb's.
const FAR: f32 = 3.0;
/// How large the pieces are that fill the gaps which the rows leave, relative to theirs.
const FILLING: f32 = 0.7;
/// Skin this far from the next piece, in halves of its size, needs one of its own.
const GAP: f32 = 1.2;
/// How far up or down from the edge of a zone the skin faces where the next one no longer
/// shows.
const BLENDED: f32 = 0.35;
/// How often a piece at most is moved to get it back onto bent skin.
const RETURNS: usize = 4;
/// Rays around a limb that find its skin.
const SPOKES: usize = 96;
/// More pieces than this are too many to draw.
const MOST: usize = 120_000;
/// The most pieces that are looked at in one place.
pub const MOST_NEAR: usize = 24;
/// With less paint than this, some of the pieces are gone, each at its own amount.
const STRAGGLE: f32 = 0.6;
/// How many pieces deep the edge of a patch is.
const FRINGE: usize = 3;
/// How much of the paint counts at least, however close the edge is.
const NARROW: f32 = 0.55;
/// How small the pieces get where the paint ends, relative to their usual size.
const SMALLEST: f32 = 0.55;
/// How fast the height may change per unit travelled. Steeper edges are drawn less high.
const STEEPEST: f32 = 1.1;
/// The same for one with a ridge, which would be too flat to see.
const STEEPEST_RIDGE: f32 = 2.0;

/// What the pieces of one zone look like.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grain {
    /// How wide a piece is, in meters. 0 leaves the skin bare.
    pub size: f32,
    /// How long it is along the limb, relative to that.
    pub long: f32,
    /// 0 is round, and 1 has corners.
    pub square: f32,
    /// How far they stray from their rows and how much they differ in size.
    pub uneven: f32,
    /// How far each row is shifted against the one before. 0.5 is like bricks.
    pub stagger: f32,
    /// From 0.5 on, each row has as many as the next, so that they line up along the limb
    /// and get narrower where it does. `uneven` then goes for whole lines and rows.
    pub rails: f32,
    /// How broad the groove between them is, from 0 to 1.
    pub gap: f32,
    /// How high they stand, relative to their size.
    pub relief: f32,
    /// How cracked and pitted the pieces themselves are, from 0 to 1.
    pub rough: f32,
    /// From flat on top at 0 to round at 1.
    pub dome: f32,
    /// How high a ridge along the middle is.
    pub ridge: f32,
    /// How narrow that is: a peak as wide as the piece at 0, and at 1 a thin blade that runs
    /// from one end of it to the other.
    pub keel: f32,
    /// How much the far edge is raised, so that each seems to lie over the next.
    pub lean: f32,
    pub color: Vec3,
    /// The color of the marks, and how many of the pieces have it, from 0 to 1.
    pub mark: Vec3,
    pub marks: f32,
    /// How much of a mark is fine specks that get denser, from 0 to 1. At 0 its color is
    /// even, and runs on from one piece to the next.
    pub speckle: f32,
    /// How dark the grooves are, from 0 to 1.
    pub dirt: f32,
    /// How many pieces are not there, from 0 to 1, with bare skin in their place.
    pub missing: f32,
}

impl Default for Grain {
    fn default() -> Self {
        Self {
            size: 0.02,
            long: 1.0,
            square: 0.3,
            uneven: 0.3,
            stagger: 0.5,
            rails: 0.0,
            gap: 0.35,
            relief: 0.12,
            rough: 0.3,
            dome: 0.6,
            ridge: 0.0,
            keel: 0.0,
            lean: 0.0,
            color: Stuff::Scale.standard(),
            mark: Stuff::Mark.standard(),
            marks: 0.0,
            speckle: 0.0,
            dirt: 0.6,
            missing: 0.0,
        }
    }
}

/// Repeating detail on the skin.
#[derive(Clone, Debug, PartialEq)]
pub struct Hide {
    pub name: Arc<str>,
    /// The limbs that wear it. If there are none, all do that have no other.
    pub on: Vec<Arc<str>>,
    /// The [masks](Mask) that it is only worn under. If there are none, it is worn everywhere.
    pub painted: Vec<Arc<str>>,
    /// On the upper side, on the flanks, and on the underside.
    pub zones: [Grain; 3],
    /// Where the upper side ends and where the underside starts: how far up the skin
    /// faces there, from -1 to 1.
    pub edges: [f32; 2],
    /// How large the marks are, in meters, and whether they go around the limb as bands.
    pub mark_size: f32,
    pub bands: f32,
}

impl Default for Hide {
    fn default() -> Self {
        Self {
            name: "hide".into(),
            on: Vec::new(),
            painted: Vec::new(),
            zones: [Grain::default(); 3],
            edges: [0.6, -0.6],
            mark_size: 0.1,
            bands: 0.0,
        }
    }
}

impl Hide {
    /// Whether a part of this name wears it because it is told to.
    fn is_on(&self, part: &str) -> bool {
        self.on.iter().any(|limb| *limb_of(part) == **limb)
    }

    pub(crate) fn problem(&self) -> Option<&'static str> {
        let is_fine = |grain: &Grain| {
            let numbers = [
                grain.size,
                grain.long,
                grain.square,
                grain.uneven,
                grain.stagger,
                grain.rails,
                grain.gap,
                grain.relief,
                grain.rough,
                grain.dome,
                grain.ridge,
                grain.keel,
                grain.lean,
                grain.marks,
                grain.speckle,
                grain.dirt,
                grain.missing,
            ];
            numbers.iter().all(|x| x.is_finite() && *x >= 0.0)
                && grain.color.is_finite()
                && grain.mark.is_finite()
        };
        (!self.zones.iter().all(is_fine)).then_some("every number must be 0 or more")
    }

    /// Which of the zones skin that faces this way is in.
    fn zone(&self, up: f32) -> usize {
        let [upper, under] = self.edges;
        if up > upper {
            0
        } else if up < under {
            2
        } else {
            1
        }
    }

    /// What a piece in a zone is made of where the skin faces this far up. Close to the edge
    /// of the zone it takes after the next one, so that there is no seam. Its size does not,
    /// because it has to fit in its row.
    fn grain(&self, zone: usize, up: f32) -> Grain {
        let own = &self.zones[zone];
        let share = |edge: f32| 0.5 * (1.0 - ease((up - edge).abs() / BLENDED));
        let [upper, under] = self.edges.map(share);
        let (next, share) = match zone {
            0 => (1, upper),
            2 => (1, under),
            _ if upper > under => (0, upper),
            _ => (2, under),
        };
        let next = &self.zones[next];
        // Bare skin has nothing to pass on.
        if next.size <= 0.0 || share <= 0.0 {
            return *own;
        }
        let mix = |a: f32, b: f32| a + (b - a) * share;
        Grain {
            square: mix(own.square, next.square),
            gap: mix(own.gap, next.gap),
            relief: mix(own.relief, next.relief),
            rough: mix(own.rough, next.rough),
            dome: mix(own.dome, next.dome),
            ridge: mix(own.ridge, next.ridge),
            keel: mix(own.keel, next.keel),
            lean: mix(own.lean, next.lean),
            color: own.color.lerp(next.color, share),
            mark: own.mark.lerp(next.mark, share),
            marks: mix(own.marks, next.marks),
            speckle: mix(own.speckle, next.speckle),
            dirt: mix(own.dirt, next.dirt),
            missing: mix(own.missing, next.missing),
            ..*own
        }
    }
}

impl Hide {
    /// The same in some clay, where nobody colored it.
    pub fn in_clay(&self, clay: &Shades) -> Self {
        let mut hide = self.clone();
        for grain in &mut hide.zones {
            grain.color = clay.worn(Stuff::Scale, grain.color);
            grain.mark = clay.worn(Stuff::Mark, grain.mark);
        }
        hide
    }
}

/// The limb that a part belongs to: `leg` for `leg.2`.
fn limb_of(part: &str) -> &str {
    part.split_once(['.', '/']).map_or(part, |(limb, _)| limb)
}

/// How far apart the middles of two pieces are that touch, in the sum of their halves.
const BESIDE: f32 = 1.3;

/// Pieces closer than this overlap, and say little about how the skin stretches.
const CLOSE: f32 = 0.6;

/// Pieces that part by less than this share stay as large as they are.
const SLACK: f32 = 0.03;

/// Pieces lie on top of each other if the middle of one is this far inside of the other, in
/// halves of its size.
const SPACED: f32 = 0.6;

/// How many times further off than at rest a piece can be before it does not count as next to
/// another one anymore.
const APART: f32 = 1.8;

/// The same next to spare pieces.
const FILLED: f32 = 1.2;

/// How far a spare piece may be under the skin to come out, relative to how thick its limb is.
const BLENDS: f32 = 1.2;

/// How much nearer another limb has to be, in meters, for a piece to have gone over to it.
const STRAYED: f32 = 5e-3;
/// The same for a spare piece, which lay in the other limb, relative to how thick its own is.
const EMERGED: f32 = 0.27;
/// How much of its way up a spare piece has to have come for that.
const RISEN: f32 = 0.05;
/// How much of the colors around it a piece takes on that a pose stretches.
const STRETCHED_BLEND: f32 = 0.8;

/// Further than any piece gets lost, in meters, so that spare ones go last.
const SPARE: f32 = 1e3;

/// How many steps a piece takes at most on its way down to a lid.
const LANDING: usize = 40;

/// How well a piece has to face the way that the skin under it does.
const UPRIGHT: f32 = 0.6;
/// The same for a spare piece, which turns to lie flat.
const TIPPED: f32 = -0.3;

/// How much longer or wider a piece can get when the skin under it stretches.
const MOST_GROWN: f32 = 3.0;
/// The same where small ones fill what is left.
const STRETCHED: f32 = 1.2;

/// How large the small pieces are that fill skin which came out bare in a pose, next to those
/// around it, and how high.
const MENDING: [f32; 2] = [0.62, 0.5];
/// How many rounds of them there are at most, each around the ones before, and how many ways
/// each looks for bare skin.
const ROUNDS: usize = 8;
const WAYS: usize = 8;
/// How often their colors are evened out with those around them.
const EVENED: usize = 16;
/// How many there are at most.
const MOST_MENDED: usize = 6000;
/// How far from another piece, in halves of its size, skin counts as bare.
const BARE: f32 = 1.12;
/// How far a new piece keeps its middle from the edge of the others, in halves of its size.
const ROOM: f32 = 0.45;

/// How wide the ridge of a piece is at least, relative to the piece.
const THINNEST: f32 = 0.2;
/// How high the ridge still is close to the ends of a piece where it is thinnest. `field.wgsl` has
/// the same.
const BLADE: f32 = 0.6;

/// How narrow the pieces of a row may get where a zone runs out, relative to how long they are.
const SLIVER: f32 = 0.15;

/// How far skin may rise into a piece that lies in a corner, in halves of its size.
const CORNERED: f32 = 0.22;

/// How small a piece gets to fit into a corner, next to what would fit elsewhere.
const FITTED: [f32; 5] = [1.0, 0.72, 0.52, 0.38, 0.28];

/// One piece on the resting skin.
#[derive(Clone, Debug)]
struct Piece {
    at: Vec3,
    out: Vec3,
    along: Vec3,
    look: Look,
    anchors: Vec<Anchor>,
    /// The pieces next to it.
    beside: Vec<Beside>,
    /// Whether another limb hides it at rest. It shows when that swings away.
    is_spare: bool,
    /// How far below the skin a spare one is at rest.
    sunk: f32,
    /// Whether it only keeps its place free, so that bare skin shows there.
    is_missing: bool,
    /// Others around it are missing on purpose, and nothing grows in their place.
    is_sparse: bool,
    /// Which of the painted hides it is from, counted from 1. 0 for those worn everywhere.
    coat: u32,
}

/// A piece that lies next to another one.
#[derive(Clone, Copy, Debug)]
struct Beside {
    index: u32,
    /// To the left, to the right, behind or ahead, from 0.
    side: u8,
    /// How far off it is that way, at rest.
    away: f32,
}

impl Piece {
    fn tile(&self) -> Tile {
        Tile {
            at: self.at,
            across: self.along.cross(self.out),
            along: self.along,
            out: self.out,
            look: self.look,
            grows: self.coat == 0 && !self.is_sparse,
        }
    }
}

/// What does not change in a pose.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// Half its width and half its length.
    pub half: [f32; 2],
    pub high: f32,
    pub square: f32,
    pub dome: f32,
    pub ridge: f32,
    pub keel: f32,
    pub lean: f32,
    pub gap: f32,
    pub dirt: f32,
    pub rough: f32,
    /// From 0 to 1, to tell its cracks from those of the others.
    pub seed: f32,
    pub color: Vec3,
    /// The color of the spot that it lies in, and how deep in that its middle is, from 0 to 1.
    pub mark: Vec3,
    pub marked: f32,
    /// How much deeper in it is on its side and on its far edge.
    pub run: [f32; 2],
    /// How much of the spot is fine specks.
    pub speckle: f32,
    /// How much of its color shows, from 0 to 1. The bare skin shows through the rest.
    pub solid: f32,
}

impl Look {
    /// How high it stands at a place on it, given in halves of its size: across it and
    /// along it. `edge` is how far that is from the next piece.
    pub fn height(&self, [x, y]: [f32; 2], edge: f32) -> f32 {
        let rise = ease(edge / self.gap);
        let away = (x * x + y * y).min(1.0);
        // Sharp on top. It climbs from the far edge and drops off behind its peak.
        let side = (1.0 - x.abs() / self.crest()).max(0.0);
        let climb = ((1.0 - y) / 1.4).min((1.0 + y) / 0.6).max(0.0);
        let climb = climb + self.blade(1.0 - y.abs()) * (1.0 - climb);
        let keel = side * (0.35 + 0.65 * side) * climb;
        let top = 1.0 - 0.6 * self.dome * away + self.ridge * keel
            - self.lean * 0.45 * (1.0 + y.clamp(-1.0, 1.0))
            - 0.3 * self.rough * self.pits([x, y]);
        self.high * rise * top.max(0.05)
    }

    /// How high a thin ridge is at least, this far from an end of the piece in halves of it.
    fn blade(&self, from_end: f32) -> f32 {
        BLADE * self.keel * (4.0 * from_end).clamp(0.0, 1.0)
    }

    /// How steep it can get. Rays take smaller steps where that is more.
    fn steepest(&self) -> f32 {
        STEEPEST + (STEEPEST_RIDGE - STEEPEST) * self.ridge.clamp(0.0, 1.0)
    }

    /// How wide the ridge is, relative to the piece.
    fn crest(&self) -> f32 {
        1.0 - (1.0 - THINNEST) * self.keel
    }

    /// How deep the cracks and pits in it are at a place, from 0 to 1.
    fn pits(&self, [x, y]: [f32; 2]) -> f32 {
        let turn = 40.0 * self.seed;
        let bend = 0.6 * (3.1 * y + turn).sin();
        let a = (5.3 * x + bend + turn).sin() * (4.1 * y + 0.8 * (2.7 * x + turn).sin()).sin();
        let b = (11.0 * x + 4.0 * y - turn).sin() * (9.0 * y - 5.0 * x + 2.0 * turn).sin();
        0.5 + 0.3 * a + 0.2 * b
    }

    /// How much of a place has the color of the spot. `index` tells pieces apart.
    fn spotted(&self, [x, y]: [f32; 2], index: u32) -> f32 {
        let deep = (self.marked + self.run[0] * x + self.run[1] * y).clamp(0.0, 1.0);
        if deep <= 0.0 {
            return 0.0;
        }
        let long = self.half[1] / self.half[0];
        // Counted from far off, so that no cell is below 0.
        let at = |fine: f32| [fine * x + 64.0, fine * long * y + 64.0];
        let grain = 0.65 * flecks(at(9.0), index) + 0.35 * flecks(at(21.0), index ^ 0x5555);
        let specks = ease((1.2 * deep - 0.1 - grain) / 0.3 + 0.5);
        deep + (specks - deep) * self.speckle
    }

    /// The most that comes to.
    fn highest(&self) -> f32 {
        self.high * (1.0 + self.ridge)
    }

    /// How far a place is from the middle, in halves of its size.
    fn away(&self, [x, y]: [f32; 2]) -> f32 {
        let round = x.hypot(y);
        round + (x.abs().max(y.abs()) - round) * self.square
    }
}

/// All the pieces on a body, tied to its bones.
#[derive(Clone, Debug, Default)]
pub struct Pelt {
    pieces: Vec<Piece>,
    /// The color of skin that no piece is on, if all of the body wears something.
    skin: Option<Vec3>,
    /// The masks that each of the painted hides is worn under.
    masks: Vec<Vec<Arc<str>>>,
}

/// A chain of bones that rows run along.
struct Chain<'a> {
    parts: Vec<&'a Part>,
    /// Its points, how far along each is, and how thick it is there.
    points: Vec<(Vec3, f32, f32)>,
    /// Whether the pieces point back to where it starts.
    is_turned: bool,
}

impl<'a> Chain<'a> {
    fn all(body: &'a Field) -> Vec<Self> {
        let mut chains: Vec<Vec<&Part>> = Vec::new();
        let bones = body.parts().iter().filter(|part| !part.is_muscle);
        for part in bones {
            let goes_on = chains.iter_mut().find(|chain| {
                let last = chain[chain.len() - 1];
                limb_of(&last.name) == limb_of(&part.name)
                    && last.rest.end().distance(part.rest.start()) < 1e-5
            });
            match goes_on {
                Some(chain) => chain.push(part),
                None => chains.push(vec![part]),
            }
        }
        let sizes = chains.iter().map(|parts| {
            let sizes = parts.iter().map(|part| {
                let [a, b] = part.rest.radii();
                part.rest.length() * a.max(b)
            });
            sizes.sum::<f32>()
        });
        let sizes: Vec<f32> = sizes.collect();
        let mut chains: Vec<_> = chains.into_iter().zip(sizes).collect();
        // The body goes first, and what hangs on it fits in around that.
        chains.sort_by(|a, b| b.1.total_cmp(&a.1));
        chains
            .into_iter()
            .map(|(parts, _)| {
                let first = &parts[0].rest;
                let mut points = vec![(first.start(), 0.0, first.radii()[0])];
                let mut far = 0.0;
                for part in &parts {
                    far += part.rest.length();
                    points.push((part.rest.end(), far, part.rest.radii()[1]));
                }
                // A head is as thick as its skin, whatever is inside.
                let last = parts[parts.len() - 1];
                if body.heads().iter().any(|head| head.home == last.name) {
                    let [a, b] = [last.rest.start(), last.rest.end()];
                    let at = points.len() - 2;
                    for (point, t) in points[at..].iter_mut().zip([0.05, 0.9]) {
                        point.2 = point.2.max(width(body, a.lerp(b, t), b - a));
                    }
                }
                let way = points[points.len() - 1].0 - points[0].0;
                // Creatures face along z, and shingles point to the tail.
                let is_level = way.y.abs().max(way.x.abs()) < way.z.abs();
                Self {
                    parts,
                    is_turned: is_level && way.z > 0.0,
                    points,
                }
            })
            .collect()
    }

    fn length(&self) -> f32 {
        self.points[self.points.len() - 1].1
    }

    /// The bone at a place along it.
    fn bone(&self, s: f32) -> usize {
        let ends = self.points[1..].iter().position(|point| s < point.1);
        ends.unwrap_or(self.parts.len() - 1)
    }

    fn way(&self, bone: usize) -> Vec3 {
        let [_, way, _] = self.parts[bone].rest.frame();
        way
    }

    fn radius(&self, s: f32) -> f32 {
        let s = s.clamp(0.0, self.length());
        let i = self.bone(s);
        let ((_, from, r0), (_, to, r1)) = (self.points[i], self.points[i + 1]);
        r0 + (r1 - r0) * (s - from) / (to - from).max(1e-6)
    }

    /// Where a row starts out from, and which way the limb goes there. Around a bend that
    /// turns slowly, so that rows do not run into each other. Past its ends the way leans
    /// over, `tilt` says how far.
    fn station(&self, s: f32) -> (Vec3, Vec3, f32) {
        let length = self.length();
        let inside = s.clamp(0.0, length);
        let i = self.bone(inside);
        let ((a, from, r0), (b, to, r1)) = (self.points[i], self.points[i + 1]);
        let t = (inside - from) / (to - from).max(1e-6);
        let radius = r0 + (r1 - r0) * t;
        let mut way = self.way(i);
        let near = |distance: f32| 0.5 * (1.0 - distance / radius.max(1e-6)).clamp(0.0, 1.0);
        if i > 0 {
            way = way.lerp(self.way(i - 1), near(inside - from));
        }
        if i + 1 < self.parts.len() {
            way = way.lerp(self.way(i + 1), near(to - inside));
        }
        let tilt = ((s - inside) / radius.max(1e-6)).clamp(-1.4, 1.4);
        (a.lerp(b, t), way.normalize_or(self.way(i)), tilt)
    }

    /// Where it goes next to a place.
    fn way_at(&self, p: Vec3) -> Vec3 {
        self.station(s_of(self, p)).1
    }
}

/// Where the skin is all around a limb at one place along it.
struct Ring {
    points: Vec<Vec3>,
    /// How thick the limb is there.
    radius: f32,
    /// How far up the skin faces at each.
    ups: Vec<f32>,
    way: Vec3,
}

impl Ring {
    /// Starts at the top, or at the front if the limb is upright, and goes the same way
    /// around on both sides of the body.
    fn new(body: &Field, chain: &Chain, s: f32) -> Option<Self> {
        let (from, way, tilt) = chain.station(s);
        let radius = chain.radius(s);
        if body.bare_skin(from) >= 0.0 {
            return None;
        }
        let square = |v: Vec3| (v - way * v.dot(way)).try_normalize();
        let up = if way.y.abs() < 0.8 { Vec3::Y } else { Vec3::Z };
        let up = square(up)?;
        let turn = if from.x < -1e-4 { -1.0 } else { 1.0 };
        // Which way is around is the same in a mirror.
        let mut side = way.cross(up);
        if side.x < 0.0 {
            side = -side;
        }
        let side = side * turn;
        let points = (0..SPOKES).map(|k| {
            let (sin, cos) = (TAU * k as f32 / SPOKES as f32).sin_cos();
            let ray = (up * cos + side * sin) * tilt.cos() + way * tilt.sin();
            leave(body, from, ray, FAR * radius)
        });
        let points: Vec<Vec3> = points.collect();
        let outward = |k: usize| {
            let [a, b] = [k + SPOKES - 2, k + 2].map(|k| points[k % SPOKES]);
            let out = (b - a).cross(way).normalize_or_zero();
            let out = if out.dot(points[k] - from) < 0.0 {
                -out
            } else {
                out
            };
            (out * tilt.cos() + way * tilt.sin()).y
        };
        let ups = (0..SPOKES).map(outward).collect();
        Some(Self {
            points,
            radius,
            ups,
            way,
        })
    }

    /// The ring part of the way from this one to the next.
    fn between(&self, next: &Self, t: f32) -> Self {
        let points = self.points.iter().zip(&next.points);
        let ups = self.ups.iter().zip(&next.ups);
        Self {
            points: points.map(|(a, b)| a.lerp(*b, t)).collect(),
            radius: self.radius,
            ups: ups.map(|(a, b)| a + (b - a) * t).collect(),
            way: self.way.lerp(next.way, t).normalize_or(self.way),
        }
    }

    /// The stretches of it that are in a zone, from one spoke to another. One that goes all
    /// the way around ends a whole round after it starts.
    fn stretches(&self, hide: &Hide, zone: usize) -> Vec<[usize; 2]> {
        let is_in = |k: usize| hide.zone(self.ups[k % SPOKES]) == zone;
        let Some(first) = (0..SPOKES).find(|k| !is_in(*k)) else {
            return vec![[0, SPOKES]];
        };
        let mut stretches: Vec<[usize; 2]> = Vec::new();
        for k in first..first + SPOKES {
            if !is_in(k) {
                continue;
            }
            match stretches.last_mut() {
                Some([_, end]) if *end == k => *end = k + 1,
                _ => stretches.push([k, k + 1]),
            }
        }
        stretches
    }

    /// Splits a stretch into pieces about this wide: how many there are, how wide they
    /// really are, and where the middle of each is. `count` is how many there have to be.
    fn split(
        &self,
        [from, to]: [usize; 2],
        size: f32,
        shift: f32,
        count: Option<f32>,
    ) -> (f32, Vec<Vec3>) {
        let point = |k: usize| self.points[k % SPOKES];
        let mut far = vec![0.0];
        for k in from..to {
            far.push(far[k - from] + point(k).distance(point(k + 1)));
        }
        let whole = far[far.len() - 1];
        let is_round = to - from == SPOKES;
        let count = count.unwrap_or_else(|| (whole / size).round().max(1.0));
        let width = whole / count;
        let shift = if is_round { shift } else { 0.0 };
        // Shifted rows end in halves, so they get one more.
        let is_shifted = !is_round && shift > 0.0;
        let count = count as usize + usize::from(is_shifted);
        let middles = (0..count).map(|i| {
            let at = (i as f32 + 0.5 + shift) * width % whole.max(1e-9);
            let k = far.partition_point(|x| *x <= at).clamp(1, far.len() - 1);
            let t = (at - far[k - 1]) / (far[k] - far[k - 1]).max(1e-9);
            point(from + k - 1).lerp(point(from + k), t)
        });
        (width, middles.collect())
    }
}

/// Where a ray from inside the body first comes out of the skin, or where it is `far` away.
fn leave(body: &Field, from: Vec3, ray: Vec3, far: f32) -> Vec3 {
    let deep = |t: f32| -body.bare_skin(from + ray * t);
    let (mut inside, mut before) = (0.0, deep(0.0));
    while inside < far {
        // Going a bit too far does no harm, since the way back is short.
        let next = inside + before.max(1e-3);
        let after = deep(next);
        if after > 0.0 {
            (inside, before) = (next, after);
            continue;
        }
        let (mut outside, mut beyond) = (next, after);
        for _ in 0..4 {
            let share = (before / (before - beyond)).clamp(0.1, 0.9);
            let t = inside + (outside - inside) * share;
            let here = deep(t);
            if here > 0.0 {
                (inside, before) = (t, here);
            } else {
                (outside, beyond) = (t, here);
            }
        }
        let share = before / (before - beyond).max(1e-12);
        return from + ray * (inside + (outside - inside) * share);
    }
    from + ray * far
}

/// How far the skin is from a point on a line through a limb, on average.
fn width(body: &Field, from: Vec3, line: Vec3) -> f32 {
    const RAYS: usize = 8;
    let (a, b) = line.normalize_or(Vec3::Z).any_orthonormal_pair();
    let rays = (0..RAYS).map(|k| Vec2::from_angle(TAU * k as f32 / RAYS as f32));
    let far =
        rays.map(|ray| leave(body, from, a * ray.x + b * ray.y, line.length()).distance(from));
    far.sum::<f32>() / RAYS as f32
}

/// Finds what is close to a point without looking at everything.
struct Neighbors {
    cell: f32,
    cells: HashMap<[i32; 3], Vec<u32>>,
}

impl Neighbors {
    fn key(&self, p: Vec3) -> [i32; 3] {
        (p / self.cell).floor().as_ivec3().to_array()
    }

    /// Whether a piece at `at` would lie on one that is there already.
    fn is_crowded(
        &self,
        pieces: &[Piece],
        at: Vec3,
        out: Vec3,
        along: Vec3,
        half: [f32; 2],
    ) -> bool {
        // The largest so far may be larger than this one.
        let largest = self.cell;
        let reach = (largest / self.cell).ceil() as i32;
        let [x, y, z] = self.key(at);
        let across = along.cross(out);
        let mut near = (-reach..=reach).flat_map(|i| {
            (-reach..=reach).flat_map(move |j| (-reach..=reach).map(move |k| [x + i, y + j, z + k]))
        });
        near.any(|key| {
            let here = self.cells.get(&key).into_iter().flatten();
            let mut here = here.map(|i| &pieces[*i as usize]);
            here.any(|piece| {
                let from = at - piece.at;
                if piece.out.dot(out) < 0.0 {
                    return false;
                }
                let [a, b] = [across, along].map(|way| from.dot(way).abs());
                let room = [0, 1].map(|i| CROWDED * (half[i] + piece.look.half[i]));
                a < room[0] && b < room[1]
            })
        })
    }

    /// Whether there is a piece on a place.
    fn is_covered(&self, pieces: &[Piece], p: Vec3) -> bool {
        let [x, y, z] = self.key(p);
        let near = (-1..=1).flat_map(|i| (-1..=1).map(move |j| [x + i, y + j]));
        let mut near = near.flat_map(|[x, y]| (-1..=1).map(move |k| [x, y, z + k]));
        near.any(|key| {
            let here = self.cells.get(&key).into_iter().flatten();
            let mut here = here.map(|i| &pieces[*i as usize]);
            here.any(|piece| piece.tile().reaches(p) < GAP)
        })
    }

    /// The pieces that touch one.
    fn beside(&self, pieces: &[Piece], index: usize) -> Vec<Beside> {
        let piece = &pieces[index];
        let tile = piece.tile();
        let [x, y, z] = self.key(piece.at);
        let near = (-1..=1).flat_map(|i| (-1..=1).map(move |j| [x + i, y + j]));
        let near = near.flat_map(|[x, y]| (-1..=1).map(move |k| [x, y, z + k]));
        let here = near.flat_map(|key| self.cells.get(&key).into_iter().flatten());
        here.filter(|i| **i as usize != index)
            .filter_map(|i| {
                let other = &pieces[*i as usize];
                let from = other.at - piece.at;
                let away = [tile.across, tile.along].map(|way| from.dot(way));
                let [a, b] =
                    [0, 1].map(|k| away[k].abs() / (piece.look.half[k] + other.look.half[k]));
                let axis = usize::from(b > a);
                let is_near = (CLOSE..BESIDE).contains(&a.max(b));
                (is_near && other.out.dot(piece.out) > 0.0).then_some(Beside {
                    index: *i,
                    side: 2 * axis as u8 + u8::from(away[axis] > 0.0),
                    away: away[axis].abs(),
                })
            })
            .collect()
    }

    fn add(&mut self, index: usize, at: Vec3) {
        let key = self.key(at);
        self.cells.entry(key).or_default().push(index as u32);
    }
}

impl Pelt {
    /// Covers a body, which has to be at rest and without a pelt. `None` if there is
    /// nothing to lay. What is only worn under paint is everywhere until
    /// [`painted`](Self::painted) takes away the rest.
    pub fn lay(body: &Field, hides: &[Hide]) -> Option<Self> {
        let (painted, whole): (Vec<Hide>, Vec<Hide>) = hides
            .iter()
            .cloned()
            .partition(|hide| !hide.painted.is_empty());
        let mut pelt = Self::lay_coat(body, &whole, MOST).unwrap_or_default();
        for (coat, hide) in (1..).zip(&painted) {
            let room = MOST.saturating_sub(pelt.pieces.len());
            let first = pelt.pieces.len() as u32;
            let coated = Self::lay_coat(body, std::slice::from_ref(hide), room);
            for mut piece in coated.into_iter().flat_map(|coated| coated.pieces) {
                piece.coat = coat;
                for beside in &mut piece.beside {
                    beside.index += first;
                }
                pelt.pieces.push(piece);
            }
            pelt.masks.push(hide.painted.clone());
        }
        (!pelt.pieces.is_empty() || pelt.skin.is_some()).then_some(pelt)
    }

    /// The masks that it has to know to be [`painted`](Self::painted).
    pub fn masks(&self) -> impl Iterator<Item = &Arc<str>> {
        self.masks.iter().flatten()
    }

    /// The same with the painted hides only where these masks have paint. Where that gets
    /// thin, so do they: pieces are smaller, flatter and paler there, and more and more are
    /// missing.
    pub fn painted(&self, masks: &[Mask]) -> Self {
        let paint = spread(&self.pieces, |piece| {
            let paint = |coat: &Vec<Arc<str>>| {
                let masks = masks.iter().filter(|mask| coat.contains(mask.name()));
                let skins = masks.filter_map(|mask| mask.clay(None));
                skins
                    .map(|clay| clay.paint_at(piece.at))
                    .fold(0.0, f32::max)
            };
            match piece.coat.checked_sub(1) {
                Some(coat) => {
                    // Where patches meet, the one with more paint gets the place.
                    let coat = coat as usize;
                    let own = paint(&self.masks[coat]);
                    let is_beaten = self.masks.iter().enumerate().any(|(i, other)| {
                        let other = if i == coat { 0.0 } else { paint(other) };
                        other > own || (other == own && i > coat)
                    });
                    if is_beaten { 0.0 } else { own }
                }
                // What is painted on goes on top.
                None => {
                    let most = self.masks.iter().map(paint).fold(0.0, f32::max);
                    f32::from(most < 0.5)
                }
            }
        });
        // A brush ends within a scale or two, which looks cut off. So the pieces next to the
        // edge get thin as well, but a narrow stroke keeps most of its own.
        let all: Vec<usize> = (0..paint.len()).collect();
        let mut soft = paint.clone();
        for _ in 0..FRINGE {
            soft = spread(&all, |i| {
                let beside = &self.pieces[*i].beside;
                let around = beside.iter().map(|beside| soft[beside.index as usize]);
                (soft[*i] + around.sum::<f32>()) / (1 + beside.len()) as f32
            });
        }
        let paint = spread(&all, |i| {
            let (piece, paint, soft) = (&self.pieces[*i], paint[*i], soft[*i]);
            if piece.coat == 0 {
                return paint;
            }
            let paint = paint.min(soft).max(NARROW * paint);
            ease((paint - STRAGGLE * piece.look.seed) / (1.0 - STRAGGLE))
        });
        let is_left = |paint: f32| paint > 0.1;
        // Next to other pieces, bare skin that shows through would be a seam.
        let fades = self.skin.is_none() && self.pieces.iter().all(|piece| piece.coat > 0);
        let mut places = vec![None; paint.len()];
        let left = paint
            .iter()
            .enumerate()
            .filter(|(_, paint)| is_left(**paint));
        for (to, (from, _)) in left.enumerate() {
            places[from] = Some(to as u32);
        }
        let pieces = self.pieces.iter().zip(&paint);
        let pieces = pieces.filter(|(_, paint)| is_left(**paint));
        let pieces = pieces.map(|(piece, paint)| {
            let mut piece = piece.clone();
            piece.look.high *= paint;
            if fades {
                piece.look.solid = ease((paint - 0.1) / 0.9);
            }
            let size = SMALLEST + (1.0 - SMALLEST) * paint;
            piece.look.half = piece.look.half.map(|half| half * size);
            // Those that are gone left bare skin on purpose, and nothing grows to cover that.
            piece.beside.retain_mut(|beside| {
                let place = places[beside.index as usize];
                beside.index = place.unwrap_or_default();
                place.is_some()
            });
            piece
        });
        Self {
            pieces: pieces.collect(),
            skin: self.skin,
            masks: self.masks.clone(),
        }
    }

    /// Covers a body with hides that are all worn everywhere, with no more than `most` pieces.
    fn lay_coat(body: &Field, hides: &[Hide], most: usize) -> Option<Self> {
        // Thin skin is slow to measure, and too thin to carry anything. Where a mouth or an eye
        // opens, the pieces lie as if it did not.
        let body = body.without_webs(|_| true).without_openings();
        let body = body.with_shortcuts();
        let wears = |part: &str| {
            let own = hides.iter().find(|hide| hide.is_on(part));
            own.or_else(|| hides.iter().find(|hide| hide.on.is_empty()))
        };
        let grains = hides.iter().flat_map(|hide| hide.zones);
        let largest = grains
            .map(|grain| grain.size * grain.long.max(1.0))
            .fold(0.0, f32::max);
        if largest <= 0.0 {
            return None;
        }
        let mut near = Neighbors {
            cell: largest,
            cells: HashMap::new(),
        };
        let mut pieces: Vec<Piece> = Vec::new();
        let chains = Chain::all(&body);
        let mut coverings: Vec<Covering> = Vec::new();
        for chain in &chains {
            if let Some(hide) = wears(&chain.parts[0].name) {
                coverings.push(Covering::new(&body, chain, hide));
            }
        }
        for covering in &coverings {
            for piece in covering.rows() {
                let Piece {
                    at,
                    out,
                    along,
                    look,
                    ..
                } = &piece;
                if pieces.len() < most && !near.is_crowded(&pieces, *at, *out, *along, look.half) {
                    near.add(pieces.len(), *at);
                    pieces.push(piece);
                }
            }
        }
        // First each limb by itself, and then what is left between them.
        for is_own in [true, false] {
            for covering in &coverings {
                for (seed, at, way, radius) in &covering.skin {
                    if pieces.len() >= most
                        || near.is_covered(&pieces, *at)
                        || (is_own && !covering.owns(*at))
                    {
                        continue;
                    }
                    let at = &descend(*at, |p| body.bare_skin(p));
                    if body.bare_skin(*at).abs() > 1e-3 || near.is_covered(&pieces, *at) {
                        continue;
                    }
                    // What is closest there, even if the rays of another limb came by first.
                    let owner = coverings.iter().find(|other| other.owns(*at));
                    let (covering, way) = match owner.filter(|_| !is_own) {
                        Some(owner) => (owner, owner.chain.way_at(*at)),
                        None => (covering, *way),
                    };
                    // In a fold, the skin faces elsewhere than the limb does around there.
                    let zone = covering.hide.zone(body_normal(&body, *at).y);
                    let grain = &covering.hide.zones[zone];
                    // Thin limbs take smaller ones.
                    let size = [grain.size, grain.size * grain.long]
                        .map(|side| FILLING * side.min(1.2 * radius));
                    let mut fitted = FITTED.iter().map(|by| {
                        let size = size.map(|side| side * by);
                        covering.piece(*at, way, zone, size, *seed, 0.0)
                    });
                    let piece =
                        fitted.find_map(|piece| piece.filter(|piece| covering.lies_free(piece)));
                    if let Some(piece) = piece.filter(|_| size[1] > 5e-4) {
                        near.add(pieces.len(), piece.at);
                        pieces.push(piece);
                    }
                }
            }
        }
        if pieces.iter().any(|piece| piece.is_missing) {
            pieces.retain(|piece| !piece.is_missing);
            near.cells.clear();
            for (i, piece) in pieces.iter().enumerate() {
                near.add(i, piece.at);
            }
        }
        let bound = spread(&pieces, |piece| bind(&body, piece.at));
        for (piece, anchors) in pieces.iter_mut().zip(bound) {
            piece.anchors = anchors;
        }
        let all: Vec<usize> = (0..pieces.len()).collect();
        let beside = spread(&all, |i| near.beside(&pieces, *i));
        for (piece, beside) in pieces.iter_mut().zip(beside) {
            piece.beside = beside;
        }
        pieces.extend(spares(
            &body,
            &chains,
            wears,
            most.saturating_sub(pieces.len()),
        ));
        let whole = hides.iter().find(|hide| hide.on.is_empty());
        let skin = whole.map(|hide| {
            let grain = hide.zones[1];
            grain.color * (1.0 - 0.6 * grain.dirt)
        });
        Some(Self {
            pieces,
            skin,
            masks: Vec::new(),
        })
    }

    /// How many pieces there are.
    pub fn count(&self) -> usize {
        self.pieces.len()
    }

    /// The pieces where the bones of `body` put them.
    pub(crate) fn posed(&self, body: &Field) -> PosedPelt {
        let whole = body;
        let clay = body.coat().map(|coat| coat.clay().clone());
        let open = body.without_openings();
        let mut body = open.with_jaws_at_rest();
        // It looks at where the jaws are.
        body.set_clay(clay);
        // Thousands of pieces look for the skin, most of them close to each other.
        let [whole, open, body] = [whole.clone(), open, body].map(Field::with_shortcuts);
        let [whole, open, body] = [&whole, &open, &body];
        let parts: HashMap<&str, &Part> = body
            .parts()
            .iter()
            .filter(|part| !part.is_muscle)
            .map(|part| (&*part.name, part))
            .collect();
        let pieces = spread(&self.pieces, |piece| {
            let mut at = Vec3::ZERO;
            let (mut out, mut along, mut total) = (Vec3::ZERO, Vec3::ZERO, 0.0);
            for anchor in &piece.anchors {
                let Some(part) = parts.get(&*anchor.bone) else {
                    continue;
                };
                at += part.posed.point(anchor.coords) * anchor.weight;
                out += turned(&part.rest, &part.posed, piece.out) * anchor.weight;
                along += turned(&part.rest, &part.posed, piece.along) * anchor.weight;
                total += anchor.weight;
            }
            let mut out = out.try_normalize()?;
            let mut along = (along - out * along.dot(out)).try_normalize()?;
            if total <= 0.0 {
                return None;
            }
            let mut at = at / total;
            let upright = out;
            let deep = body.bare_skin(at);
            let [wide, long] = piece.look.half;
            if piece.is_spare {
                // Skin that blends into another limb is higher than each of them alone.
                let bones = piece.anchors.iter().filter_map(|to| parts.get(&*to.bone));
                let thick = bones.map(|part| part.rest.radii()[0].max(part.rest.radii()[1]));
                let blend = BLENDS * thick.fold(0.0, f32::max);
                if deep.abs() > blend.max(1.5 * wide.max(long)) {
                    return None;
                }
            }
            // Spare ones only take the room that the others leave.
            let lost = deep.abs() + if piece.is_spare { SPARE } else { 0.0 };
            settle(body, &mut at, &mut out, &mut along, &piece.look);
            // Where a crease opens, some of what lay in it has no skin left to lie on.
            let normal = body_normal(body, at);
            if normal.dot(upright) < UPRIGHT {
                if !piece.is_spare || normal.dot(upright) < TIPPED {
                    return None;
                }
                // What lay deep in another limb comes out where the two blend, and the skin
                // there faces neither way.
                out = normal;
                along = (along - out * along.dot(out)).try_normalize()?;
            }
            // Nor does it go over to a limb that swung up to it.
            if strays(piece, body, at, deep) {
                return None;
            }
            let (to, turn) = open.opened(at);
            // Jaws take what is on them along, and the throat stretches between.
            if to != at {
                at = to;
                [out, along] = [out, along].map(|way| turn * way);
                settle(open, &mut at, &mut out, &mut along, &piece.look);
            }
            if let Some(lid) = onto_lids(whole, at, out) {
                [at, out] = lid;
                along = (along - out * along.dot(out)).try_normalize()?;
            }
            let tile = Tile {
                at,
                across: along.cross(out),
                along,
                out,
                look: piece.look,
                grows: piece.coat == 0 && !piece.is_sparse && self.skin.is_some(),
            };
            Some((tile, lost))
        });
        let pieces = spaced(&self.pieces, self.without_strays(pieces));
        let spares = self.pieces.iter().zip(&pieces);
        let spares = spares.filter(|(piece, _)| piece.is_spare);
        let spares: Vec<Tile> = spares.filter_map(|(_, tile)| *tile).collect();
        // Pieces grow where the skin stretches, or it would show bald between them.
        let all: Vec<usize> = (0..pieces.len()).collect();
        let grown = spread(&all, |i| {
            let mut tile = pieces[*i]?;
            // As long as one of those on a side stays close, there is no gap to close.
            let mut grow = [f32::INFINITY; 4];
            for beside in &self.pieces[*i].beside {
                let side = usize::from(beside.side);
                let Some(other) = &pieces[beside.index as usize] else {
                    // It is gone, and this one takes over what was its half of the way.
                    grow[side] = grow[side].min(2.0);
                    continue;
                };
                let away = (other.at - tile.at).dot([tile.across, tile.along][side / 2]);
                let away = if side % 2 == 0 { -away } else { away };
                grow[side] = grow[side].min(away / beside.away.max(1e-6) - SLACK);
            }
            // Where spare ones came out, those fill it.
            let around = MOST_GROWN * tile.look.half[0].max(tile.look.half[1]);
            let is_filled = |spare: &Tile| spare.at.distance_squared(tile.at) < around * around;
            let near_spares = spares.iter().any(is_filled);
            let most = match (near_spares, self.skin) {
                (true, _) => FILLED,
                (false, Some(_)) => STRETCHED,
                (false, None) => MOST_GROWN,
            };
            // Where that is not enough, small ones grow out from here.
            let is_torn = grow.iter().any(|by| by.is_finite() && *by > most);
            let is_torn = tile.grows && (is_torn || near_spares);
            let grow = grow.map(|by| match by.is_finite() {
                true => by.clamp(1.0, most) - 1.0,
                false => 0.0,
            });
            // Only toward the gap, so that it stays off those on the other side.
            let [wide, long] = tile.look.half;
            tile.at += tile.across * (0.5 * wide * (grow[1] - grow[0]))
                + tile.along * (0.5 * long * (grow[3] - grow[2]));
            tile.look.half = [
                wide * (1.0 + 0.5 * (grow[0] + grow[1])),
                long * (1.0 + 0.5 * (grow[2] + grow[3])),
            ];
            Some((tile, is_torn))
        });
        let mut torn = Vec::new();
        let mut tiles = Vec::with_capacity(grown.len());
        let mut out: Vec<Tile> = Vec::new();
        for (piece, grown) in self.pieces.iter().zip(grown) {
            let Some((mut tile, is_torn)) = grown else {
                continue;
            };
            // What comes out from under a limb has the color of a place far from here.
            if piece.is_spare && tile.grows {
                tile.look.run = [0.0; 2];
                out.push(tile);
                continue;
            }
            if is_torn {
                torn.push(tiles.len());
            }
            tiles.push(tile);
        }
        let first = tiles.len();
        torn.extend(first..first + out.len());
        tiles.extend(out);
        mend(whole, open, &mut tiles, torn, first);
        PosedPelt::new(tiles, self.skin)
    }
}

impl Pelt {
    /// Leaves out what the bones took far away from the skin, and what came back to it apart
    /// from the pieces that it lay next to.
    fn without_strays(&self, pieces: Vec<Option<(Tile, f32)>>) -> Vec<Option<(Tile, f32)>> {
        let all: Vec<usize> = (0..pieces.len()).collect();
        spread(&all, |i| {
            let (tile, lost) = pieces[*i]?;
            let [wide, long] = tile.look.half;
            let own = &self.pieces[*i];
            let is_apart = |beside: &&Beside| {
                let j = beside.index as usize;
                let away = own.at.distance(self.pieces[j].at);
                pieces[j].is_none_or(|(other, _)| other.at.distance(tile.at) > APART * away)
            };
            let apart = own.beside.iter().filter(is_apart).count();
            let is_stray = lost > wide.max(long) && 3 * apart > own.beside.len();
            (!is_stray).then_some((tile, lost))
        })
    }
}

/// Whether a place in a pose clearly belongs to another limb than the bones that hold a piece
/// there, which it did not at rest. Spare ones lay in another limb from the start.
fn strays(piece: &Piece, body: &Field, at: Vec3, deep: f32) -> bool {
    let anchors = &piece.anchors;
    let holds = |part: &Part| {
        let mut own = anchors.iter().map(|anchor| limb_of(&anchor.bone));
        own.any(|limb| limb == limb_of(&part.name))
    };
    let (mut own, mut other) = ([f32::INFINITY; 2], [f32::INFINITY; 2]);
    let Some(rest) = anchors
        .iter()
        .max_by(|a, b| a.weight.total_cmp(&b.weight))
        .and_then(|anchor| {
            body.part(&anchor.bone)
                .map(|part| part.rest.point(anchor.coords))
        })
    else {
        return false;
    };
    for part in body.parts().iter().filter(|part| !part.is_muscle) {
        let away = [
            part.rest.distance(rest).value,
            part.posed.distance(at).value,
        ];
        let nearest = if holds(part) { &mut own } else { &mut other };
        *nearest = [nearest[0].min(away[0]), nearest[1].min(away[1])];
    }
    if piece.is_spare {
        let own_parts = body
            .parts()
            .iter()
            .filter(|part| !part.is_muscle && holds(part));
        let thick = own_parts.map(|part| part.rest.radii()[0].max(part.rest.radii()[1]));
        // Only what comes up out of the other limb, or it fills gaps in what that one wears.
        let room = match deep + piece.sunk > RISEN * piece.sunk {
            true => EMERGED * thick.fold(0.0, f32::max),
            false => STRAYED,
        };
        return own[1] > other[1] + room;
    }
    own[0] <= other[0] && own[1] > other[1] + STRAYED
}

/// Pieces for the skin that each limb has where another one hides it at rest, up to `most`.
fn spares<'a>(
    body: &Field,
    chains: &[Chain],
    wears: impl Fn(&str) -> Option<&'a Hide>,
    most: usize,
) -> Vec<Piece> {
    let mut spares = Vec::new();
    for chain in chains {
        let is_head = |part: &&Part| body.heads().iter().any(|head| head.home == part.name);
        let Some(hide) = wears(&chain.parts[0].name).filter(|_| !chain.parts.iter().any(is_head))
        else {
            continue;
        };
        // The limb as if nothing else were there.
        let alone = Field::new(chain.parts.iter().map(|part| (*part).clone()).collect());
        let covering = Covering::new(&alone, chain, hide);
        let rows = covering.rows();
        let hidden = spread(&rows, |piece| {
            let sunk = -body.bare_skin(piece.at);
            let is_hidden = sunk > 0.1 * piece.look.half[0];
            (is_hidden && !piece.is_missing).then(|| Piece {
                anchors: bind(&alone, piece.at),
                is_spare: true,
                sunk,
                ..piece.clone()
            })
        });
        spares.extend(hidden.into_iter().flatten());
    }
    spares.truncate(most);
    spares
}

/// Leaves out what ends up on top of others, such as where a joint folds or where skin comes
/// out of a crease. What had to go furthest to get to the skin, the second number, goes first.
fn spaced(own: &[Piece], pieces: Vec<Option<(Tile, f32)>>) -> Vec<Option<Tile>> {
    let mut order: Vec<usize> = (0..pieces.len()).collect();
    let lost = |i: usize| pieces[i].map_or(f32::INFINITY, |(_, lost)| lost);
    order.sort_by(|a, b| lost(*a).total_cmp(&lost(*b)).then(a.cmp(b)));
    let size = |(tile, _): &(Tile, f32)| tile.look.half[0].min(tile.look.half[1]);
    let mut sizes: Vec<f32> = pieces.iter().flatten().map(size).collect();
    sizes.sort_by(f32::total_cmp);
    let cell = 2.0 * sizes.get(sizes.len() / 2).copied().unwrap_or(1.0).max(1e-4);
    let mut cells: HashMap<[i32; 3], Vec<u32>> = HashMap::new();
    let mut kept = vec![None; pieces.len()];
    for i in order {
        let Some((tile, _)) = pieces[i] else {
            continue;
        };
        let around = BARE * tile.look.half[0].max(tile.look.half[1]);
        let [from, to] =
            [tile.at - around, tile.at + around].map(|p| (p / cell).floor().as_ivec3());
        let keys = (from.x..=to.x).flat_map(|x| {
            (from.y..=to.y).flat_map(move |y| (from.z..=to.z).map(move |z| [x, y, z]))
        });
        let is_on = |a: &Tile, b: &Tile| a.out.dot(b.out) > 0.0 && a.reaches(b.at) < SPACED;
        let mut near = keys.clone().filter_map(|key| cells.get(&key)).flatten();
        // Spare ones only go where the skin is bare, and not on a seam. In a painted patch
        // the seams would show the skin.
        let is_filler = lost(i) >= SPARE && own[i].coat == 0;
        let is_covered = |other: &Tile| {
            is_filler && other.out.dot(tile.out) > 0.0 && other.reaches(tile.at) < BARE
        };
        if near.any(|j| {
            let other: &Option<Tile> = &kept[*j as usize];
            other.is_some_and(|other| {
                is_on(&other, &tile) || is_on(&tile, &other) || is_covered(&other)
            })
        }) {
            continue;
        }
        kept[i] = Some(tile);
        for key in keys {
            cells.entry(key).or_default().push(i as u32);
        }
    }
    kept
}

/// Grows small pieces over skin that came out bare in a pose, from the edge of what is
/// around it inward. `torn` are the pieces at such an edge. Those from `strange` on take the
/// colors of what is around them, like the new ones.
fn mend(whole: &Field, open: &Field, tiles: &mut Vec<Tile>, mut torn: Vec<usize>, strange: usize) {
    let stretched: Vec<usize> = torn.iter().copied().filter(|i| *i < strange).collect();
    if torn.is_empty() {
        return;
    }
    let size = |tile: &Tile| tile.look.half[0].max(tile.look.half[1]);
    let largest = tiles.iter().map(size).fold(1e-4, f32::max);
    let mut sizes: Vec<f32> = torn.iter().map(|i| size(&tiles[*i])).collect();
    sizes.sort_by(f32::total_cmp);
    let cell = 2.0 * sizes[sizes.len() / 2];
    let key = |p: Vec3| (p / cell).floor().as_ivec3();
    let mut cells: HashMap<IVec3, Vec<u32>> = HashMap::new();
    let add = |cells: &mut HashMap<IVec3, Vec<u32>>, i: usize, tile: &Tile| {
        let around = tile.look.half[0].hypot(tile.look.half[1]) + ROOM * 0.5 * cell;
        let [from, to] = [tile.at - around, tile.at + around].map(key);
        for x in from.x..=to.x {
            for y in from.y..=to.y {
                for z in from.z..=to.z {
                    let list = cells.entry(IVec3::new(x, y, z)).or_default();
                    list.push(i as u32);
                }
            }
        }
    };
    // Only what is close to a tear matters.
    let mut near_torn: HashSet<IVec3> = HashSet::new();
    let block = 4.0 * largest;
    for i in &torn {
        let at = (tiles[*i].at / block).floor().as_ivec3();
        for k in 0..27 {
            near_torn.insert(at + IVec3::new(k % 3 - 1, k / 3 % 3 - 1, k / 9 - 1));
        }
    }
    for (i, tile) in tiles.iter().enumerate() {
        if near_torn.contains(&(tile.at / block).floor().as_ivec3()) {
            add(&mut cells, i, tile);
        }
    }
    // Whether a piece this large has room here.
    let is_bare =
        |cells: &HashMap<IVec3, Vec<u32>>, tiles: &[Tile], p: Vec3, out: Vec3, half: f32| {
            let mut here = cells.get(&key(p)).into_iter().flatten();
            here.all(|i| {
                let tile = &tiles[*i as usize];
                let room = ROOM * half / tile.look.half[0].min(tile.look.half[1]);
                tile.out.dot(out) < 0.0 || tile.reaches(p) > 1.0 + room
            })
        };
    let first = tiles.len();
    let own: HashMap<usize, f32> = torn
        .iter()
        .map(|i| (*i, tiles[*i].look.half[0].min(tiles[*i].look.half[1])))
        .collect();
    for round in 0..ROUNDS {
        let found = spread(&torn, |i| {
            let tile = &tiles[*i];
            let mut found: Vec<Tile> = Vec::new();
            let [wide, long] = tile.look.half;
            // Those that are small already do not get any smaller.
            let share = if round == 0 { MENDING[0] } else { 1.0 };
            let half = share * own.get(i).copied().unwrap_or(wide.min(long));
            for k in 0..WAYS {
                let seed = [*i as u32, k as u32, round as u32];
                let turn = (k as f32 + 0.5 * dice(seed, 11)) / WAYS as f32;
                let (sin, cos) = (TAU * turn).sin_cos();
                let edge = 1.0 / tile.look.away([cos / wide, sin / long]).max(1e-6);
                let from = tile.at + (tile.across * cos + tile.along * sin) * (edge + 0.9 * half);
                if !is_bare(&cells, tiles, from, tile.out, half) {
                    continue;
                }
                let at = descend(from, |p| whole.bare_skin(p));
                if whole.bare_skin(at).abs() > 5e-4
                    // Behind the lips.
                    || open.bare_skin(at) < -2e-3
                    || whole.is_hard_at(at)
                {
                    continue;
                }
                let out = body_normal(whole, at);
                if out.dot(tile.out) < 0.2 {
                    continue;
                }
                let Some(along) = (tile.along - out * tile.along.dot(out)).try_normalize() else {
                    continue;
                };
                let mut look = tile.look;
                let size = half * (0.85 + 0.3 * dice(seed, 12));
                look.half = [size, size * (1.0 + 0.3 * dice(seed, 13))];
                if round == 0 {
                    look.high *= MENDING[0] * MENDING[1];
                    look.ridge = 0.0;
                    look.lean = 0.0;
                    look.square = look.square.min(4.0 / 15.0);
                    look.run = [0.0; 2];
                }
                let steep = steepness(&look);
                look.high *= (look.steepest() / steep.max(1e-6)).min(1.0);
                look.seed = sixteenth(dice(seed, 14));
                let (mut at, mut out, mut along) = (at, out, along);
                settle(whole, &mut at, &mut out, &mut along, &look);
                // Only now is it on top of what was sculpted there.
                if at.distance(from) > 1.5 * half || !is_bare(&cells, tiles, at, out, half) {
                    continue;
                }
                found.push(Tile {
                    at,
                    across: along.cross(out),
                    along,
                    out,
                    look,
                    grows: true,
                });
            }
            found
        });
        torn.clear();
        for tile in found.into_iter().flatten() {
            // Another one of this round may have been faster.
            if tiles.len() - first >= MOST_MENDED
                || !is_bare(&cells, tiles, tile.at, tile.out, tile.look.half[0])
            {
                continue;
            }
            torn.push(tiles.len());
            add(&mut cells, tiles.len(), &tile);
            tiles.push(tile);
        }
        if torn.is_empty() {
            break;
        }
    }
    let near = |tile: &Tile| {
        let around = BARE * tile.look.half[0].hypot(tile.look.half[1]);
        let [from, to] = [tile.at - around, tile.at + around].map(key);
        let mut near: Vec<u32> = (from.x..=to.x)
            .flat_map(|x| (from.y..=to.y).map(move |y| (x, y)))
            .flat_map(|(x, y)| (from.z..=to.z).map(move |z| IVec3::new(x, y, z)))
            .filter_map(|key| cells.get(&key))
            .flatten()
            .copied()
            .collect();
        near.sort_unstable();
        near.dedup();
        near
    };
    let new: Vec<usize> = (strange..tiles.len()).collect();
    blend_in(tiles, &new, 1.0, near);
    // A pale one that a pose stretches should not shine out of dark ones.
    blend_in(tiles, &stretched, STRETCHED_BLEND, near);
}

/// Brings the colors of the pieces in `new` closer to those around them, by `blend`, so that a
/// dark one at the edge does not run through all that grew from it.
fn blend_in(
    tiles: &mut [Tile],
    new: &[usize],
    blend: f32,
    near: impl Fn(&Tile) -> Vec<u32> + Sync,
) {
    let own: Vec<Look> = new.iter().map(|i| tiles[*i].look).collect();
    let beside: Vec<Vec<u32>> = spread(new, |i| {
        let tile = &tiles[*i];
        let size = |tile: &Tile| tile.look.half[0].max(tile.look.half[1]);
        let mut near = near(tile);
        near.retain(|j| {
            let other = &tiles[*j as usize];
            *j as usize != *i
                && other.out.dot(tile.out) > 0.0
                && other.at.distance(tile.at) < 1.3 * (size(tile) + size(other))
        });
        near
    });
    for _ in 0..EVENED {
        for ((i, beside), own) in new.iter().zip(&beside).zip(&own) {
            if beside.is_empty() {
                continue;
            }
            let share = 1.0 / beside.len() as f32;
            let looks = || beside.iter().map(|j| &tiles[*j as usize].look);
            let color = looks().map(|look| look.color).sum::<Vec3>() * share;
            let mark = looks().map(|look| look.mark).sum::<Vec3>() * share;
            let marked = looks().map(|look| look.marked).sum::<f32>() * share;
            let look = &mut tiles[*i].look;
            look.color = own.color.lerp(color, blend);
            look.mark = own.mark.lerp(mark, blend);
            look.marked = own.marked + (marked - own.marked) * blend;
        }
    }
}

/// Brings a piece back to the skin, and up or down with what was sculpted there.
fn settle(body: &Field, at: &mut Vec3, out: &mut Vec3, along: &mut Vec3, look: &Look) {
    // The average cuts the corner of a bent joint.
    for _ in 0..RETURNS {
        let away = body.bare_skin(*at);
        if away.abs() < 1e-3 {
            break;
        }
        *at -= *out * away;
    }
    let bare = body.bare_skin(*at);
    if body.coated(*at, bare) == bare {
        return;
    }
    let sculpted = |p| body.coated(p, body.bare_skin(p));
    let reach = 0.6 * look.half[0].min(look.half[1]);
    for _ in 0..RETURNS {
        let away = sculpted(*at);
        *at -= *out * away;
        if away.abs() < 5e-4 {
            break;
        }
    }
    let across = along.cross(*out);
    let slope = [*along, across]
        .map(|way| (sculpted(*at + way * reach) - sculpted(*at - way * reach)) / (2.0 * reach));
    // Steps are for the grooves between pieces. None of them stands on edge.
    let lean = *along * slope[0] + across * slope[1];
    *out = (*out + lean.clamp_length_max(1.0)).normalize();
    *along = (*along - *out * along.dot(*out)).normalize();
}

/// Where a piece lands that lay on the skin as if the eyes in it were not there, and the way
/// out of the lid. `None` away from eyes, and over the gap between the lids.
fn onto_lids(body: &Field, at: Vec3, out: Vec3) -> Option<[Vec3; 2]> {
    let (_, around) = body
        .eyes()
        .iter()
        .map(|eye| eye.sphere())
        .find(|(middle, around)| at.distance(*middle) < *around)?;
    let sculpted = |p| body.coated(p, body.bare_skin(p));
    // From outside, so that it stops at the lid and not behind it.
    let mut high = around;
    for _ in 0..LANDING {
        let p = at + out * high;
        let away = sculpted(p);
        if away < 3e-4 {
            let way = body_normal(body, p);
            // On the edge of a lid it would stand on its side.
            let lies = way.dot(out) > UPRIGHT && !body.is_hard_at(p);
            return lies.then_some([p, way]);
        }
        high -= 0.8 * away;
        if high < -0.5 * around {
            break;
        }
    }
    None
}

/// Turns a direction with a bone.
fn turned(from: &TaperedCapsule, to: &TaperedCapsule, v: Vec3) -> Vec3 {
    let [side, along, front] = from.frame();
    let [to_side, to_along, to_front] = to.frame();
    to_side * v.dot(side) + to_along * v.dot(along) + to_front * v.dot(front)
}

/// A hide on one limb.
struct Covering<'a> {
    body: &'a Field,
    chain: &'a Chain<'a>,
    hide: &'a Hide,
    /// Rings around it from end to end, the first `low` along it and then `step` apart.
    rings: Vec<Option<Ring>>,
    low: f32,
    step: f32,
    /// Places all over its skin, or close to it.
    skin: Vec<Place>,
}

/// A place on the skin: a number to throw dice with, where it is, which way the limb goes
/// there, and how thick the limb is.
type Place = ([u32; 3], Vec3, Vec3, f32);

impl<'a> Covering<'a> {
    fn new(body: &'a Field, chain: &'a Chain, hide: &'a Hide) -> Self {
        let mut covering = Self {
            body,
            chain,
            hide,
            rings: Vec::new(),
            low: 0.0,
            step: 1.0,
            skin: Vec::new(),
        };
        let pitches = hide.zones.iter().map(|grain| grain.size * grain.long);
        let finest = pitches.filter(|pitch| *pitch >= 5e-4);
        let finest = finest.fold(f32::INFINITY, f32::min);
        if finest == f32::INFINITY {
            return covering;
        }
        let cap = |end: usize| match covering.is_free(end) {
            true => 1.4 * chain.points[end].2,
            false => 0.0,
        };
        let (low, high) = (-cap(0), chain.length() + cap(chain.points.len() - 1));
        let steps = ((high - low) / finest).ceil().clamp(4.0, 4000.0);
        covering.low = low;
        covering.step = (high - low) / steps;
        let steps: Vec<usize> = (0..=steps as usize).collect();
        covering.rings = spread(&steps, |i| {
            Ring::new(body, chain, low + *i as f32 * covering.step)
        });
        let places = spread(&steps, |i| covering.places(*i, 0.4 * finest));
        covering.skin = places.into_iter().flatten().collect();
        covering
    }

    /// Places on the skin from one ring to the next, no further apart than `apart` along
    /// the limb. Where it swells up steeply, the rings are far from each other.
    fn places(&self, i: usize, apart: f32) -> Vec<Place> {
        let mut places = Vec::new();
        let Some(ring) = &self.rings[i] else {
            return places;
        };
        let next = self.rings.get(i + 1).and_then(Option::as_ref);
        for (k, at) in ring.points.iter().enumerate() {
            let to = next.map_or(*at, |next| next.points[k]);
            let steps = (at.distance(to) / apart).ceil().clamp(1.0, 40.0) as usize;
            for step in 0..steps {
                let p = at.lerp(to, step as f32 / steps as f32);
                let seed = [i as u32, k as u32, 7 + step as u32];
                places.push((seed, p, ring.way, ring.radius));
            }
        }
        places
    }

    fn others(&self) -> impl Iterator<Item = &Part> {
        self.body.parts().iter().filter(|part| {
            let is_own = |own: &&Part| own.name == part.name;
            !part.is_muscle && !self.chain.parts.iter().any(is_own)
        })
    }

    /// Whether an end of it does not lie in another limb.
    fn is_free(&self, end: usize) -> bool {
        let (at, _, radius) = self.chain.points[end];
        !self.others().any(|part| {
            let [a, b] = [part.rest.start(), part.rest.end()].map(|p| p.distance(at) < 1e-5);
            (a || b) && part.rest.radii()[usize::from(!a)] > 0.3 * radius
        })
    }

    /// Whether a place is nearer to this limb than to any other.
    fn owns(&self, p: Vec3) -> bool {
        let away = |part: &Part| part.rest.distance(p).value;
        let mine = self.chain.parts.iter().map(|part| away(part));
        let mine = mine.fold(f32::INFINITY, f32::min);
        !self.others().any(|part| away(part) < mine)
    }

    fn ring(&self, s: f32) -> Option<Ring> {
        let at = ((s - self.low) / self.step).max(0.0);
        let i = at as usize;
        let [a, b] = [i, i + 1].map(|i| self.rings.get(i).and_then(Option::as_ref));
        Some(a?.between(b?, at - i as f32))
    }

    /// How many pieces fit side by side in a zone in most places along the limb. `None` if it
    /// has none, or more than one stretch in most of them.
    fn usual_count(&self, zone: usize) -> Option<f32> {
        let size = self.hide.zones[zone].size;
        let rings = self.rings.iter().flatten();
        let counts = rings.filter_map(|ring| match ring.stretches(self.hide, zone)[..] {
            [stretch] => Some(ring.split(stretch, size, 0.0, None).1.len() as f32),
            _ => None,
        });
        let mut counts: Vec<f32> = counts.collect();
        counts.sort_by(f32::total_cmp);
        // Where the limb is thick, they are as wide as they should be.
        counts.get(counts.len() * 3 / 4).copied()
    }

    /// The pieces in rows across it.
    fn rows(&self) -> Vec<Piece> {
        let mut pieces = Vec::new();
        let whole = self.step * self.rings.len().saturating_sub(1) as f32;
        for (zone, grain) in self.hide.zones.iter().enumerate() {
            let pitch = grain.size * grain.long;
            if pitch < 5e-4 {
                continue;
            }
            let is_lined = grain.rails >= 0.5;
            let stray = if is_lined { 0.0 } else { 0.76 * grain.uneven };
            let count = is_lined.then(|| self.usual_count(zone));
            for row in 0..(whole / pitch).ceil() as usize {
                let Some(ring) = self.ring(self.low + (row as f32 + 0.5) * pitch) else {
                    continue;
                };
                for stretch in ring.stretches(self.hide, zone) {
                    let shift = if row % 2 == 1 { grain.stagger } else { 0.0 };
                    let (width, middles) = ring.split(stretch, grain.size, shift, count.flatten());
                    let last = middles.len();
                    // A scrap of a zone does not take as many as the whole limb around.
                    if width < SLIVER * pitch {
                        continue;
                    }
                    let is_round = stretch[1] - stretch[0] == SPOKES;
                    let lines = match is_lined && !is_round {
                        true => lines(last, grain.uneven, zone),
                        false => vec![[1.0, 0.0]; last],
                    };
                    let ways: Vec<Vec3> = (0..last)
                        .map(|i| {
                            let [a, b] = [i.saturating_sub(1), (i + 1).min(last - 1)];
                            (middles[b] - middles[a]).normalize_or_zero()
                        })
                        .collect();
                    for (i, at) in middles.into_iter().enumerate() {
                        // The same on both sides of the body.
                        let from_end = match is_round || at.x.abs() < 0.2 * width {
                            true => i,
                            false => i.min(last - 1 - i),
                        };
                        let seed = [row as u32, from_end as u32, zone as u32];
                        let [wide, aside] = lines[i];
                        // Rows bend as one.
                        let from_middle = (i as f32 + 0.5 - 0.5 * last as f32).abs();
                        let bend = noise(Vec3::new(0.45 * from_middle, 0.4 * row as f32, 3.5));
                        let bend = if is_lined { bend - 0.5 } else { 0.0 };
                        let at = at
                            + ways[i] * (aside * width)
                            + ring.way * (0.8 * bend * grain.uneven * pitch);
                        let size = [wide * width, pitch];
                        let piece = self.piece(at, ring.way, zone, size, seed, stray);
                        pieces.extend(
                            piece.filter(|piece| self.owns(piece.at) && self.lies_free(piece)),
                        );
                    }
                }
            }
        }
        pieces
    }

    /// Whether the skin does not rise into a piece, as it does where another part grows out
    /// of the limb. A large one would stand upright there and cut across those beside it, as
    /// would one that nobody sees on a claw or a horn.
    fn lies_free(&self, piece: &Piece) -> bool {
        if self.body.is_hard_at(piece.at) {
            return false;
        }
        let [wide, long] = piece.look.half;
        let across = piece.along.cross(piece.out);
        let ways = [
            (across, wide),
            (-across, wide),
            (piece.along, long),
            (-piece.along, long),
        ];
        ways.into_iter()
            .all(|(way, half)| self.body.bare_skin(piece.at + way * half) > -CORNERED * half)
    }

    /// A piece of this size at a place, or up to `stray` of that away. `way` is where the
    /// limb goes there.
    fn piece(
        &self,
        at: Vec3,
        way: Vec3,
        zone: usize,
        [width, pitch]: [f32; 2],
        seed: [u32; 3],
        stray: f32,
    ) -> Option<Piece> {
        let [a, b, c, d] = [0, 1, 2, 3].map(|n| dice(seed, n));
        let out = body_normal(self.body, at);
        let grain = &self.hide.grain(zone, out.y);
        let way = if self.chain.is_turned { -way } else { way };
        let along = (way - out * way.dot(out)).try_normalize()?;
        let across = along.cross(out);
        let outward = if at.x < 0.0 { -1.0 } else { 1.0 } * across.x.signum();
        let at = at
            + across * (outward * (a - 0.5) * stray * width)
            + along * ((b - 0.5) * stray * pitch);
        let grow = 1.0 + 0.5 * grain.uneven * (c - 0.5);
        // Spots do not care where a piece ends, so it has to know how they go on.
        let marked = |at: Vec3| match grain.marks > 0.0 {
            true => {
                let blotch = marks(self.hide, at, s_of(self.chain, at));
                ease((blotch - (1.0 - grain.marks)) / 0.5 + 0.5)
            }
            false => 0.0,
        };
        let sides = [across * (0.5 * width), along * (0.5 * pitch)];
        let sides = sides.map(|side| [marked(at - side), marked(at + side)]);
        let around: f32 = sides.iter().flatten().sum();
        let shade = 1.0 + 0.35 * grain.uneven.max(0.25) * (d - 0.5);
        let mut look = Look {
            half: [0.5 * width * grow, 0.5 * pitch * grow],
            high: grain.relief * width.min(pitch),
            square: grain.square.min(1.0),
            dome: grain.dome.min(1.0),
            ridge: grain.ridge,
            keel: (127.0 * grain.keel.min(1.0)).round() / 127.0,
            lean: grain.lean.min(1.0),
            gap: (0.6 * grain.gap).clamp(0.04, 0.6),
            dirt: grain.dirt.min(1.0),
            rough: sixteenth(grain.rough),
            seed: sixteenth(d),
            color: grain.color * shade,
            mark: grain.mark,
            marked: (255.0 / 4.0 * around).round() / 255.0,
            run: sides.map(|[from, to]| (63.0 * (to - from)).round() / 127.0),
            speckle: (127.0 * grain.speckle.min(1.0)).round() / 127.0,
            solid: 1.0,
        };
        let steep = steepness(&look);
        look.high *= (look.steepest() / steep.max(1e-6)).min(1.0);
        Some(Piece {
            at,
            out,
            along,
            look,
            anchors: Vec::new(),
            beside: Vec::new(),
            is_spare: false,
            sunk: 0.0,
            is_missing: dice(seed, 5) < grain.missing,
            is_sparse: grain.missing > 0.0,
            coat: 0,
        })
    }
}

/// How wide each of the lines along a limb is, and how far aside from where it would be if all
/// were the same, both relative to that. It is the same on both sides, and widest in the middle.
fn lines(count: usize, uneven: f32, zone: usize) -> Vec<[f32; 2]> {
    let mut wide: Vec<f32> = (0..count)
        .map(|i| {
            let from_end = i.min(count - 1 - i);
            let inward = 2.0 * from_end as f32 / count as f32;
            let odd = dice([from_end as u32, count as u32, zone as u32], 6) - 0.5;
            (1.0 + uneven * (0.9 * odd + 0.5 * inward)).max(0.4)
        })
        .collect();
    let share = count as f32 / wide.iter().sum::<f32>();
    wide.iter_mut().for_each(|wide| *wide *= share);
    let mut from = 0.0;
    let place = |(i, wide): (usize, f32)| {
        let middle = from + 0.5 * wide;
        from += wide;
        [wide, middle - (i as f32 + 0.5)]
    };
    wide.into_iter().enumerate().map(place).collect()
}

fn s_of(chain: &Chain, p: Vec3) -> f32 {
    let along = chain.parts.iter().zip(&chain.points).map(|(part, point)| {
        let [_, way, _] = part.rest.frame();
        let t = (p - part.rest.start())
            .dot(way)
            .clamp(0.0, part.rest.length());
        let away = p.distance(part.rest.start() + way * t);
        (away, point.1 + t)
    });
    along
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map_or(0.0, |a| a.1)
}

/// The steepest that a piece gets, by its walls or its ridge.
fn steepness(look: &Look) -> f32 {
    let short = look.half[0].min(look.half[1]);
    // Up the wall, the ridge begins as well. It rises fastest behind its peak.
    let crest = look.crest();
    let wall = |half: f32, begins: &dyn Fn(f32) -> f32| {
        let up = |i: u32| {
            let t = i as f32 / 8.0;
            ease(t) * (1.0 + look.ridge * begins(t * look.gap))
        };
        let steps = (0..8).map(|i| 8.0 * (up(i + 1) - up(i)));
        steps.fold(0.0, f32::max) / (look.gap * half)
    };
    let side = |x: f32| (1.0 - (1.0 - x) / crest).max(0.0);
    let wall = wall(look.half[0], &|x| side(x) * (0.35 + 0.65 * side(x)))
        .max(wall(look.half[1], &|y| {
            let climb = (y / 0.6).min(1.0);
            climb + look.blade(y) * (1.0 - climb)
        }))
        .max(1.5 / (look.gap * short));
    let ridge = Vec2::new(
        1.65 / (crest * look.half[0]),
        (1.67 + 4.0 * BLADE * look.keel) / look.half[1],
    )
    .length();
    let rough = 1.6 * look.rough / short;
    look.high * wall.max(look.ridge * ridge + rough)
}

/// Where a pattern of blotches is, from 0 to 1.
fn marks(hide: &Hide, p: Vec3, s: f32) -> f32 {
    let size = hide.mark_size.max(1e-3);
    // Turned and pushed about, or its edges follow the axes and the blotches are boxes.
    let at = Quat::from_xyzw(0.36, 0.48, 0.0, 0.8) * (Vec3::new(p.x.abs(), p.y, p.z) / size);
    let push = |by: f32| noise(1.7 * at + Vec3::splat(by)) - 0.5;
    let at = at + 0.6 * Vec3::new(push(11.3), push(37.1), push(71.9));
    let blotch = 0.8 * noise(at) + 0.2 * noise(2.9 * at + Vec3::splat(5.7));
    let band = 0.5 + 0.5 * (TAU * 0.5 * s / size + 1.5 * (blotch - 0.5)).sin();
    blotch + (band - blotch) * hide.bands.clamp(0.0, 1.0)
}

/// Smooth noise that is spread about evenly from 0 to 1.
fn noise(p: Vec3) -> f32 {
    let cell = p.floor();
    let t = p - cell;
    let t = t * t * (3.0 - 2.0 * t);
    let corner = |i: u32| {
        let at = cell + Vec3::new((i & 1) as f32, (i >> 1 & 1) as f32, (i >> 2) as f32);
        dice(at.as_ivec3().to_array().map(|v| v as u32), 9)
    };
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let x = |i: u32| mix(corner(i), corner(i + 1), t.x);
    let v = mix(mix(x(0), x(2), t.y), mix(x(4), x(6), t.y), t.z);
    ease(1.4 * (v - 0.5) + 0.5)
}

/// A number from 0 to 1 that is always the same for the same place.
fn dice([a, b, c]: [u32; 3], n: u32) -> f32 {
    let mut h =
        a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77) ^ c.wrapping_mul(0xC2B2_AE3D);
    h ^= n.wrapping_mul(0x27D4_EB2F);
    for _ in 0..2 {
        h = (h ^ h >> 15).wrapping_mul(0x2C1B_3C6D);
        h = (h ^ h >> 12).wrapping_mul(0x297A_2D39);
    }
    (h ^ h >> 15) as f32 / u32::MAX as f32
}

/// Smooth noise on a piece, from 0 to 1. `field.wgsl` has the same.
fn flecks([x, y]: [f32; 2], seed: u32) -> f32 {
    let [i, j] = [x, y].map(|v| v.max(0.0).floor());
    let [s, t] = [ease(x - i), ease(y - j)];
    let [i, j] = [i, j].map(|v| v as u32);
    let corner = |i: u32, j: u32| {
        let mut h = i.wrapping_mul(0x9E37_79B1)
            ^ j.wrapping_mul(0x85EB_CA77)
            ^ seed.wrapping_mul(0xC2B2_AE3D);
        h = (h ^ h >> 15).wrapping_mul(0x2C1B_3C6D);
        h = (h ^ h >> 12).wrapping_mul(0x297A_2D39);
        ((h ^ h >> 15) & 0xFFFF) as f32 / 65535.0
    };
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let near = mix(corner(i, j), corner(i + 1, j), s);
    let far = mix(corner(i, j + 1), corner(i + 1, j + 1), s);
    mix(near, far, t)
}

fn body_normal(body: &Field, p: Vec3) -> Vec3 {
    const H: f32 = 2e-3;
    let along = |e: Vec3| body.bare_skin(p + e * H) - body.bare_skin(p - e * H);
    Vec3::new(along(Vec3::X), along(Vec3::Y), along(Vec3::Z)).normalize_or(Vec3::Y)
}

/// One piece in a pose.
#[derive(Clone, Copy, Debug)]
pub struct Tile {
    pub at: Vec3,
    pub across: Vec3,
    pub along: Vec3,
    pub out: Vec3,
    pub look: Look,
    /// Whether small ones grow beside it where a pose lays the skin bare.
    pub grows: bool,
}

impl Tile {
    /// A place in halves of its size: across it, along it, and out of it.
    fn inside(&self, p: Vec3) -> [f32; 3] {
        let from = p - self.at;
        let [wide, long] = self.look.half;
        [
            from.dot(self.across) / wide,
            from.dot(self.along) / long,
            from.dot(self.out) / wide.min(long),
        ]
    }

    /// How far out on it a place is, from 0 in the middle to 1 at its edge.
    pub fn reaches(&self, p: Vec3) -> f32 {
        self.away(self.inside(p))
    }

    /// How far a place is from its middle, in halves of its size. Its own thickness does
    /// not count, but the skin on the far side of a thin limb is not its business.
    fn away(&self, [x, y, z]: [f32; 3]) -> f32 {
        let far = (z.abs() - 1.0).max(0.0);
        self.look.away([x, y]) + far
    }
}

/// What a place on the skin wears.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Worn {
    pub height: f32,
    pub color: Vec3,
    /// 1 on a piece, 0 where there is none, and between them on one that fades.
    pub cover: f32,
}

/// The pieces in a pose, in a grid that says which of them are near a place.
#[derive(Clone, Debug)]
pub struct PosedPelt {
    tiles: Vec<Tile>,
    skin: Option<Vec3>,
    low: Vec3,
    cell: f32,
    /// Pairs of a cell and where its list is: the first in it, times 256, and how many.
    /// As long as a power of two, with a cell at the place its number leads to or at one of
    /// those after it. Cells count from 1.
    table: Vec<[u32; 2]>,
    lists: Vec<u32>,
    high: f32,
    slope: f32,
}

/// Cells along each side of the grid. Three such numbers fit in one.
const SIDE: u32 = 1023;

impl PosedPelt {
    fn new(tiles: Vec<Tile>, skin: Option<Vec3>) -> Self {
        let mut sizes: Vec<f32> = tiles
            .iter()
            .map(|tile| tile.look.half[0].max(tile.look.half[1]))
            .collect();
        let low = tiles
            .iter()
            .fold(Vec3::INFINITY, |low, tile| low.min(tile.at));
        let top = tiles
            .iter()
            .fold(Vec3::NEG_INFINITY, |top, tile| top.max(tile.at));
        let largest = sizes.iter().copied().fold(1e-4, f32::max);
        sizes.sort_by(f32::total_cmp);
        let usual = sizes.get(sizes.len() / 2).copied().unwrap_or(1.0);
        let low = low - 2.0 * REACH * largest;
        let span = (top + 2.0 * REACH * largest - low).max_element();
        let cell = (1.2 * usual).max(1.01 * span / SIDE as f32);
        // The cells that each piece may reach, and the pieces that reach each layer of cells.
        let mut layers: Vec<Vec<u32>> = Vec::new();
        let reached = |tile: &Tile| {
            let [wide, long] = tile.look.half;
            let around = Vec3::splat(REACH * wide.hypot(long));
            [tile.at - around, tile.at + around].map(|p| ((p - low) / cell).floor().as_ivec3())
        };
        for (i, tile) in tiles.iter().enumerate() {
            let [from, to] = reached(tile);
            layers.resize_with(layers.len().max(to.z as usize + 1), Vec::new);
            for layer in &mut layers[from.z as usize..=to.z as usize] {
                layer.push(i as u32);
            }
        }
        let layers: Vec<(usize, Vec<u32>)> = layers.into_iter().enumerate().collect();
        // Keys go up from layer to layer. Each holds the nearest pieces, the first one first.
        let layers = spread(&layers, |(z, near)| {
            let mut found: Vec<(u32, f32, u32)> = Vec::new();
            for i in near {
                let tile = &tiles[*i as usize];
                let [wide, long] = tile.look.half;
                // As far as its corners are.
                let slack = 0.87 * cell / wide.min(long);
                let [from, to] = reached(tile);
                for y in from.y..=to.y {
                    for x in from.x..=to.x {
                        let at = Vec3::new(x as f32, y as f32, *z as f32) + 0.5;
                        let inside = tile.inside(low + at * cell);
                        let [x0, y0, z0] = inside.map(|v| (v.abs() - slack).max(0.0));
                        if tile.away([x0, y0, z0]) < REACH {
                            found.push((cell_key([x, y, *z as i32]), tile.away(inside), *i));
                        }
                    }
                }
            }
            found.sort_unstable_by(|a, b| {
                let nearer = a.1.total_cmp(&b.1).then(a.2.cmp(&b.2));
                a.0.cmp(&b.0).then(nearer)
            });
            let mut cells: Vec<(u32, u32)> = Vec::new();
            let mut list: Vec<u32> = Vec::new();
            for all in found.chunk_by(|a, b| a.0 == b.0) {
                let near = &all[..all.len().min(MOST_NEAR)];
                cells.push((all[0].0, near.len() as u32));
                list.extend(near.iter().map(|(_, _, i)| i));
            }
            (cells, list)
        });
        let count: usize = layers.iter().map(|(cells, _)| cells.len()).sum();
        let size = (2 * count).next_power_of_two().max(2);
        let mut table = vec![[0; 2]; size];
        let mut lists = Vec::new();
        for (cells, list) in layers {
            let mut first = lists.len() as u32;
            lists.extend(list);
            for (key, many) in cells {
                let mut at = home(key, size);
                while table[at][0] != 0 {
                    at = (at + 1) % size;
                }
                table[at] = [key, first << 8 | many];
                first += many;
            }
        }
        let high = tiles
            .iter()
            .map(|tile| tile.look.highest())
            .fold(0.0, f32::max);
        let slope = tiles
            .iter()
            .map(|tile| steepness(&tile.look))
            .fold(0.0, f32::max);
        Self {
            tiles,
            skin,
            low,
            cell,
            table,
            lists,
            high,
            slope,
        }
    }

    /// The same pieces, each where `to` takes its middle and turned the way it says.
    /// `whole` is the body that the skin moved on, and `open` the same without mouths and eyes.
    pub(crate) fn moved(
        &self,
        whole: &Field,
        open: &Field,
        to: impl Fn(Vec3) -> (Vec3, Quat) + Sync,
    ) -> Self {
        let mut torn = Vec::new();
        let mut tiles = Vec::with_capacity(self.tiles.len());
        for tile in &self.tiles {
            let (at, turn) = to(tile.at);
            let [wide, long] = tile.look.half;
            let ways = [tile.across * wide, tile.along * long];
            let is_stretched = ways.into_iter().any(|way| {
                let [a, b] = [way, -way].map(|way| to(tile.at + way).0);
                a.distance(b) > STRETCHED * 2.0 * way.length()
            });
            if tile.grows && is_stretched {
                torn.push(tiles.len());
            }
            tiles.push(Tile {
                at,
                across: turn * tile.across,
                along: turn * tile.along,
                out: turn * tile.out,
                ..*tile
            });
        }
        let first = tiles.len();
        mend(whole, open, &mut tiles, torn, first);
        Self::new(tiles, self.skin)
    }

    pub fn tiles(&self) -> &[Tile] {
        &self.tiles
    }

    /// The color of skin that no piece is on. `None` leaves it as it is without any.
    pub fn skin(&self) -> Option<Vec3> {
        self.skin
    }

    /// Where its grid starts, how large its cells are, and what is in them.
    pub fn grid(&self) -> (Vec3, f32, &[[u32; 2]], &[u32]) {
        (self.low, self.cell, &self.table, &self.lists)
    }

    /// The most that a piece stands out.
    pub fn high(&self) -> f32 {
        self.high
    }

    /// The most that the height changes per unit travelled.
    pub fn slope(&self) -> f32 {
        self.slope
    }

    fn near(&self, p: Vec3) -> &[u32] {
        let at = ((p - self.low) / self.cell).floor();
        if at.min_element() < 0.0 || at.max_element() >= SIDE as f32 {
            return &[];
        }
        let key = cell_key(at.as_ivec3().to_array());
        let mut at = home(key, self.table.len());
        loop {
            let [found, list] = self.table[at];
            if found == key {
                let first = (list >> 8) as usize;
                return &self.lists[first..first + (list & 255) as usize];
            }
            if found == 0 {
                return &[];
            }
            at = (at + 1) % self.table.len();
        }
    }

    /// What the skin wears at a place on it or close to it.
    pub fn at(&self, p: Vec3) -> Worn {
        let mut best: Option<(&Tile, u32, [f32; 3])> = None;
        let (mut first, mut second) = (REACH, REACH);
        for i in self.near(p) {
            let tile = &self.tiles[*i as usize];
            let inside = tile.inside(p);
            let away = tile.away(inside);
            if away < first {
                (first, second) = (away, first);
                best = Some((tile, *i, inside));
            } else {
                second = second.min(away);
            }
        }
        let Some((tile, index, [x, y, _])) = best else {
            return Worn {
                height: 0.0,
                color: self.skin.unwrap_or_default(),
                cover: f32::from(self.skin.is_some()),
            };
        };
        let edge = (0.5 * (second - first)).min(END - first).max(0.0);
        let look = &tile.look;
        let clean = ease(edge / look.gap);
        let cover = look.solid * ease((END - first) / 0.2);
        let color = look.color.lerp(look.mark, look.spotted([x, y], index))
            * (1.0 - look.dirt * (1.0 - clean))
            * (1.0 - 0.35 * look.rough * look.pits([x, y]));
        let height = look.height([x, y], edge);
        match self.skin {
            // What is between pieces is as dark as their grooves.
            Some(skin) => Worn {
                height,
                color: skin.lerp(color, ease((REACH - first) / (REACH - END))),
                cover: 1.0,
            },
            None => Worn {
                height,
                color,
                cover,
            },
        }
    }
}

fn cell_key([x, y, z]: [i32; 3]) -> u32 {
    1 + (x as u32 | (y as u32) << 10 | (z as u32) << 20)
}

/// Where a cell would be in a table of this size if there were no other.
fn home(key: u32, size: usize) -> usize {
    let mixed = key.wrapping_mul(0x9E37_79B1);
    (mixed ^ mixed >> 15) as usize & (size - 1)
}

/// Goes from 0 to 1 with no corners.
fn ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Does the same to every item, on all cores.
fn spread<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    if items.len() < 64 {
        return items.iter().map(work).collect();
    }
    // Some places take much longer than others, so whoever is done takes the next few.
    let share = items.len().div_ceil(16 * cores);
    let next = AtomicUsize::new(0);
    let mut done: Vec<(usize, Vec<R>)> = std::thread::scope(|scope| {
        let take = || {
            let mut own = Vec::new();
            loop {
                let from = next.fetch_add(share, Ordering::Relaxed);
                let Some(rest) = items.get(from..).filter(|rest| !rest.is_empty()) else {
                    return own;
                };
                let some = &rest[..share.min(rest.len())];
                own.push((from, some.iter().map(&work).collect()));
            }
        };
        let threads: Vec<_> = (0..cores).map(|_| scope.spawn(take)).collect();
        let done = threads.into_iter();
        done.flat_map(|thread| thread.join().expect("the work does not panic"))
            .collect()
    });
    done.sort_unstable_by_key(|(from, _)| *from);
    done.into_iter().flat_map(|(_, made)| made).collect()
}

/// The nearest of the 16 steps from 0 to 1 that are all the shader gets.
fn sixteenth(x: f32) -> f32 {
    (15.0 * x.clamp(0.0, 1.0)).round() / 15.0
}
