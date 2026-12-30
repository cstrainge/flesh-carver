use std::{collections::HashMap, f32::consts::TAU, sync::Arc};

use glam::{Quat, Vec2, Vec3};

use crate::{
    Bow, CrossSection, Field, TaperedCapsule,
    capsule::square_front,
    memo::{Digest, Key, Memo},
    plate::Seat,
};

/// See [`Strap::shapes`].
static SHAPES: Memo<Vec<StrapPiece>, 2048> = Memo::new();
/// See [`Strap::rested`].
static RESTS: Memo<Arc<Rested>, 2048> = Memo::new();

/// How far a strap lifts off the bone inside a bend, relative to how thick it is.
/// Further and there would be a gap.
const LIFT: f32 = 0.6;
/// How far a taut one sits in the skin at rest, how much farther out it comes when it is
/// pulled, and how much deeper it goes when it is let go. All relative to how thick it is.
/// Out of the skin altogether there would be a gap under it.
const REST: f32 = -0.4;
const PULLED: f32 = 1.0;
const LOOSE: f32 = 0.7;
/// How much shorter its way has to get for half of that, in thicknesses.
const PULL: f32 = 3.0;
/// Into how many pieces a taut one is divided, to follow the skin.
const HELD: usize = 6;
/// How far to the side of the straight way a joint has to be, relative to how thick it is,
/// for a tendon to start to follow the bones, and to follow them all the way.
const OFF: [f32; 2] = [2.6, 4.0];
/// How far around the body a strap has to go to start to follow the curve of that instead of the
/// straight way, and to follow it all the way.
const WINDS: [f32; 2] = [40.0 * TAU / 360.0, 80.0 * TAU / 360.0];
/// How far one that winds gets at most from one of its places to the next: around the body, and
/// along it relative to how thick that is.
const WOUND: [f32; 2] = [TAU / 8.0, 1.5];
/// How often it looks half as far out again for the outside of a broad body.
const BROADEST: usize = 6;
/// Into how many pieces it is divided at most for that.
const MOST_WOUND: f32 = 64.0;
/// The farthest that a strap runs to the side of the straight way, relative to how long that
/// is.
const ASIDE: f32 = 1.0;
/// How deep the ends sit in the skin, in thicknesses.
const ROOT: f32 = 0.6;
/// How much deeper a wide end goes that has swung to the side, relative to half its width.
const ASKEW: f32 = 0.6;
/// How deep the ends of a soft one sit at most, relative to how thick the limb is.
const DEEPEST: f32 = 0.7;
/// How much of what the blend adds a deep one sinks by on top, relative to how broad that is.
const FILLED: f32 = 0.35;
/// How broadly a strap melts into what it lies on if it is hard, relative to how thick its
/// ends are, and if it is soft, relative to how far it stands out.
const HARD: f32 = 0.8;
const SOFT: f32 = 2.0;
/// How far the middle of the flesh is above the skin, relative to how thick it is.
const RIDE: f32 = 0.1;
/// The steepest that a strap swells, per unit along it.
const STEEPEST: f32 = 0.9;
/// How much a strap can shorten and stretch before its thickness stops changing.
const STRETCH: [f32; 2] = [0.4, 2.5];
/// The most that a piece turns away from the straight line between its ends, per unit
/// along it.
const BOWS: f32 = 0.7;
/// How far a strap can sink into a hollow, relative to how long it is.
const HOLLOW: f32 = 0.15;
/// How far a block of flesh stops short of the cut, relative to how thick it is, and to
/// its length at most. Its round end fills the rest.
const CUT: f32 = 0.8;
const WIDEST_CUT: f32 = 0.4;
/// Bulges closer together than this, along the strap, become one.
const APART: f32 = 0.1;
/// How far a place that it only passes is from the next one, relative to how thick it is, to
/// count at all and to count fully.
const CLOSE: [f32; 2] = [1.2, 1.5];
/// Closer than this two places are the same.
const HAIR: f32 = 0.02;

/// At how many places on each piece it is held in the body.
const LOOKS: usize = 5;
/// How often it is pulled in at most.
const PULLS: usize = 24;
/// How far one from the body to a limb goes around what is in the way at most, relative to how
/// long it is at rest.
const ROUND: f32 = 0.25;
/// How wide a gap is too narrow to see, relative to how thick it is.
const CLOSED: f32 = 0.12;
/// How wide a gap under it the blend still fills at rest, relative to how broad that is.
const BRIDGED: f32 = 0.25;

/// How much of its length a muscle can lose at most by pulling.
const SHORTEST: f32 = 0.3;

/// How much harder than usual flesh of some tone bunches up.
pub(crate) fn bunching(tone: f32) -> f32 {
    // Half as much without tone, and half as much again with all of it.
    0.5 + tone
}

/// How many times thicker flesh gets when it is `length` as long as at rest. `power` says how
/// hard it bunches up, and with 1 it keeps its volume.
pub(crate) fn fuller(length: f32, power: f32) -> f32 {
    shortened(length).powf(-0.5 * power)
}

/// The length that a muscle goes by, relative to the one at rest. The shorter it already is,
/// the less there is left to shorten.
pub(crate) fn shortened(length: f32) -> f32 {
    let shorter = (1.0 - length).max(0.0);
    length.max(1.0) - SHORTEST * (1.0 - (-shorter / SHORTEST).exp())
}

/// Where one end of a strap holds on.
#[derive(Clone, Debug, PartialEq)]
pub struct Root {
    /// The bone it moves with.
    pub home: Arc<str>,
    /// How far along that bone, from 0 to 1.
    pub along: f32,
    /// From there to the resting skin, in the bone's frame: side, along, front.
    pub offset: Vec3,
}

impl Root {
    /// A place right on a bone.
    pub fn on(home: impl Into<Arc<str>>, along: f32) -> Self {
        Self {
            home: home.into(),
            along,
            offset: Vec3::ZERO,
        }
    }

    /// The place on the bone under a point on the resting skin of `flesh`. `None` if
    /// there is no bone.
    pub fn at_rest(flesh: &Field, p: Vec3) -> Option<Self> {
        let home = flesh.part(&flesh.bone_at_rest(p))?;
        let along = clear_of_start(&home.rest, p);
        Some(Self {
            home: home.name.clone(),
            along,
            offset: Seat::on(&home.rest, along).inside(p),
        })
    }

    /// Where it is on the resting skin of `flesh`. `None` if its bone is gone.
    pub fn place(&self, flesh: &Field) -> Option<Vec3> {
        let home = flesh.part(&self.home)?;
        Some(Seat::on(&home.rest, self.along).outside(self.offset))
    }

    /// The bone's own frame there, at rest and where it is now.
    pub fn seats(&self, flesh: &Field) -> Option<[Seat; 2]> {
        let home = flesh.part(&self.home)?;
        Some([&home.rest, &home.posed].map(|bone| Seat::on(bone, self.along)))
    }

    /// Where it is now.
    pub fn posed(&self, flesh: &Field) -> Option<Vec3> {
        let [_, posed] = self.seats(flesh)?;
        Some(posed.outside(self.offset))
    }

    /// The same place, counted from another point along its bone, which is `length`
    /// long.
    pub fn reseated(mut self, along: f32, length: f32) -> Self {
        self.offset.y += (self.along - along) * length;
        self.along = along;
        self
    }
}

/// How thick a strap is somewhere.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bulge {
    /// How far along the strap, from 0 to 1.
    pub at: f32,
    /// In meters, for the resting body.
    pub radius: f32,
}

/// Where a strap runs to the side of the straight way between its ends. What it does in
/// between is straight, so that nothing about its thickness changes its way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bend {
    /// How far along the straight way, from 0 to 1.
    pub at: f32,
    /// How far to the side, relative to how long the straight way is.
    pub aside: f32,
}

/// A muscle strung between any two places on the body.
///
/// It lies on the skin and runs straight from one end to the other, or as far to the side
/// as its bends say, around whatever is in the way. It thickens when its ends come closer.
#[derive(Clone, Debug, PartialEq)]
pub struct Strap {
    /// Unique among everything in a creature that has a name.
    pub name: Arc<str>,
    pub ends: [Root; 2],
    /// How thick it is at the ends, in meters.
    pub thickness: f32,
    /// How thick it is in between, in order. Bulges, or pinches if they are thinner.
    pub bulges: Vec<Bulge>,
    /// Where it is steered around things, in order.
    pub bends: Vec<Bend>,
    /// About how many times it goes around the body on its way, along the skin. More than 0 goes
    /// one way, less than 0 the other, seen along the bone that it starts on. Its ends say how far
    /// exactly. At 0 it runs straight.
    pub around: f32,
    /// 0 is a round cord and 1 a broad band.
    pub flat: f32,
    /// How much wider each end is than `flat` makes it, without getting any thicker. A
    /// sheet can hold on along a whole bone, and come together in a tendon.
    pub wide: [f32; 2],
    /// How hard it bunches up, from 0 to 1.
    pub tone: f32,
    /// How softly it goes over into what it lies on, from 0 to 1. A soft one shows as
    /// form, and fades out toward its ends. A hard one has a groove around it.
    pub soft: f32,
    /// How much it works like a tendon, from 0 to 1. One lies deeper in the skin, and
    /// stands out where its joints bend toward it.
    pub taut: f32,
    /// How far it is sunk into what it lies on, from 0, on top, to 1, where it does not stand
    /// out at all at rest. It still pushes the skin out as it swells.
    pub deep: f32,
    /// How far it may leave the body on its way, from 0, where it stays in the flesh however
    /// the body bends, to 1, where it hangs free like the string of a bow.
    pub free: f32,
    /// Into how many blocks it is cut across, like the muscles of a belly.
    pub blocks: usize,
    /// It lies on top of those with a lower one. The lowest is 1, right on the bones.
    pub layer: usize,
    /// Straps with the same one belong together, and are moved and turned as one.
    pub group: Option<Arc<str>>,
}

/// One end of a strap in a pose.
#[derive(Clone, Copy)]
pub(crate) struct RootSeat<'a> {
    pub seat: Seat,
    /// The flesh of its bone.
    pub flesh: &'a [&'a TaperedCapsule],
}

/// The bones that a strap lies on, from its first end to its last.
pub(crate) struct StrapBed<'a> {
    /// At rest and in the pose.
    pub ends: [[RootSeat<'a>; 2]; 2],
    /// All that it lies on, at rest and in the pose: the flesh of the bones, and the
    /// straps under it.
    pub flesh: [&'a [&'a TaperedCapsule]; 2],
    pub under: [&'a [&'a TaperedCapsule]; 2],
    /// The hard bones among them, which have no flesh. There is no air over those either.
    pub hard: [&'a [TaperedCapsule]; 2],
    pub bends: &'a [JointBend<'a>],
    /// Whether it goes from the body to a limb that comes out of the side of it.
    pub is_off_body: bool,
}

impl<'a> StrapBed<'a> {
    /// Stands for all of it. The first key is only for how it is at rest.
    fn keys(&self, strap: &Strap) -> [Key; 2] {
        // The same bones come up again and again.
        let mut known: HashMap<*const TaperedCapsule, Key> = HashMap::new();
        let mut put = |digest: &mut Digest, flesh: &[&TaperedCapsule]| {
            digest.put(flesh.len());
            for capsule in flesh {
                let key = known.entry(std::ptr::from_ref(*capsule));
                digest.put(key.or_insert_with(|| {
                    let mut own = Digest::new();
                    capsule.digest(&mut own);
                    own.key()
                }));
            }
        };
        let Self {
            ends,
            flesh,
            under,
            hard,
            bends,
            is_off_body,
        } = self;
        let mut digest = Digest::new();
        digest.printed(strap).put(bends.len()).put(is_off_body);
        for bend in *bends {
            digest.number(bend.radius);
            for way in bend.ways {
                digest.point(way);
            }
        }
        [0, 1].map(|pose| {
            for RootSeat { seat, flesh } in &ends[pose] {
                digest.point(seat.at).turn(seat.turn);
                put(&mut digest, flesh);
            }
            put(&mut digest, flesh[pose]);
            put(&mut digest, under[pose]);
            put(&mut digest, &hard[pose].iter().collect::<Vec<_>>());
            for bend in *bends {
                digest.point(bend.joint[pose]);
                for flesh in &bend.flesh {
                    put(&mut digest, flesh[pose]);
                }
                // At rest nothing is turned.
                for turn in bend.turns.iter().filter(|_| pose == 1) {
                    digest.turn(*turn);
                }
            }
            digest.key()
        })
    }

    fn all(&self, pose: usize) -> Vec<&'a TaperedCapsule> {
        let flesh = self.flesh[pose].iter().chain(self.under[pose]);
        flesh.copied().collect()
    }

    /// All that it must not hang in the air over.
    fn body(&self, pose: usize) -> Vec<&'a TaperedCapsule> {
        let mut body = self.all(pose);
        body.extend(self.hard[pose]);
        body
    }
}

/// A joint between two of those bones.
pub(crate) struct JointBend<'a> {
    /// Where it is at rest and in the pose.
    pub joint: [Vec3; 2],
    pub radius: f32,
    /// From here along the bones on each side, at rest.
    pub ways: [Vec3; 2],
    /// How the bones on each side are turned by the pose.
    pub turns: [Quat; 2],
    /// Their flesh, at rest and in the pose.
    pub flesh: [[&'a [&'a TaperedCapsule]; 2]; 2],
}

impl JointBend<'_> {
    /// How much a point on the resting body belongs to the bone after the joint. The
    /// rest of it belongs to the one before.
    fn share(&self, p: Vec3) -> f32 {
        let along = 0.5 * (p - self.joint[0]).dot(self.ways[1] - self.ways[0]);
        let t = (0.5 + along / (3.0 * self.radius)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }
}

impl Strap {
    /// The thinnest and thickest that one gets, in meters.
    pub const THICKNESS: [f32; 2] = [0.0005, 1.0];
    /// The most blocks that one can be cut into.
    pub const BLOCKS: usize = 8;
    pub const LAYERS: usize = 8;
    /// The most times that one goes around the body.
    pub const AROUND: f32 = 8.0;
    /// How wide its ends can be, relative to how wide they are by themselves.
    pub const WIDTHS: [f32; 2] = [0.2, 12.0];

    /// A slim strap between two points on the surface of `flesh`, in any pose. Returns
    /// `None` if they are too close together for one.
    pub fn between(name: impl Into<Arc<str>>, flesh: &Field, points: [Vec3; 2]) -> Option<Self> {
        let [(a, thick_a), (b, thick_b)] = [root(flesh, points[0])?, root(flesh, points[1])?];
        let limb = 0.5 * (thick_a + thick_b);
        let length = points[0].distance(points[1]);
        if length < 0.8 * limb {
            return None;
        }
        let thickness = (0.16 * limb).min(0.08 * length);
        Some(Self {
            name: name.into(),
            ends: [a, b],
            thickness,
            bulges: vec![Bulge {
                at: 0.5,
                radius: 1.6 * thickness,
            }],
            bends: Vec::new(),
            around: 0.0,
            flat: 0.0,
            wide: [1.0; 2],
            tone: 0.5,
            soft: 0.0,
            taut: 0.0,
            deep: 0.0,
            free: 0.0,
            blocks: 1,
            layer: 1,
            group: None,
        })
    }

    /// Moves one end to a point on the surface of `flesh`, in any pose. Returns false
    /// off the body.
    pub fn move_end(&mut self, end: usize, flesh: &Field, to: Vec3) -> bool {
        let found = root(flesh, to);
        if let Some((root, _)) = found.clone() {
            self.ends[end] = root;
        }
        found.is_some()
    }

    /// How thick it is at rest, `at` from 0 to 1 along it.
    pub fn profile(&self, at: f32) -> f32 {
        self.between_bulges(at, self.thickness, |bulge| bulge.radius)
    }

    /// How far to the side of the straight way it runs there, see [`Bend::aside`].
    pub fn aside(&self, at: f32) -> f32 {
        let mut before = Bend {
            at: 0.0,
            aside: 0.0,
        };
        let last = Bend {
            at: 1.0,
            aside: 0.0,
        };
        for bend in self.bends.iter().chain([&last]) {
            if at <= bend.at {
                let t = (at - before.at) / (bend.at - before.at).max(1e-6);
                return before.aside + (bend.aside - before.aside) * t.clamp(0.0, 1.0);
            }
            before = *bend;
        }
        0.0
    }

    /// Something about its bulges, eased from one to the next. It is `end` at both ends.
    fn between_bulges(&self, at: f32, end: f32, of: impl Fn(&Bulge) -> f32) -> f32 {
        let mut points = vec![(0.0, end)];
        points.extend(self.bulges.iter().map(|bulge| (bulge.at, of(bulge))));
        points.push((1.0, end));
        let next = points.iter().position(|p| p.0 > at);
        let next = next.unwrap_or(points.len() - 1).max(1);
        let rise = |i: usize| {
            let (a, b) = (points[i - 1], points[i]);
            (b.1 - a.1) / (b.0 - a.0).max(1e-4)
        };
        // Level on every top and bottom, and never past the points on either side.
        let slope = |i: usize| {
            if i == 0 || i + 1 == points.len() {
                return 0.0;
            }
            let (before, after) = (rise(i), rise(i + 1));
            if before * after > 0.0 {
                2.0 * before * after / (before + after)
            } else {
                0.0
            }
        };
        let (a, b) = (points[next - 1], points[next]);
        let long = (b.0 - a.0).max(1e-4);
        let t = ((at - a.0) / long).clamp(0.0, 1.0);
        let (from, to) = (slope(next - 1) * long, slope(next) * long);
        let (t2, t3) = (t * t, t * t * t);
        a.1 * (2.0 * t3 - 3.0 * t2 + 1.0)
            + from * (t3 - 2.0 * t2 + t)
            + b.1 * (3.0 * t2 - 2.0 * t3)
            + to * (t3 - t2)
    }

    /// Steers it over the resting skin of `flesh` by one of its bends, as far as from one
    /// place to another. `winding` is its way if it goes around the body.
    pub fn steer(
        &mut self,
        index: usize,
        flesh: &Field,
        winding: Option<&Winding>,
        [from, to]: [Vec3; 2],
    ) -> bool {
        let [Some(start), Some(end)] = [0, 1].map(|end| self.ends[end].place(flesh)) else {
            return false;
        };
        let chord = end - start;
        let long = chord.length();
        if long < 1e-4 && self.around == 0.0 || index >= self.bends.len() {
            return false;
        }
        let along = |p: Vec3| (p - start).dot(chord) / (long * long).max(1e-12);
        let outs = [start, end].map(|p| flesh.normal_at_rest(p));
        let aside = |p: Vec3| {
            let out = outs[0].lerp(outs[1], along(p).clamp(0.0, 1.0));
            let side = chord.cross(square(out, chord)) / long.max(1e-6);
            (p - start).dot(side) / long.max(1e-6)
        };
        let bend = self.bends[index];
        let straight = [along(to) - along(from), aside(to) - aside(from)];
        let winding = winding.filter(|_| self.around != 0.0);
        let [forth, over] = winding.map_or(straight, |way| way.unrolled(bend, from, to));
        let low = index.checked_sub(1).map_or(0.0, |i| self.bends[i].at);
        let high = self.bends.get(index + 1).map_or(1.0, |next| next.at);
        let at = bend.at + forth;
        let aside = bend.aside + over;
        self.bends[index] = Bend {
            at: at.clamp(low + APART, (high - APART).max(low + APART)),
            aside: aside.clamp(-ASIDE, ASIDE),
        };
        true
    }

    /// Makes a place to steer it by that does not change its way yet. Returns its place in
    /// the list.
    pub fn add_bend(&mut self, at: f32) -> usize {
        let next = self.bends.iter().position(|bend| bend.at > at);
        let next = next.unwrap_or(self.bends.len());
        let aside = self.aside(at);
        self.bends.insert(next, Bend { at, aside });
        next
    }

    /// Takes hold of the bulge that is here, or makes one. Returns its place in the
    /// list.
    pub fn bulge_at(&mut self, at: f32) -> usize {
        let at = at.clamp(APART, 1.0 - APART);
        let away = |bulge: &Bulge| (bulge.at - at).abs();
        let near = (0..self.bulges.len())
            .min_by(|a, b| away(&self.bulges[*a]).total_cmp(&away(&self.bulges[*b])));
        if let Some(near) = near.filter(|near| away(&self.bulges[*near]) < 1.8 * APART) {
            return near;
        }
        let radius = self.profile(at);
        let next = self.bulges.iter().position(|bulge| bulge.at > at);
        let next = next.unwrap_or(self.bulges.len());
        self.bulges.insert(next, Bulge { at, radius });
        next
    }

    /// Reshapes a bulge. It stops short of the ones on either side.
    pub fn set_bulge(&mut self, index: usize, to: Bulge) {
        let low = match index {
            0 => 0.0,
            _ => self.bulges[index - 1].at,
        };
        let high = self.bulges.get(index + 1).map_or(1.0, |next| next.at);
        let [thin, thick] = Self::THICKNESS;
        self.bulges[index] = Bulge {
            at: to.at.clamp(low + APART, (high - APART).max(low + APART)),
            radius: to.radius.clamp(thin, thick),
        };
    }

    pub(crate) fn problem(&self) -> Option<&'static str> {
        let finite = |end: &Root| end.along.is_finite() && end.offset.is_finite();
        let mut at = 0.0;
        let is_ordered = self.bulges.iter().all(|bulge| {
            let is_after = bulge.at > at && bulge.at < 1.0;
            at = bulge.at;
            is_after && bulge.radius.is_finite() && bulge.radius > 0.0
        });
        if !self.ends.iter().all(finite) {
            Some("ends must be finite")
        } else if !(self.thickness.is_finite() && self.thickness > 0.0) {
            Some("thickness must be positive")
        } else if !(-Self::AROUND..=Self::AROUND).contains(&self.around) {
            Some("a muscle can go around up to 8 times")
        } else if !is_ordered {
            Some("bulges must be positive and in order")
        } else if !self
            .wide
            .iter()
            .all(|wide| (Self::WIDTHS[0]..=Self::WIDTHS[1]).contains(wide))
        {
            Some("ends can be 0.2 to 12 times as wide")
        } else if [
            self.flat, self.tone, self.soft, self.taut, self.deep, self.free,
        ]
        .iter()
        .any(|value| !(0.0..=1.0).contains(value))
        {
            Some("flat, tone, soft, taut, deep and free must be within 0 to 1")
        } else if !(1..=Self::BLOCKS).contains(&self.blocks) {
            Some("there can be 1 to 8 blocks")
        } else if !(1..=Self::LAYERS).contains(&self.layer) {
            Some("there can be 1 to 8 layers")
        } else {
            None
        }
    }

    /// How broadly it melts into what it lies on.
    pub(crate) fn softness(&self) -> f32 {
        let thick = self.bulges.iter().map(|bulge| bulge.radius);
        let high = thick.fold(self.thickness, f32::max) / self.section().aspect.sqrt();
        HARD * self.thickness + (SOFT * high - HARD * self.thickness).max(0.0) * self.soft
    }

    /// Where one end is, and which way is out there.
    fn hold(&self, end: usize, on: RootSeat<'_>) -> (Vec3, Vec3) {
        let root = &self.ends[end];
        let across = Vec3::new(root.offset.x, 0.0, root.offset.z);
        let out = across.try_normalize();
        let out = out.or_else(|| root.offset.try_normalize());
        let out = on.seat.turn * out.unwrap_or(Vec3::Z);
        let mut at = on.seat.outside(root.offset);
        let hard = ROOT * self.thickness;
        // A soft one ends so deep that the blend has nothing left to fill.
        let high = self.thickness / self.section().aspect.sqrt();
        let deep = hard
            .max(high + self.softness())
            .min(DEEPEST * across.length());
        let depth = hard + (deep - hard).max(0.0) * self.soft;
        // The corners of a wide end stick out where the body curves away under them, and
        // it reaches on past its end by as much more as it is wider.
        let half = self.thickness * self.section().aspect.sqrt() * self.wide[end];
        let curve = across.length().max(1e-4);
        let sag = curve - (curve * curve - half * half).max(0.0).sqrt();
        let past = self.thickness * (self.wide[end].sqrt() - 1.0).max(0.0);
        let deepest = (DEEPEST * curve).max(depth);
        let depth = (depth + (self.wide[end] - 1.0).clamp(0.0, 1.0) * sag + past).min(deepest);
        // A wide one lies flat on slopes too.
        let up = slant(on.flesh, at - out * gap(on.flesh, at));
        let lies = (self.wide[end] - 1.0).clamp(0.0, 1.0);
        let up = out.lerp(up, if up.dot(out) > 0.3 { lies } else { 0.0 });
        // The limb may have been made thicker or thinner since.
        let start = at;
        let above = |inward: f32| gap(on.flesh, start - out * inward) + depth;
        let mut now = (0.0, above(0.0));
        // The deepest place known to be too high, and the highest that is too deep. Under uneven
        // skin distances are longer than they should be, and steps would swing past the place
        // for good.
        let mut span: [Option<f32>; 2] = [None; 2];
        for _ in 0..12 {
            let (inward, off) = now;
            if off.abs() < 1e-5 {
                break;
            }
            span[usize::from(off < 0.0)] = Some(inward);
            let mut next = inward + off;
            if let [Some(high), Some(low)] = span
                && !(high.min(low)..=high.max(low)).contains(&next)
            {
                next = 0.5 * (high + low);
            }
            let there = above(next);
            if off > 0.0 && there > off && span[1].is_none() {
                // That would come out on the far side of a thin limb.
                break;
            }
            now = (next, there);
        }
        at = start - out * now.0;
        (at, up.normalize_or(out))
    }

    /// The places that its pieces run between, and how thick it is there: its ends and
    /// bulges, and the joints that it passes.
    ///
    fn stations(&self, bed: &StrapBed<'_>, winding: Option<&Winding>) -> Vec<Bulge> {
        let [(from, _), (to, _)] = [0, 1].map(|end| self.hold(end, bed.ends[0][end]));
        let chord = to - from;
        if self.blocks > 1 {
            return self.cut_up(winding.map_or(chord.length(), |winding| winding.long));
        }
        let route = self.route(bed);
        let passed = bed.bends.iter().enumerate().map(|(i, bend)| {
            let at = (bend.joint[0] - from).dot(chord) / chord.length_squared().max(1e-12);
            let at = route
                .as_ref()
                .map_or(at, |route| at + (route.joint(i) - at) * route.share);
            let radius = self.profile(at);
            Bulge { at, radius }
        });
        let mut stations = vec![Bulge {
            at: 0.0,
            radius: self.thickness,
        }];
        stations.extend(&self.bulges);
        stations.push(Bulge {
            at: 1.0,
            radius: self.thickness,
        });
        let steered = self.bends.iter().map(|bend| Bulge {
            at: bend.at,
            radius: self.profile(bend.at),
        });
        // A tendon is held down to the skin all along. In the air it would be a string.
        let held = (1..HELD).map(|i| {
            let at = i as f32 / HELD as f32;
            let radius = self.profile(at);
            Bulge { at, radius }
        });
        let held = held.filter(|_| self.taut > 0.0);
        // It turns right where it is steered, however close a bulge comes.
        let steered = steered.map(|more| (more, HAIR));
        let long = chord.length().max(1e-6);
        // One that winds is steered around by as many places as that takes. Those do for the
        // joints, too, of which a snake has more than it needs.
        let wound = winding.map_or(0, |winding| winding.pieces);
        let around = (1..wound).map(|i| {
            let at = i as f32 / wound as f32;
            let radius = self.profile(at);
            Bulge { at, radius }
        });
        let passed = passed.chain(held).filter(|_| winding.is_none());
        let long = winding.map_or(long, |winding| winding.long);
        let apart = apart(winding);
        let close = if self.is_eased() { CLOSE[0] } else { 0.0 };
        let passed = passed.chain(around);
        let passed = passed.map(|more| (more, apart.max(close * more.radius / long)));
        for (more, apart) in steered.chain(passed) {
            let is_free = |other: &Bulge| (other.at - more.at).abs() > apart;
            if (0.0..1.0).contains(&more.at) && stations.iter().all(is_free) {
                stations.push(more);
            }
        }
        stations.sort_by(|a, b| a.at.total_cmp(&b.at));
        stations
    }

    /// Whether it may leave out places that it passes. A tendon is held to the skin at every
    /// one.
    fn is_eased(&self) -> bool {
        self.blocks == 1 && self.taut == 0.0
    }

    /// Draws the places that it only passes onto the curve through the others, the more so the
    /// closer they are to one of those, for how thick it is. Two places so close together would
    /// put a corner in it. Those still closer are not there at all, so nothing jumps as they
    /// come and go.
    ///
    /// `long` is how far apart its ends are at rest, so that a pose changes nothing about that.
    /// `apart` is how close two places can come, along it.
    fn eased(&self, stations: &[Bulge], mut line: Line, long: f32, apart: f32) -> Line {
        let is_own = |at: f32| {
            let own = self.bulges.iter().map(|bulge| bulge.at);
            let mut own = own.chain(self.bends.iter().map(|bend| bend.at));
            at <= 0.0 || at >= 1.0 || own.any(|own| (own - at).abs() < 1e-6)
        };
        for i in 1..line.len() - 1 {
            let Bulge { at, radius } = stations[i];
            if is_own(at) {
                continue;
            }
            let near = (at - stations[i - 1].at).min(stations[i + 1].at - at) * long;
            let apart = [apart * long, CLOSE[0] * radius];
            let from = apart[0].max(apart[1]);
            let to = from * CLOSE[1] / CLOSE[0];
            let firm = ((near - from) / (to - from).max(1e-6)).clamp(0.0, 1.0);
            let firm = firm * firm * (3.0 - 2.0 * firm);
            if firm >= 1.0 {
                continue;
            }
            let mut others = line.clone();
            others.remove(i);
            let ways = ways(&others);
            let ((a, out_a), (b, out_b)) = (others[i - 1], others[i]);
            let t = (at - stations[i - 1].at) / (stations[i + 1].at - stations[i - 1].at);
            let span = a.distance(b);
            let on = a.lerp(b, t * t * (3.0 - 2.0 * t))
                + ways[i - 1] * (span * t * (1.0 - t) * (1.0 - t))
                - ways[i] * (span * t * t * (1.0 - t));
            let out = out_a.lerp(out_b, t);
            line[i] = (
                on.lerp(line[i].0, firm),
                out.lerp(line[i].1, firm).normalize_or(line[i].1),
            );
        }
        line
    }

    /// Where its blocks start and end, and its own ends around them. Each block is as
    /// thick at both of its ends.
    fn cut_up(&self, length: f32) -> Vec<Bulge> {
        let long = 1.0 / self.blocks as f32;
        let mut stations = Vec::new();
        for i in 0..self.blocks {
            let radius = self.profile((i as f32 + 0.5) * long);
            let cut = (CUT * radius / length.max(1e-6)).min(WIDEST_CUT * long);
            let start = i as f32 * long;
            let ends = [start + cut, start + long - cut];
            stations.extend(ends.map(|at| Bulge { at, radius }));
        }
        let [first, last] = [stations[0], stations[stations.len() - 1]];
        stations.insert(0, Bulge { at: 0.0, ..first });
        stations.push(Bulge { at: 1.0, ..last });
        stations
    }

    /// How far its middle is above the skin where it is this thick. A band lies flatter.
    fn ride(&self, radius: f32) -> f32 {
        RIDE * radius / self.section().aspect
    }

    /// How much wider it is at a place along it than `flat` makes it.
    /// `open` is how much of that is left at each end.
    fn width(&self, at: f32, open: [f32; 2]) -> f32 {
        let [start, end] = [0, 1].map(|end| {
            let wide = self.wide[end];
            wide.min(1.0) + (wide - 1.0).max(0.0) * open[end]
        });
        let ease = |a: f32, b: f32, t: f32| {
            let t = t.clamp(0.0, 1.0);
            a + (b - a) * t * t * (3.0 - 2.0 * t)
        };
        let (Some(first), Some(last)) = (self.bulges.first(), self.bulges.last()) else {
            return ease(start, end, at);
        };
        if at < first.at {
            ease(start, 1.0, at / first.at)
        } else if at > last.at {
            ease(1.0, end, (at - last.at) / (1.0 - last.at))
        } else {
            1.0
        }
    }

    /// How far out of the skin a taut one is, relative to how thick it is there, once its
    /// way from end to end has become this much shorter.
    fn springs(&self, shorter: f32) -> f32 {
        let pull = shorter / (PULL * self.thickness);
        let pull = pull / (1.0 + pull.abs());
        self.taut * (REST + pull * if pull > 0.0 { PULLED } else { LOOSE })
    }

    /// How far a deep one is under its place on the skin where it is this thick at rest.
    pub fn sunk(&self, radius: f32) -> f32 {
        let high = radius / self.section().aspect.sqrt() + self.ride(radius);
        self.deep * (high + FILLED * self.softness())
    }

    fn section(&self) -> CrossSection {
        CrossSection::new(1.0 + 2.0 * self.flat, 0.0, 0.0)
    }

    /// The way along the bones, for a tendon that would leave the body on the straight way.
    /// That happens when a joint it passes is far off to the side.
    fn route(&self, bed: &StrapBed<'_>) -> Option<Route> {
        if self.taut == 0.0 || bed.bends.is_empty() {
            return None;
        }
        let [(from, out_from), (to, out_to)] = [0, 1].map(|end| self.hold(end, bed.ends[0][end]));
        let chord = to - from;
        let out = square(out_from + out_to, chord);
        let aside = chord.cross(out).normalize_or_zero();
        let off = bed.bends.iter().map(|bend| {
            let off = (bend.joint[0] - from).dot(aside).abs();
            off / bend.radius.max(1e-6)
        });
        let share = (off.fold(0.0, f32::max) - OFF[0]) / (OFF[1] - OFF[0]);
        let share = share.clamp(0.0, 1.0);
        let mut points = vec![from];
        points.extend(bed.bends.iter().map(|bend| bend.joint[0]));
        points.push(to);
        (share > 0.0).then_some(Route {
            points,
            share: share * share * (3.0 - 2.0 * share),
        })
    }

    /// The way around the body, for one that goes far enough around it.
    fn winding(&self, bed: &StrapBed<'_>) -> Option<Winding> {
        if self.around == 0.0 {
            return None;
        }
        let seats = [0, 1].map(|end| bed.ends[0][end].seat);
        let joints = bed.bends.iter().map(|bend| (bend.joint[0], bend.ways));
        let winding = self.wound(seats, &joints.collect::<Vec<_>>());
        (winding.sweep.abs() > WINDS[0]).then_some(winding)
    }

    /// The same however little it goes around it. `seats` are those of its ends at rest, and
    /// `joints` what it passes, each with the ways from there along the bones on each side.
    pub(crate) fn wound(&self, seats: [Seat; 2], joints: &[(Vec3, [Vec3; 2])]) -> Winding {
        let middles = [0, 1].map(|end| seats[end].outside(Vec3::Y * self.ends[end].offset.y));
        let outs = [0, 1].map(|end| seats[end].outside(self.ends[end].offset) - middles[end]);
        let mut points = vec![middles[0]];
        points.extend(joints.iter().map(|(joint, _)| *joint));
        points.push(middles[1]);
        // All turned the way that the first bone goes, wherever the strap goes from there, so
        // that an end can be pulled past the other without turning it around.
        let first = seats[0].turn * Vec3::Y;
        let axes = match joints {
            [] => vec![first; 2],
            [(_, start), ..] => {
                let after = joints.iter().map(|(_, ways)| ways[1]);
                let axes: Vec<Vec3> = [-start[0]].into_iter().chain(after).collect();
                let sign = if axes[0].dot(first) < 0.0 { -1.0 } else { 1.0 };
                let between = axes.windows(2).map(|pair| pair[0] + pair[1]);
                let ends = [axes[0], axes[axes.len() - 1]];
                let axes = [ends[0]].into_iter().chain(between).chain([ends[1]]);
                axes.map(|axis| (axis * sign).normalize_or(first)).collect()
            }
        };
        Winding::new(points, axes, outs, self.around)
    }

    /// Lets it go so many times around the body. As good as none is none.
    pub fn wind(&mut self, around: f32) {
        let around = around.clamp(-Self::AROUND, Self::AROUND);
        self.around = match around.abs() * TAU > WINDS[0] {
            true => (around * 100.0).round() / 100.0,
            false => 0.0,
        };
    }

    /// Where it runs on the resting body, and which way is out there.
    fn laid(&self, stations: &[Bulge], bed: &StrapBed<'_>, winding: Option<&Winding>) -> Line {
        let [from, to] = [0, 1].map(|end| self.hold(end, bed.ends[0][end]));
        let ((from, out_from), (to, out_to)) = (from, to);
        let chord = to - from;
        let place = |s: f32| {
            // Square to the line, so that how far along it a point is stays the same.
            let out = out_from.lerp(out_to, s).try_normalize();
            let out = square(out.unwrap_or(out_from), chord);
            (from + chord * s + chord.cross(out) * self.aside(s), out)
        };
        let route = self.route(bed);
        let place = |s: f32| {
            let (at, out) = place(s);
            if let Some(winding) = winding {
                let (middle, round, way) = winding.at(s, self.aside(s));
                let at = at.lerp(middle, winding.share);
                let way = chord.lerp(way, winding.share);
                let out = out.lerp(round, winding.share).normalize_or(round);
                return (at, out, way);
            }
            let Some(route) = route.as_ref().filter(|_| s > 0.0 && s < 1.0) else {
                return (at, out, chord);
            };
            let (along, way) = route.at(s);
            let way = chord.normalize_or_zero().lerp(way, route.share);
            let way = way.normalize_or_zero() * chord.length();
            let out = square(out, way);
            let along = along + way.cross(out) * self.aside(s);
            (at.lerp(along, route.share), out, way)
        };
        // How far the straight line passes under a joint that it should go around.
        let under = bed.bends.iter().map(|bend| {
            let [corner, _] = bend.joint;
            let s = (corner - from).dot(chord) / chord.length_squared().max(1e-12);
            let (at, out, _) = place(s.clamp(0.0, 1.0));
            (corner - at).dot(out)
        });
        let under = under.fold(0.0, f32::max);
        let thickest = bed.flesh[0].iter().map(|bone| bone.thickest());
        // The straps under it can lie on each other.
        let heap: f32 = bed.under[0].iter().flat_map(|strap| strap.radii()).sum();
        let thickest = thickest.fold(0.0, f32::max) + heap.min(chord.length());
        let bed = bed.all(0);
        // From the middle of the body it is never down to the other side.
        let lowest = match winding {
            Some(winding) => (winding.share - 1.0) * HOLLOW * chord.length(),
            None => -HOLLOW * chord.length(),
        };
        let laid = stations.iter().map(|station| {
            // Its ends stay where they hold on, at the side of what it goes around.
            if station.at == 0.0 {
                return (from, out_from);
            }
            if station.at == 1.0 {
                return (to, out_to);
            }
            let (at, out, way) = place(station.at);
            let clear = self.ride(station.radius);
            // From outside in, so that it lands on the near side of the limb.
            let mut height = under + thickest + clear;
            // A broad body goes farther out to the side than it is thick.
            for _ in 0..BROADEST {
                if winding.is_none() || gap(&bed, at + out * height) > clear {
                    break;
                }
                height *= 1.5;
            }
            for _ in 0..48 {
                let gap = gap(&bed, at + out * height) - clear;
                if gap < 1e-5 || height <= lowest {
                    break;
                }
                height -= gap;
            }
            if height <= lowest && self.taut == 0.0 {
                // There is nothing under it here.
                let round = winding.map_or(0.0, |winding| winding.share * winding.radius);
                return (at + out * round, out);
            }
            let mut at = at + out * height.max(lowest);
            if self.taut > 0.0 {
                // Where the limb is narrow the straight way misses it, but tendons are
                // strapped down there.
                at = held_down(&bed, at, clear, way);
            }
            // It lies flat on what it is on.
            let up = square(slant(&bed, at), way);
            (at, if up.dot(out) > 0.5 { up } else { out })
        });
        laid.collect()
    }

    /// Where it runs in the pose, given where it does at rest, and how long it would be
    /// if it were pulled straight.
    ///
    /// It is carried by the bones, so it stays on its side of the limb and goes around
    /// the outside of a bend. Across the inside it lifts off a little.
    ///
    /// `winds` is how much it follows the curve of the body. On its way around that, the straight
    /// line says nothing.
    fn posed(
        &self,
        stations: &[Bulge],
        rest: &Line,
        bed: &StrapBed<'_>,
        winds: f32,
    ) -> (Line, f32) {
        let holds = [0, 1].map(|end| self.hold(end, bed.ends[1][end]));
        let [(from, _), (to, _)] = holds;
        let (rest_from, rest_to) = (rest[0].0, rest[rest.len() - 1].0);
        // Over several limbs, the joints alone do not keep a tendon on the skin.
        let strapped = (self.taut > 0.0).then(|| [0, 1].map(|pose| bed.all(pose)));
        let has_route = self.route(bed).is_some();
        let mut straight = Vec::new();
        let mut line = Vec::new();
        for (i, (station, (p, out))) in stations.iter().zip(rest).enumerate() {
            let end = [0.0, 1.0].iter().position(|end| *end == station.at);
            if let Some(end) = end {
                straight.push(holds[end]);
                line.push(holds[end]);
                continue;
            }
            let (mut at, turn) = carried(*p, *out, bed);
            let out = turn * *out;
            let s = station.at;
            if let Some([flesh, posed]) = &strapped {
                let way = match has_route {
                    true => turn * (rest[i + 1].0 - rest[i - 1].0),
                    false => to - from,
                };
                at = held_down(posed, at, gap(flesh, *p), way);
            }
            let taut = from.lerp(to, s) + turn * (*p - rest_from.lerp(rest_to, s));
            let taut = taut.lerp(at, winds);
            let lift = (taut - at).dot(out);
            let slack = bed
                .bends
                .iter()
                .map(|bend| bend.radius)
                .fold(1e-3, f32::max);
            let t = (lift / (0.5 * slack)).clamp(0.0, 1.0);
            straight.push((at.lerp(taut, t * t * (3.0 - 2.0 * t)), out));
            // Eases up to the most it can lift.
            let most = LIFT * station.radius;
            let lift = lift.max(0.0);
            let held = at + out * (lift * most / (lift + most));
            // One that hangs free goes all the way out to the straight line.
            let free = self.free * (lift / (lift + most));
            line.push((held.lerp(taut, free), out));
        }
        (line, length(&straight))
    }

    /// The same for one that goes from the body to a limb on its side, which can glide away
    /// and swing any way it likes. The bones in between say little about where such a
    /// sheet goes. It keeps its shape between its ends, wherever those have gone, and lies
    /// as far above the flesh in between as it does at rest.
    fn wrapped(&self, stations: &[Bulge], rest: &Line, bed: &StrapBed<'_>) -> (Line, f32) {
        let holds = [0, 1].map(|end| self.hold(end, bed.ends[1][end]));
        let [(from, _), (to, _)] = holds;
        let (rest_from, rest_to) = (rest[0].0, rest[rest.len() - 1].0);
        // Pulled taut, it spans a hollow. Slack, it sinks into it.
        let slack = (rest_from.distance(rest_to) - from.distance(to)).max(0.0);
        // Up can run along the skin, and then what it looks for is far past its own end.
        let highest = ROUND * rest_from.distance(rest_to);
        let [flesh, posed] = [0, 1].map(|pose| bed.all(pose));
        let line = stations.iter().zip(rest).map(|(station, (p, out))| {
            let end = [0.0, 1.0].iter().position(|end| *end == station.at);
            if let Some(end) = end {
                return holds[end];
            }
            let (_, turn) = carried(*p, *out, bed);
            let out = turn * *out;
            let s = station.at;
            let at = from.lerp(to, s) + turn * (*p - rest_from.lerp(rest_to, s));
            let clear = gap(&flesh, *p);
            let lowest = -LIFT * station.radius - 0.5 * slack;
            let mut height = 0.0;
            // Beside a limb too thin to land on, it stays where it came closest.
            let mut closest = (f32::INFINITY, height);
            for _ in 0..32 {
                let above = gap(&posed, at + out * height) - clear;
                if above.abs() < closest.0 {
                    closest = (above.abs(), height);
                }
                if above.abs() < 1e-5 {
                    break;
                }
                height = (height - above).clamp(lowest, highest.max(lowest));
            }
            // One that hangs free does not come down into a hollow.
            let down = closest.1.min(0.0) * (1.0 - self.free);
            (at + out * (closest.1.max(0.0) + down), out)
        });
        let line: Line = line.collect();
        let long = length(&line);
        (line, long)
    }

    /// Pulls it into the body wherever there would be air under it, as on the inside of a
    /// bend. It can still go across a hollow as long as it touches the flesh. `high` is how
    /// thick it is at each point, and `spared` how much air is fine at each place that is looked
    /// at. Returns how much is left there.
    ///
    /// Its ends stay. The points between them go deeper until what is between those is in too,
    /// so that takes no more pieces.
    fn hold_in(
        &self,
        line: &mut Line,
        high: &[f32],
        flesh: &[&TaperedCapsule],
        spared: impl Fn(usize) -> f32,
    ) -> Vec<f32> {
        let start: Vec<Vec3> = line.iter().map(|(at, _)| *at).collect();
        let last = line.len() - 1;
        // Only what changed has to be looked at again. The way at a point goes by its neighbors.
        let mut is_new = vec![true; last];
        let mut left = vec![0.0; last * LOOKS];
        for _ in 0..PULLS {
            let ways = ways(line);
            let mut pulls = vec![Vec3::ZERO; line.len()];
            for i in (0..last).filter(|i| is_new[*i]) {
                let [(a, _), (b, _)] = [line[i], line[i + 1]];
                let slopes = slopes(a, b, [ways[i], ways[i + 1]]);
                for look in 0..LOOKS {
                    let t = (look as f32 + 0.5) / LOOKS as f32;
                    let on = a.lerp(b, t) + slopes[0] * (t * (1.0 - t) * (1.0 - t))
                        - slopes[1] * (t * t * (1.0 - t));
                    let thick = high[i] + (high[i + 1] - high[i]) * t;
                    let air = height(flesh, on) - thick;
                    left[i * LOOKS + look] = air.max(0.0);
                    let air = air - spared(i * LOOKS + look).max(CLOSED * thick);
                    if air <= 0.0 {
                        continue;
                    }
                    let pull = -smooth_slant(flesh, on, thick) * air;
                    // The ends cannot move, so what is next to them has to do it alone.
                    let shares = match (i == 0, i + 1 == last) {
                        (true, true) => continue,
                        (true, false) => [0.0, 1.0],
                        (false, true) => [1.0, 0.0],
                        _ => [1.0 - t, t],
                    };
                    for (pulled, share) in pulls[i..].iter_mut().zip(shares) {
                        let pull = pull * share;
                        if pull.length_squared() > pulled.length_squared() {
                            *pulled = pull;
                        }
                    }
                }
            }
            let most = pulls.iter().map(|pull| pull.length()).fold(0.0, f32::max);
            if most < 1e-4 {
                break;
            }
            for ((at, _), pull) in line.iter_mut().zip(&pulls) {
                *at += *pull;
            }
            let is_moved = |i: usize| pulls.get(i).is_some_and(|pull| *pull != Vec3::ZERO);
            for (i, is_new) in is_new.iter_mut().enumerate() {
                *is_new = (i.saturating_sub(1)..i + 3).any(is_moved);
            }
        }
        for ((at, _), start) in line.iter_mut().zip(start) {
            *at = at.lerp(start, self.free);
        }
        left
    }

    /// Its pieces at rest and in the pose.
    pub(crate) fn shapes(&self, bed: &StrapBed<'_>) -> Vec<StrapPiece> {
        let [at_rest, all] = bed.keys(self);
        SHAPES.get(all, || {
            // No pose changes any of that.
            let rested = RESTS.get(at_rest, || Arc::new(self.rested(bed)));
            let posed = self.in_pose(&rested, bed);
            let ends = rested.stations.windows(2).enumerate();
            let ends = ends.filter(|(i, _)| self.is_flesh(*i));
            let ends = ends.map(|(_, ends)| [ends[0].at, ends[1].at]);
            let pieces = rested.pieces.iter().cloned().zip(posed).zip(ends);
            let pieces = pieces.map(|((rest, posed), along)| StrapPiece { along, rest, posed });
            pieces.collect()
        })
    }

    fn rested(&self, bed: &StrapBed<'_>) -> Rested {
        let winding = self.winding(bed);
        let winding = winding.as_ref();
        let stations = self.stations(bed, winding);
        let mut line = self.laid(&stations, bed, winding);
        let straight = line[0].0.distance(line[line.len() - 1].0);
        let long = winding.map_or(straight, |winding| winding.long);
        let apart = apart(winding);
        if self.is_eased() {
            line = self.eased(&stations, line, long, apart);
        }
        let (pieces, air) = self.pieces(
            &stations,
            line.clone(),
            Pulled {
                swell: 1.0,
                open: [1.0; 2],
                springs: self.springs(0.0),
            },
            &bed.body(0),
            None,
        );
        Rested {
            air,
            stations,
            line,
            pieces,
            long,
            apart,
            winds: winding.map_or(0.0, |winding| winding.share),
        }
    }

    fn in_pose(&self, rested: &Rested, bed: &StrapBed<'_>) -> Vec<TaperedCapsule> {
        let Rested {
            stations,
            line: rest,
            air,
            long: rest_long,
            apart,
            winds,
            ..
        } = rested;
        let (mut posed, long) = match bed.is_off_body && self.taut == 0.0 {
            true => self.wrapped(stations, rest, bed),
            false => self.posed(stations, rest, bed, *winds),
        };
        if self.is_eased() {
            posed = self.eased(stations, posed, *rest_long, *apart);
        }
        let [least, most] = STRETCH;
        let springs = self.springs(length(rest) - long);
        let stretch = (long / length(rest).max(1e-6)).clamp(least, most);
        let swell = fuller(stretch, bunching(self.tone));
        // Strands that swing around where they hold on lie closer together there, like the
        // slats of a blind.
        let swung = [0, 1].map(|end| {
            let first = |line: &Line| match end {
                0 => (line[1].0 - line[0].0).normalize_or_zero(),
                _ => (line[line.len() - 2].0 - line[line.len() - 1].0).normalize_or_zero(),
            };
            let [rest_seat, posed_seat] = bed.ends.map(|ends| ends[end].seat.turn);
            let was = posed_seat * rest_seat.inverse() * first(rest);
            was.dot(first(&posed)).clamp(0.0, 1.0)
        });
        let pulled = Pulled {
            swell,
            open: swung,
            springs,
        };
        let flesh = bed.body(1);
        let (pieces, _) = self.pieces(stations, posed, pulled, &flesh, Some(air));
        pieces
    }

    /// Whether there is flesh between two of its places. Between two blocks there is only a
    /// groove.
    fn is_flesh(&self, i: usize) -> bool {
        self.blocks == 1 || i % 2 == 1
    }

    /// Its flesh along a line. `rest_air` is how much air was under it at rest. Returns how much
    /// there is now, too.
    fn pieces(
        &self,
        stations: &[Bulge],
        mut line: Line,
        Pulled {
            swell,
            open,
            springs,
        }: Pulled,
        flesh: &[&TaperedCapsule],
        rest_air: Option<&[f32]>,
    ) -> (Vec<TaperedCapsule>, Vec<f32>) {
        // Tendons keep their thickness.
        let fat = stations.iter().map(|Bulge { radius, .. }| {
            self.thickness.min(*radius) + (radius - self.thickness).max(0.0) * swell
        });
        let mut fat: Vec<f32> = fat.collect();
        // More of it stands out as it swells.
        for ((at, out), (now, station)) in line.iter_mut().zip(fat.iter().zip(stations)) {
            *at += *out * (self.ride(*now) - self.ride(station.radius));
        }
        let inner = 1..line.len() - 1;
        for ((at, out), now) in line[inner.clone()].iter_mut().zip(&fat[inner]) {
            *at += *out * (springs * now);
        }
        if self.deep > 0.0 {
            let inner = 1..line.len() - 1;
            for ((at, out), station) in line[inner.clone()].iter_mut().zip(&stations[inner]) {
                *at -= *out * self.sunk(station.radius);
            }
        }
        // One that has swung lies askew, so a corner of its end would come out.
        let last = line.len() - 1;
        for (end, i) in [0, last].into_iter().enumerate() {
            let half = self.thickness * self.section().aspect.sqrt() * self.wide[end];
            let askew = (1.0 - open[end]) * (self.wide[end] - 1.0).clamp(0.0, 1.0);
            let (at, out) = &mut line[i];
            *at -= *out * (ASKEW * askew * half);
        }
        // A curve is half as steep again as a straight line between its ends.
        let step = |i: usize| STEEPEST / 1.5 * line[i].0.distance(line[i + 1].0);
        for i in 1..fat.len() {
            fat[i] = fat[i].min(fat[i - 1] + step(i - 1));
        }
        for i in (1..fat.len()).rev() {
            fat[i - 1] = fat[i - 1].min(fat[i] + step(i - 1));
        }
        let mut air = Vec::new();
        if self.free < 1.0 {
            let high = self.section().aspect.sqrt();
            let high: Vec<f32> = fat.iter().map(|fat| fat / high).collect();
            // What the artist sees at rest is fine in a pose too.
            let bridged = BRIDGED * self.softness();
            let spared = |place: usize| rest_air.map_or(bridged, |air| air[place]);
            air = self.hold_in(&mut line, &high, flesh, spared);
        }
        // As a radius means an area, a wider section needs a bigger one to be as thick.
        let widths = stations.iter().map(|station| self.width(station.at, open));
        let widths: Vec<f32> = widths.collect();
        let sections = widths.iter().map(|wide| {
            let aspect = self.section().aspect * wide;
            CrossSection::new(aspect, 0.0, 0.0)
        });
        let sections: Vec<_> = sections.collect();
        for (fat, wide) in fat.iter_mut().zip(&widths) {
            *fat *= wide.sqrt();
        }
        let rises = match self.blocks {
            1 => rises(&line, &fat),
            _ => vec![0.0; fat.len()],
        };
        let ways = ways(&line);
        let line: Vec<_> = line.into_iter().zip(ways).collect();
        let pairs = line.windows(2).zip(fat.windows(2));
        let pairs = pairs.enumerate().filter(|(i, _)| self.is_flesh(*i));
        let pieces = pairs.map(|(i, (line, fat))| {
            let [a, b] = [line[0], line[1]];
            let front = a.0.1 + b.0.1;
            let bow = bow([a, b], front);
            TaperedCapsule::bowed(
                a.0.0,
                b.0.0,
                [fat[0], fat[1]],
                [rises[i], rises[i + 1]],
                front,
                [sections[i], sections[i + 1]],
                bow,
            )
        });
        (pieces.collect(), air)
    }
}

/// A piece of a strap.
#[derive(Clone)]
pub(crate) struct StrapPiece {
    /// Where it starts and ends along the strap, from 0 to 1.
    pub along: [f32; 2],
    pub rest: TaperedCapsule,
    pub posed: TaperedCapsule,
}

/// What a pose does to the shape of a strap.
struct Pulled {
    /// How much thicker it is than at rest.
    swell: f32,
    /// How much of the width of each end is left.
    open: [f32; 2],
    /// How far a taut one stands out.
    springs: f32,
}

/// What about a strap is the same in every pose.
struct Rested {
    stations: Vec<Bulge>,
    line: Line,
    pieces: Vec<TaperedCapsule>,
    /// How much air is under it, at the places that [`Strap::hold_in`] looks at.
    air: Vec<f32>,
    /// How long the way is that its places are counted along, and how close two of them come,
    /// relative to that.
    long: f32,
    apart: f32,
    /// See [`Winding::share`].
    winds: f32,
}

/// How steeply the thickness changes at each point of a line, so that it gets thicker and
/// thinner in one sweep. It is level at the ends and wherever it is thickest or thinnest, and
/// never overshoots.
fn rises(line: &Line, fat: &[f32]) -> Vec<f32> {
    let steps = line.windows(2).zip(fat.windows(2));
    let steps = steps.map(|(line, fat)| {
        let long = line[0].0.distance(line[1].0).max(1e-9);
        (long, (fat[1] - fat[0]) / long)
    });
    let steps: Vec<(f32, f32)> = steps.collect();
    let mut rises = vec![0.0; fat.len()];
    for (rise, pair) in rises[1..].iter_mut().zip(steps.windows(2)) {
        let [(long, before), (short, after)] = [pair[0], pair[1]];
        if before * after > 0.0 {
            // The mean of Fritsch and Butland, which leans toward the gentler side.
            let [a, b] = [2.0 * short + long, short + 2.0 * long];
            *rise = (a + b) / (a / before + b / after);
        }
    }
    rises
}

/// Which way a line goes at each of its points, per unit along it, if it goes smoothly
/// through them all.
fn ways(line: &Line) -> Vec<Vec3> {
    let spans: Vec<Vec3> = line.windows(2).map(|p| p[1].0 - p[0].0).collect();
    let straight = |i: usize| spans[i].normalize_or_zero();
    let last = spans.len() - 1;
    let mut ways: Vec<Vec3> = (0..=spans.len())
        .map(|i| match i {
            0 => straight(0),
            i if i > last => straight(last),
            i => {
                // The shorter one says more about how it goes here.
                let [before, after] = [spans[i - 1].length(), spans[i].length()];
                let way = straight(i - 1) * after + straight(i) * before;
                way / (before + after).max(1e-9)
            }
        })
        .collect();
    // The ends go on with the same curve.
    ways[0] = 2.0 * straight(0) - ways[1];
    ways[last + 1] = 2.0 * straight(last) - ways[last];
    if last == 0 {
        ways = vec![straight(0); 2];
    }
    ways
}

/// How a piece bows between two points of a line, each with which way is out there and
/// which way the line goes.
pub(crate) fn bow(ends: [((Vec3, Vec3), Vec3); 2], front: Vec3) -> Bow {
    let [((a, _), _), ((b, _), _)] = ends;
    let span = b - a;
    let axis = span.normalize_or(Vec3::Y);
    let front = square_front(front, axis);
    let side = axis.cross(front);
    let flat = |v: Vec3| Vec2::new(v.dot(side), v.dot(front));
    Bow {
        slopes: ends.map(|(_, way)| {
            // Per unit along the piece, which goes another way than its neighbor.
            let slope = flat(way) / way.dot(axis).max(0.3);
            slope.clamp_length_max(BOWS) * span.length()
        }),
        twist: ends.map(|((_, out), _)| {
            let out = flat(out);
            out.x.atan2(out.y)
        }),
    }
}

/// A way along the bones.
struct Route {
    /// Its ends, and the joints between them.
    points: Vec<Vec3>,
    /// How much of the way there to go from the straight line.
    share: f32,
}

impl Route {
    fn length(&self, points: usize) -> f32 {
        let spans = self.points[..points].windows(2);
        spans.map(|ends| ends[0].distance(ends[1])).sum()
    }

    /// How far along it one of the joints is, from 0 to 1.
    fn joint(&self, index: usize) -> f32 {
        self.length(index + 2) / self.length(self.points.len()).max(1e-6)
    }

    /// The place this far along it, and which way it goes there.
    fn at(&self, s: f32) -> (Vec3, Vec3) {
        let mut left = s * self.length(self.points.len());
        for ends in self.points.windows(2) {
            let span = ends[1] - ends[0];
            if left <= span.length() && left > 0.0 {
                let way = span.normalize_or_zero();
                return (ends[0] + way * left, way);
            }
            left -= span.length();
        }
        let [.., before, end] = self.points[..] else {
            unreachable!("a route has two ends");
        };
        (end, (end - before).normalize_or_zero())
    }
}

/// How close two places on a strap can come, along it.
fn apart(winding: Option<&Winding>) -> f32 {
    winding.map_or(APART, |winding| 0.4 / winding.pieces as f32)
}

/// The way of a strap around the bones that it passes. See [`Armature::winding`].
///
/// [`Armature::winding`]: crate::Armature::winding
pub struct Winding {
    /// From one end to the other.
    knots: Vec<Knot>,
    /// How far around it goes, in radians.
    sweep: f32,
    /// How far from the middle it is.
    radius: f32,
    /// How long its way is.
    long: f32,
    /// Into how many pieces it is divided to follow that.
    pieces: usize,
    /// How much of the way there to go from the straight line.
    share: f32,
}

/// A place in the middle of the body, how far along it that is, which way the body goes there,
/// and one way out that does not wind around it.
type Knot = (Vec3, f32, Vec3, Vec3);

impl Winding {
    /// `points` are in the middle of the body, with the way that it goes at each. `outs` lead from
    /// there to its own ends.
    fn new(points: Vec<Vec3>, axes: Vec<Vec3>, outs: [Vec3; 2], around: f32) -> Self {
        let mut knots = Vec::with_capacity(points.len());
        let mut along = 0.0;
        let mut before = (points[0], axes[0], square(outs[0], axes[0]));
        for (point, axis) in points.into_iter().zip(axes) {
            along += before.0.distance(point);
            let out = Quat::from_rotation_arc(before.1, axis) * before.2;
            knots.push((point, along, axis, out));
            before = (point, axis, out);
        }
        let (_, axis, out) = before;
        let end = square(outs[1], axis);
        let over = axis.dot(out.cross(end)).atan2(out.dot(end));
        let sweep = over + TAU * (around - over / TAU).round();
        let radius = outs.map(|out| out.length());
        let radius = (0.5 * (radius[0] + radius[1])).max(1e-4);
        let share = (sweep.abs() - WINDS[0]) / (WINDS[1] - WINDS[0]);
        let share = share.clamp(0.0, 1.0);
        let pieces = (sweep.abs() / WOUND[0]).max(along / (WOUND[1] * radius));
        Self {
            knots,
            sweep,
            radius,
            long: along.hypot(radius * sweep).max(1e-4),
            pieces: pieces.ceil().clamp(1.0, MOST_WOUND) as usize,
            share: share * share * (3.0 - 2.0 * share),
        }
    }

    /// How many times it goes around the body, see [`Strap::around`].
    pub fn turns(&self) -> f32 {
        self.sweep / TAU
    }

    /// How far a strap comes along its way and to the side of it on a way over the body from one
    /// place to another, relative to how long it is. `bend` is where it starts from.
    fn unrolled(&self, bend: Bend, from: Vec3, to: Vec3) -> [f32; 2] {
        let (middle, out, way) = self.at(bend.at, bend.aside);
        let axis = self.axis(bend.at);
        let [a, b] = [from, to].map(|p| (p - middle).reject_from_normalized(axis));
        let turn = axis.dot(a.cross(b)).atan2(a.dot(b));
        let over = axis * (to - from).dot(axis) + axis.cross(out) * (turn * self.radius);
        let way = way / self.long;
        [over.dot(way), over.dot(way.cross(out))].map(|part| part / self.long)
    }

    /// Which way the body goes this far along it.
    fn axis(&self, s: f32) -> Vec3 {
        let (a, b, t) = self.between(s);
        a.2.lerp(b.2, t).normalize_or(a.2)
    }

    /// The places before and after that, and how far from the one to the other it is.
    fn between(&self, s: f32) -> (Knot, Knot, f32) {
        let left = s * self.knots[self.knots.len() - 1].1;
        let next = self.knots.iter().position(|knot| knot.1 > left);
        let next = next.unwrap_or(self.knots.len() - 1).max(1);
        let (a, b) = (self.knots[next - 1], self.knots[next]);
        let t = match b.1 - a.1 {
            span if span > 1e-6 => ((left - a.1) / span).clamp(0.0, 1.0),
            _ => s,
        };
        (a, b, t)
    }

    /// Where the middle of the body is this far along it, which way is out from there, and which
    /// way it goes on, as long as all of it is. `aside` is how far it is steered to the side,
    /// relative to how long it is.
    fn at(&self, s: f32, aside: f32) -> (Vec3, Vec3, Vec3) {
        let whole = self.knots[self.knots.len() - 1].1;
        let (a, b, t) = self.between(s);
        let axis = a.2.lerp(b.2, t).normalize_or(a.2);
        let level = square(a.3.lerp(b.3, t), axis);
        let on = |turn: f32| {
            let out = Quat::from_axis_angle(axis, turn) * level;
            let forth = (b.0 - a.0).try_normalize().unwrap_or(axis) * whole;
            let way = forth + axis.cross(out) * (self.radius * self.sweep);
            (out, square(way, out).normalize_or(axis) * self.long)
        };
        let (out, way) = on(s * self.sweep);
        let side = way.cross(out) * aside;
        let around = side.dot(axis.cross(out)) / self.radius;
        let (out, way) = on(s * self.sweep + around);
        (a.0.lerp(b.0, t) + axis * side.dot(axis), out, way)
    }
}

/// Points along a strap, and which way is out at each.
type Line = Vec<(Vec3, Vec3)>;

fn length(line: &[(Vec3, Vec3)]) -> f32 {
    line.windows(2).map(|p| p[0].0.distance(p[1].0)).sum()
}

/// Where the bones of a strap take a point on the resting body, and how they turn it.
fn carried(p: Vec3, out: Vec3, bed: &StrapBed<'_>) -> (Vec3, Quat) {
    let nearest = bed.bends.iter().min_by(|a, b| {
        let away = |bend: &JointBend<'_>| bend.joint[0].distance(p);
        away(a).total_cmp(&away(b))
    });
    let Some(bend) = nearest else {
        let [rest, posed] = bed.ends.map(|ends| ends[0]);
        let turn = posed.seat.turn * rest.seat.turn.inverse();
        let at = posed.seat.outside(rest.seat.inside(p));
        let rise = gap(rest.flesh, p) - gap(posed.flesh, at);
        return (at + turn * out * rise, turn);
    };
    let share = bend.share(p);
    let turn = bend.turns[0].slerp(bend.turns[1], share);
    let at = bend.joint[1] + turn * (p - bend.joint[0]);
    // Where flesh swells or thins, what lies on it comes along.
    let [before, after] = bend
        .flesh
        .map(|[rest, posed]| gap(rest, p) - gap(posed, at));
    let near = 2.0 * bend.radius;
    let rise = (before + (after - before) * share).clamp(-near, near);
    (at + turn * out * rise, turn)
}

/// Brings a point on a line that goes `way` down to `clear` above the flesh, if it is higher.
fn held_down(flesh: &[&TaperedCapsule], mut at: Vec3, clear: f32, way: Vec3) -> Vec3 {
    for _ in 0..8 {
        let off = gap(flesh, at) - clear;
        if off < 1e-5 {
            break;
        }
        at -= square(slant(flesh, at), way) * off;
    }
    at
}

/// How far a point is above some flesh.
fn gap(flesh: &[&TaperedCapsule], p: Vec3) -> f32 {
    let gaps = flesh.iter().map(|bone| {
        let distance = bone.distance(p);
        if distance.value > 0.0 {
            distance.step()
        } else {
            distance.value
        }
    });
    gaps.fold(f32::INFINITY, f32::min)
}

/// How far a piece from `a` to `b` sets out and arrives to the side, like [`bow`] has it.
fn slopes(a: Vec3, b: Vec3, ways: [Vec3; 2]) -> [Vec3; 2] {
    let axis = (b - a).normalize_or(Vec3::Y);
    ways.map(|way| {
        let slope = way.reject_from_normalized(axis) / way.dot(axis).max(0.3);
        slope.clamp_length_max(BOWS) * a.distance(b)
    })
}

/// How far a point is above some flesh, going by its shape. That is closer to how far it looks
/// than [`gap`], which never says too much.
fn height(flesh: &[&TaperedCapsule], p: Vec3) -> f32 {
    flesh.iter().fold(f32::INFINITY, |height, bone| {
        let (middle, reach) = bone.bounding_sphere();
        match p.distance(middle) - reach < height {
            true => height.min(bone.distance(p).value),
            false => height,
        }
    })
}

/// Which way is up from some flesh, where that goes over from one bone to the next within
/// `broad`, so that nothing jumps halfway between two.
fn smooth_slant(flesh: &[&TaperedCapsule], p: Vec3, broad: f32) -> Vec3 {
    let nearest = height(flesh, p);
    let up = flesh.iter().map(|bone| {
        let off = bone.distance(p).value - nearest;
        let share = (-(off.max(0.0) / broad.max(1e-5))).exp();
        match share > 1e-3 {
            true => slant(&[bone], p) * share,
            false => Vec3::ZERO,
        }
    });
    let up: Vec3 = up.sum();
    up.try_normalize().unwrap_or_else(|| slant(flesh, p))
}

/// Which way is up from some flesh.
fn slant(flesh: &[&TaperedCapsule], p: Vec3) -> Vec3 {
    let nearest = flesh
        .iter()
        .min_by(|a, b| a.distance(p).value.total_cmp(&b.distance(p).value));
    let Some(bone) = nearest else {
        return Vec3::Z;
    };
    let rise =
        |way: Vec3| bone.distance(p + way * 1e-3).value - bone.distance(p - way * 1e-3).value;
    Vec3::new(rise(Vec3::X), rise(Vec3::Y), rise(Vec3::Z)).normalize_or(Vec3::Z)
}

fn square(out: Vec3, chord: Vec3) -> Vec3 {
    let across = chord.cross(out).cross(chord).try_normalize();
    across.unwrap_or_else(|| chord.normalize_or(Vec3::X).any_orthonormal_vector())
}

/// Finds the bone under a point on the surface, and how thick it is there.
fn root(flesh: &Field, p: Vec3) -> Option<(Root, f32)> {
    let weights = flesh.weights(p, 0.0);
    let (home, _) = weights.into_iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
    if home.is_muscle {
        // It holds on to the bone under that.
        let root = Root::at_rest(flesh, flesh.at_rest(p))?;
        let thick = root.offset.length();
        return Some((root, thick));
    }
    let bone = &home.posed;
    let along = clear_of_start(bone, p);
    let (seat, rest) = (Seat::on(bone, along), Seat::on(&home.rest, along));
    let skin = flesh.settle_at_rest(rest.outside(seat.inside(p)));
    let root = Root {
        home: home.name.clone(),
        along,
        offset: rest.inside(skin),
    };
    let thick = root.offset.length();
    Some((root, thick))
}

/// How far along a bone a point is.
fn clear_of_start(bone: &TaperedCapsule, p: Vec3) -> f32 {
    match bone.coords(p).t {
        // Right at the start it would be hard to tell from the bone before.
        along if bone.length() > 0.0 => along.max(0.01),
        along => along,
    }
}
