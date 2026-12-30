//! Which flesh melts together, and which only touches.
//!
//! Flesh melts where it is connected: at the joint that two bones share, and near the
//! place where a limb leaves the body. Everywhere else it touches: each side keeps its
//! own shape, a crease runs between them, and what they squeeze out bulges beside it.
//!
//! The blend itself knows nothing of this. [`Layout::new`] sorts parts into groups in
//! which everything may melt, and the body is whatever is nearest of all groups. A part
//! can be in several of them. As long as nothing touches there is one group with
//! everything in it, and a group only splits when two parts come close enough for their
//! blend to matter, so nothing jumps while a limb moves.

use std::{
    collections::{BTreeSet, HashMap, HashSet, VecDeque},
    sync::Arc,
};

use glam::Vec3;
use rayon::prelude::*;

use crate::{
    Fold, Part, Rooting, TaperedCapsule,
    memo::{BuildMixer, Digest, Key, Memo},
};

/// What two bones that touch squeeze out.
static SQUEEZED: Memo<Option<Squeeze>, 8192> = Memo::new();
/// How deep two bones are in each other at rest.
static BUILT: Memo<f32, 8192> = Memo::new();

/// How far from the place where it leaves the body a limb still melts with it, relative
/// to its thickness there. More is left to melt on one that sticks straight out, because
/// only its root is near the body, and less on one that lies against it.
const ROOM_ASIDE: f32 = 0.7;
const ROOM_OUT: f32 = 1.8;
/// Which way it has to point for that, as the cosine of the angle from straight out.
const OUT: [f32; 2] = [0.7, 0.97];
/// The same along a single limb, relative to its thickness and softness.
const ROOM_ALONG: f32 = 3.0;
/// A blend changes the flesh a little further out than its own softness.
const MARGIN: f32 = 1.3;
/// The most groups there can be. Each has at least one pair that is in no other.
const MOST_GROUPS: usize = 32;
/// How many parts away from what is touching a group still has to look the same.
const RINGS: usize = 1;

/// How high the flesh rises beside a crease, relative to how deep the two sides would be
/// in each other, and at most, relative to the thinner side.
const RISE: f32 = 0.8;
const RISE_MOST: f32 = 0.4;
/// How far from the crease it does, relative to half the width of the place that touches.
const WIDTH: f32 = 0.6;
const SAMPLES: usize = 24;

/// Where a limb leaves the bone before it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Mount {
    pub bone: usize,
    /// How far along that bone.
    pub at: f32,
}

/// A bone as the artist sees it. The two halves of a muscled one count as one.
#[derive(Clone, Debug)]
pub(crate) struct Limb {
    pub mount: Option<Mount>,
    /// Whether this only connects a limb to the side of the body.
    pub is_stub: bool,
    /// Where it starts at rest, and which way it goes.
    pub start: Vec3,
    pub axis: Vec3,
    /// How thick it is where it starts.
    pub radius: f32,
    pub softness: f32,
    /// How straight it sticks out of the body in the pose, as the cosine of the angle.
    pub out: f32,
    /// How deep it starts inside the body.
    pub buried: f32,
    /// How much flesh gives here when it is squeezed.
    pub give: f32,
    /// Limbs with the same number are pieces of one. See [`Anatomy::fused`].
    pub piece_of: usize,
}

impl Limb {
    /// How far along it, it melts with the body that it leaves.
    fn room(&self) -> f32 {
        let out = ease((self.out - OUT[0]) / (OUT[1] - OUT[0]));
        let far = ROOM_OUT * self.radius + MARGIN * self.softness;
        let near = ROOM_ASIDE * self.radius;
        self.buried + near + (far - near) * out
    }
}

/// How two bones are connected.
#[derive(Clone, Copy, Debug)]
enum Bond {
    /// They melt wherever they meet.
    Melts,
    /// They are a little further apart on one limb. They may melt, but do not have to if
    /// one of them touches something that the other melts with.
    May,
    /// They melt no further than this from where each of them starts. The body that a
    /// limb comes out of has no such end.
    Near([Option<f32>; 2]),
    Touches,
}

/// What the parts of a field belong to.
#[derive(Clone, Debug, Default)]
pub(crate) struct Anatomy {
    pub limbs: Vec<Limb>,
    /// For each part: the bones it holds on to, of which the first is its own. Only a
    /// strap has more than one.
    pub owners: Vec<Vec<usize>>,
    /// Pairs of whole limbs that melt wherever they meet.
    pub fused: Vec<[usize; 2]>,
}

impl Anatomy {
    /// The way from the root to a bone: every bone on it, and how far along that one the
    /// way leaves it.
    fn way(&self, bone: usize) -> Vec<Mount> {
        let next = |mount: &Mount| self.limbs[mount.bone].mount;
        let mut way: Vec<_> = std::iter::successors(self.limbs[bone].mount, next).collect();
        way.reverse();
        way
    }

    fn bond(&self, [a, b]: [usize; 2], ways: &[Vec<Mount>]) -> Bond {
        if self.is_fused([a, b]) {
            return Bond::Melts;
        }
        self.grown([a, b], ways)
    }

    /// Whether the limbs of two bones melt because the artist says so.
    fn is_fused(&self, bones: [usize; 2]) -> bool {
        let pieces = bones.map(|bone| self.limbs[bone].piece_of);
        let is_it = |pair: &[usize; 2]| *pair == pieces || [pair[1], pair[0]] == pieces;
        self.fused.iter().any(is_it)
    }

    /// How two bones are connected before anything is fused.
    fn grown(&self, [a, b]: [usize; 2], ways: &[Vec<Mount>]) -> Bond {
        let limbs = [&self.limbs[a], &self.limbs[b]];
        // Stubs are inside the body, so getting past one takes no room.
        let length = |mount: &Mount| {
            let is_stub = self.limbs[mount.bone].is_stub;
            if is_stub { 0.0 } else { mount.at }
        };
        let whole = |way: &[Mount]| -> f32 { way.iter().map(length).sum() };
        // A limb and the one that it comes out of.
        for (own, other, is_first) in [(a, b, true), (b, a, false)] {
            let way = &ways[own];
            let (stub, after) = if self.limbs[own].is_stub {
                (own, 0.0)
            } else {
                let is_stub = |mount: &Mount| self.limbs[mount.bone].is_stub;
                let Some(last) = way.iter().rposition(is_stub) else {
                    continue;
                };
                (way[last].bone, whole(&way[last..]))
            };
            let host = self.limbs[stub].mount.map_or(0, |mount| mount.bone);
            if self.limbs[host].piece_of != self.limbs[other].piece_of {
                continue;
            }
            if stub == own {
                return Bond::Melts;
            }
            let room = self.limbs[own].room() - after;
            return match room > 0.0 {
                true if is_first => Bond::Near([Some(room), None]),
                true => Bond::Near([None, Some(room)]),
                false => Bond::Touches,
            };
        }
        // How far apart they are along the bones between them.
        let on_way = |on: usize, off: usize| ways[off].iter().position(|m| m.bone == on);
        let stubs = |way: &[Mount]| way.iter().filter(|m| self.limbs[m.bone].is_stub).count();
        let own_stubs = limbs.iter().filter(|limb| limb.is_stub).count();
        let (apart, aside) = if let Some(i) = on_way(a, b) {
            let between = &ways[b][i + 1..];
            (whole(between), stubs(between) + own_stubs)
        } else if let Some(i) = on_way(b, a) {
            let between = &ways[a][i + 1..];
            (whole(between), stubs(between) + own_stubs)
        } else {
            let [to_a, to_b] = [&ways[a], &ways[b]];
            let shared = to_a.iter().zip(to_b).take_while(|(x, y)| x.bone == y.bone);
            let shared = shared.count();
            let [rest_a, rest_b] = [&to_a[shared..], &to_b[shared..]];
            let mut apart = whole(rest_a) + whole(rest_b);
            if let Some(last) = shared.checked_sub(1) {
                apart += (to_a[last].at - to_b[last].at).abs();
            }
            (apart, stubs(rest_a) + stubs(rest_b) + own_stubs)
        };
        let [radius, softness] = [
            limbs[0].radius.min(limbs[1].radius),
            limbs[0].softness.max(limbs[1].softness),
        ];
        if aside > 0 {
            // Two limbs that leave the body side by side melt where they do.
            // Each as far as it melts with the body, or they would need different pieces
            // of themselves for either.
            if apart < ROOM_ASIDE * radius {
                Bond::Near(limbs.map(|limb| Some(limb.room())))
            } else {
                Bond::Touches
            }
        } else {
            // Further along than this they are only close if the limb doubles back.
            let room = ROOM_ALONG * (radius + softness);
            if apart <= 0.4 * room {
                Bond::Melts
            } else if apart <= room {
                Bond::May
            } else {
                Bond::Touches
            }
        }
    }
}

/// A part in a group. Only the piece of its bone within `span` counts, from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Member {
    pub part: usize,
    pub span: [f32; 2],
}

const WHOLE: [f32; 2] = [0.0, 1.0];

impl Member {
    pub(crate) fn whole(part: usize) -> Self {
        Self { part, span: WHOLE }
    }
}

/// How the parts of a field go together in one pose.
#[derive(Clone, Debug, Default)]
pub(crate) struct Layout {
    /// The members of each group, in blend order.
    pub groups: Vec<Vec<Member>>,
    /// The flesh that is squeezed out where parts touch.
    pub contacts: Vec<Fold>,
    kin: Option<Arc<Kin>>,
}

/// What may melt with what, whatever the pose.
#[derive(Debug)]
struct Kin {
    anatomy: Anatomy,
    ways: Vec<Vec<Mount>>,
    /// Where each part starts and ends along its own bone, at rest.
    along: Vec<[f32; 2]>,
}

impl Layout {
    /// What the parts belong to, unless they all melt together.
    pub fn anatomy(&self) -> Option<&Anatomy> {
        self.kin.as_ref().map(|kin| &kin.anatomy)
    }
}

impl Kin {
    /// How two bones are connected.
    fn between(&self, a: usize, b: usize) -> Bond {
        if a == b {
            return Bond::Melts;
        }
        self.anatomy.bond([a, b], &self.ways)
    }

    /// The closest bond between two parts, which takes the bone of each as the first of its
    /// pair.
    fn bond(&self, a: usize, b: usize) -> Bond {
        self.bond_from(a, b, &mut |a, b| self.between(a, b))
    }

    /// The same, from somebody who knows how two bones are connected.
    fn bond_from(
        &self,
        a: usize,
        b: usize,
        between: &mut impl FnMut(usize, usize) -> Bond,
    ) -> Bond {
        let (on_a, on_b) = (&self.anatomy.owners[a], &self.anatomy.owners[b]);
        if on_a.iter().any(|bone| on_b.contains(bone)) {
            return Bond::Melts;
        }
        let bond = between(on_a[0], on_b[0]);
        // What a strap ties together, it melts into.
        let mut reaches = |own: &[usize], other: usize| {
            let mut own = own.iter().skip(1);
            own.any(|bone| matches!(between(*bone, other), Bond::Melts))
        };
        if reaches(on_a, on_b[0]) || reaches(on_b, on_a[0]) {
            return Bond::Melts;
        }
        bond
    }

    /// The piece of a part that is within `room` of the start of its bone.
    fn span(&self, part: usize, room: Option<f32>) -> [f32; 2] {
        let Some(room) = room else {
            return WHOLE;
        };
        let [from, to] = self.along[part];
        let run = to - from;
        // Getting to the end of a stub takes no room.
        if self.anatomy.limbs[self.anatomy.owners[part][0]].is_stub {
            return WHOLE;
        }
        if run.abs() < 1e-6 {
            return if from.abs() <= room { WHOLE } else { [0.0; 2] };
        }
        let ends = [-room, room].map(|end| ((end - from) / run).clamp(0.0, 1.0));
        [ends[0].min(ends[1]), ends[0].max(ends[1])]
    }
}

fn is_empty(span: [f32; 2]) -> bool {
    span[1] - span[0] < 1e-4
}

fn within(inner: [f32; 2], outer: [f32; 2]) -> bool {
    inner[0] >= outer[0] - 1e-6 && inner[1] <= outer[1] + 1e-6
}

/// The bones of the parts as fat line segments, for telling what is close to what.
struct Bounds {
    ends: Vec<[Vec3; 2]>,
    reach: Vec<f32>,
    softness: Vec<f32>,
}

impl Bounds {
    fn new(parts: &[Part]) -> Self {
        let ends = parts
            .iter()
            .map(|part| [part.posed.start(), part.posed.end()]);
        let reach = parts.iter().map(|part| {
            let (_, sphere) = part.posed.bounding_sphere();
            sphere - 0.5 * part.posed.length()
        });
        Self {
            ends: ends.collect(),
            reach: reach.collect(),
            softness: parts.iter().map(|part| part.softness).collect(),
        }
    }

    /// Pairs of parts that [`meet`](Self::meet), which are all that can
    /// [`overlap`](Self::overlap). The first of a pair comes before the second, and so do
    /// the pairs.
    fn close(&self) -> Vec<(usize, usize)> {
        let boxes = self.ends.iter().zip(&self.reach).zip(&self.softness);
        let boxes: Vec<[Vec3; 2]> = boxes
            .map(|(([from, to], reach), softness)| {
                // Rounding must not leave out any.
                let out = Vec3::splat(1.001 * (reach + MARGIN * softness) + 1e-5);
                [from.min(*to) - out, from.max(*to) + out]
            })
            .collect();
        let whole = boxes
            .iter()
            .fold([Vec3::INFINITY, Vec3::NEG_INFINITY], |[low, high], b| {
                [low.min(b[0]), high.max(b[1])]
            });
        // Goes along the way in which the body is longest.
        let axis = (whole[1] - whole[0]).max_position();
        let mut order: Vec<usize> = (0..boxes.len()).collect();
        order.sort_by(|a, b| boxes[*a][0][axis].total_cmp(&boxes[*b][0][axis]));
        let mut open: Vec<usize> = Vec::new();
        let mut close = Vec::new();
        for b in order {
            let [low, high] = boxes[b];
            open.retain(|a| boxes[*a][1][axis] >= low[axis]);
            for a in &open {
                let [from, to] = boxes[*a];
                let is_near = from.cmple(high).all() && to.cmpge(low).all();
                let pair = (b.min(*a), b.max(*a));
                if is_near && self.meet(pair.0, WHOLE, pair.1, WHOLE) {
                    close.push(pair);
                }
            }
            open.push(b);
        }
        // There are too many to compare them with each other.
        let close = in_order(&close, boxes.len(), |pair| pair.1);
        in_order(&close, boxes.len(), |pair| pair.0)
    }

    /// Whether these pieces of two parts are so close that they change each other's
    /// surface.
    fn meet(&self, a: usize, on_a: [f32; 2], b: usize, on_b: [f32; 2]) -> bool {
        let piece = |part: usize, span: [f32; 2]| {
            let [from, to] = self.ends[part];
            span.map(|t| from.lerp(to, t))
        };
        let soft = MARGIN * self.softness[a].max(self.softness[b]);
        let reach = self.reach[a] + self.reach[b] + soft;
        between(piece(a, on_a), piece(b, on_b)) < reach
    }

    /// Whether the flesh of two parts can be in the same place.
    fn overlap(&self, a: usize, b: usize) -> bool {
        between(self.ends[a], self.ends[b]) < self.reach[a] + self.reach[b]
    }

    /// Whether what is left of `b` outside `span` meets `a`.
    fn meet_outside(&self, a: usize, b: usize, span: [f32; 2]) -> bool {
        let before = [0.0, span[0]];
        let after = [span[1], 1.0];
        let whole = is_empty(span);
        whole && self.meet(a, WHOLE, b, WHOLE)
            || !whole && !is_empty(before) && self.meet(a, WHOLE, b, before)
            || !whole && !is_empty(after) && self.meet(a, WHOLE, b, after)
    }
}

/// Sorts pairs by a number below `count`. Those with the same one stay in their order.
fn in_order(
    pairs: &[(usize, usize)],
    count: usize,
    number: impl Fn(&(usize, usize)) -> usize,
) -> Vec<(usize, usize)> {
    let mut starts = vec![0; count + 1];
    for pair in pairs {
        starts[number(pair) + 1] += 1;
    }
    for i in 0..count {
        starts[i + 1] += starts[i];
    }
    let mut sorted = vec![(0, 0); pairs.len()];
    for pair in pairs {
        let next = &mut starts[number(pair)];
        sorted[*next] = *pair;
        *next += 1;
    }
    sorted
}

/// Distance between two line segments.
fn between([a0, a1]: [Vec3; 2], [b0, b1]: [Vec3; 2]) -> f32 {
    let (u, v, w) = (a1 - a0, b1 - b0, a0 - b0);
    let (a, b, c) = (u.length_squared(), u.dot(v), v.length_squared());
    let (d, e) = (u.dot(w), v.dot(w));
    let det = a * c - b * b;
    let over = |x: f32, y: f32| {
        if y > 1e-12 {
            (x / y).clamp(0.0, 1.0)
        } else {
            0.0
        }
    };
    let s = if det > 1e-9 * a * c {
        over(b * e - c * d, det)
    } else {
        0.0
    };
    let t = over(b * s + e, c);
    let s = over(b * t - d, a);
    (w + u * s - v * t).length()
}

impl Layout {
    /// Everything melts, as in a field that knows of no anatomy.
    pub fn melted(parts: usize) -> Self {
        Self {
            groups: vec![(0..parts).map(Member::whole).collect()],
            contacts: Vec::new(),
            kin: None,
        }
    }

    pub fn new(anatomy: Anatomy, parts: &[Part]) -> Self {
        debug_assert_eq!(anatomy.owners.len(), parts.len());
        let along = parts.iter().zip(&anatomy.owners).map(|(part, owners)| {
            let limb = &anatomy.limbs[owners[0]];
            [part.rest.start(), part.rest.end()].map(|p| (p - limb.start).dot(limb.axis))
        });
        let kin = Kin {
            along: along.collect(),
            ways: (0..anatomy.limbs.len())
                .map(|bone| anatomy.way(bone))
                .collect(),
            anatomy,
        };
        let bounds = Bounds::new(parts);
        let close = bounds.close();
        let mut groups = Sorter::new(&kin, &bounds, &close).sort();
        for group in &mut groups {
            group.retain(|member| parts[member.part].rooting != Rooting::Hidden);
        }
        groups.retain(|group| !group.is_empty());
        let contacts = if groups.len() > 1 {
            contacts(&kin, &bounds, &close, parts)
        } else {
            Vec::new()
        };
        Self {
            groups,
            contacts,
            kin: Some(Arc::new(kin)),
        }
    }

    /// Where limbs run into each other, once for each two.
    pub fn meetings(&self, parts: &[Part]) -> Vec<Meeting> {
        let Some(kin) = &self.kin else {
            return Vec::new();
        };
        let limb = |bone: usize| -> Arc<str> {
            let piece = kin.anatomy.limbs[bone].piece_of;
            let is_own = |(owners, part): &(&Vec<usize>, &Part)| {
                kin.anatomy.limbs[owners[0]].piece_of == piece && !part.is_muscle
            };
            let mut own = kin.anatomy.owners.iter().zip(parts).filter(is_own);
            let name = own.next().map_or("", |(_, part)| &*part.name);
            name.split('.').next().unwrap_or_default().into()
        };
        let mut found: Vec<(Meeting, f32)> = Vec::new();
        let bounds = Bounds::new(parts);
        for (bones, Squeeze { fold, .. }) in
            presses(kin, &bounds, &bounds.close(), parts, |_| false)
        {
            let mut limbs = bones.map(limb);
            limbs.sort();
            let meeting = Meeting {
                at: fold.center,
                limbs,
                is_fused: kin.anatomy.is_fused(bones),
            };
            let size = fold.reach();
            match found.iter_mut().find(|(m, _)| m.limbs == meeting.limbs) {
                Some(known) if known.1 < size => *known = (meeting, size),
                Some(_) => {}
                None => found.push((meeting, size)),
            }
        }
        found.into_iter().map(|(meeting, _)| meeting).collect()
    }

    /// Whether skin runs on from one part to the other. Two limbs that leave the body side
    /// by side melt there, but neither carries the skin of the other along.
    pub fn is_skin_shared(&self, a: usize, b: usize) -> bool {
        let bond = self.kin.as_ref().map(|kin| kin.bond(a, b));
        !matches!(bond, Some(Bond::Touches | Bond::Near([Some(_), Some(_)])))
    }

    /// Whether two parts are one piece of flesh around `p`, and do not just touch there.
    pub fn is_whole(&self, parts: &[Part], a: usize, b: usize, p: Vec3) -> bool {
        let Some(kin) = &self.kin else {
            return true;
        };
        match kin.bond(a, b) {
            Bond::Melts | Bond::May => true,
            Bond::Touches => false,
            Bond::Near(rooms) => [(a, rooms[0]), (b, rooms[1])].iter().all(|(part, room)| {
                let [from, to] = kin.along[*part];
                let here = from + (to - from) * parts[*part].posed.coords(p).t;
                // A crease fades in over some way past the end.
                room.is_none_or(|room| here.abs() < 1.5 * room)
            }),
        }
    }
}

/// What a part and another one near it mean to each other. A pair without one melts and
/// has no limits.
struct Tie {
    other: usize,
    /// How much of the other may be in a group with all of this one, and the other way
    /// around.
    limits: [[f32; 2]; 2],
    /// How much has to be for the two to melt as they should, the same way.
    needs: [[f32; 2]; 2],
    touches: bool,
}

/// Puts parts into groups.
struct Sorter<'a> {
    bounds: &'a Bounds,
    count: usize,
    /// For each part.
    ties: Vec<Vec<Tie>>,
    /// Pairs that melt, for each part.
    near: Vec<Vec<usize>>,
    /// Those that do not have to, in order.
    loose: Vec<(usize, usize)>,
}

/// Parts that melt together, while they are being collected.
struct Group {
    members: Vec<Member>,
    /// How much of each part is in it.
    spans: Vec<Option<[f32; 2]>>,
}

impl Group {
    fn new(count: usize) -> Self {
        Self {
            members: Vec::new(),
            spans: vec![None; count],
        }
    }

    fn push(&mut self, member: Member) {
        self.spans[member.part] = Some(member.span);
        self.members.push(member);
    }

    fn truncate(&mut self, len: usize) {
        for member in self.members.drain(len..) {
            self.spans[member.part] = None;
        }
    }
}

impl<'a> Sorter<'a> {
    /// `close` has all pairs that meet, in order.
    fn new(kin: &Kin, bounds: &'a Bounds, close: &[(usize, usize)]) -> Self {
        let count = kin.anatomy.owners.len();
        let none = |_| Vec::new();
        let mut ties: Vec<Vec<Tie>> = (0..count).map(none).collect();
        let mut near = vec![Vec::new(); count];
        let mut loose = Vec::new();
        // Many parts lie on the same few bones.
        let mut known: HashMap<[usize; 2], Bond, BuildMixer> = HashMap::default();
        let mut between = |a: usize, b: usize| {
            let bond = known.entry([a, b]);
            *bond.or_insert_with(|| kin.between(a, b))
        };
        for &(a, b) in close {
            let mut tie =
                |[of_a, of_b]: [[f32; 2]; 2], [most_a, most_b]: [[f32; 2]; 2], touches| {
                    ties[a].push(Tie {
                        other: b,
                        limits: [most_b, most_a],
                        needs: [of_b, of_a],
                        touches,
                    });
                    ties[b].push(Tie {
                        other: a,
                        limits: [most_a, most_b],
                        needs: [of_a, of_b],
                        touches,
                    });
                };
            match kin.bond_from(a, b, &mut between) {
                Bond::Melts => {}
                Bond::May => {
                    loose.push((a, b));
                }
                Bond::Touches => {
                    tie([WHOLE; 2], [WHOLE; 2], true);
                    continue;
                }
                Bond::Near(rooms) => {
                    let spans = [kin.span(a, rooms[0]), kin.span(b, rooms[1])];
                    if spans.into_iter().any(is_empty) {
                        // One of them is altogether too far along.
                        tie([WHOLE; 2], [WHOLE; 2], true);
                        continue;
                    }
                    let most = [(b, a, spans[0]), (a, b, spans[1])].map(|(from, to, span)| {
                        if bounds.meet_outside(from, to, span) {
                            span
                        } else {
                            WHOLE
                        }
                    });
                    tie(spans, most, false);
                }
            }
            near[a].push(b);
            near[b].push(a);
        }
        Self {
            bounds,
            count,
            ties,
            near,
            loose,
        }
    }

    /// How much of a part can join a group.
    fn fit(&self, group: &Group, part: usize) -> [f32; 2] {
        let mut span = WHOLE;
        let ties = self.ties[part].iter();
        let ties = ties.filter_map(|tie| Some((tie, group.spans[tie.other]?)));
        for (tie, there) in ties.clone() {
            let [of_other, of_own] = tie.limits;
            if !within(there, of_other) {
                return [0.0; 2];
            }
            span = [span[0].max(of_own[0]), span[1].min(of_own[1])];
            if is_empty(span) {
                return [0.0; 2];
            }
        }
        for (tie, there) in ties {
            if tie.touches && self.bounds.meet(tie.other, there, part, span) {
                return [0.0; 2];
            }
        }
        span
    }

    /// Whether a group has a pair as it should be: whole, or cut short no more than it
    /// must be.
    fn covers(&self, group: &Group, a: usize, b: usize) -> bool {
        let (Some(on_a), Some(on_b)) = (group.spans[a], group.spans[b]) else {
            return false;
        };
        let tie = self.ties[a].iter().find(|tie| tie.other == b);
        let [of_b, of_a] = tie.map_or([WHOLE; 2], |tie| tie.needs);
        within(of_a, on_a) && within(of_b, on_b)
    }

    fn sort(&self) -> Vec<Vec<Member>> {
        let mut main = Group::new(self.count);
        for part in 0..self.count {
            let span = self.fit(&main, part);
            if !is_empty(span) {
                main.push(Member { part, span });
            }
        }
        // Pairs that melt and are not together yet. A part paired with itself only has to
        // be somewhere.
        let pairs = (0..self.count).flat_map(|a| {
            let after = self.near[a].iter().filter(move |b| **b > a);
            std::iter::once((a, a)).chain(after.map(move |b| (a, *b)))
        });
        let mut missing: Vec<_> = pairs
            .filter(|pair| {
                !self.covers(&main, pair.0, pair.1) && self.loose.binary_search(pair).is_err()
            })
            .collect();
        let mut groups = vec![main.members];
        while !missing.is_empty() && groups.len() < MOST_GROUPS {
            // As much as fits goes in each, because groups cost more than parts.
            let mut group = Group::new(self.count);
            let wanted: HashSet<_> = missing.iter().copied().collect();
            for pair in &missing {
                self.add(&mut group, [pair.0, pair.1], &wanted);
            }
            missing.retain(|(a, b)| !self.covers(&group, *a, *b));
            group.members.sort_by_key(|member| member.part);
            groups.push(group.members);
        }
        groups
    }

    /// Adds a pair to a group if it fits, with whatever changes how that looks.
    fn add(&self, group: &mut Group, [a, b]: [usize; 2], missing: &HashSet<(usize, usize)>) {
        if self.covers(group, a, b) {
            return;
        }
        let before = group.members.len();
        for part in [a, b] {
            if group.spans[part].is_none() {
                let span = self.fit(group, part);
                group.push(Member { part, span });
            }
        }
        if !self.covers(group, a, b) {
            group.truncate(before);
            return;
        }
        let mut queue = VecDeque::from([(a, 0), (b, 0)]);
        while let Some((part, ring)) = queue.pop_front() {
            for &other in &self.near[part] {
                if group.spans[other].is_some() {
                    continue;
                }
                let is_new = missing.contains(&(part.min(other), part.max(other)));
                let ring = if is_new { 0 } else { ring + 1 };
                if ring > RINGS {
                    continue;
                }
                let span = self.fit(group, other);
                if !is_empty(span) {
                    group.push(Member { part: other, span });
                    queue.push_back((other, ring));
                }
            }
        }
    }
}

/// The flesh of one bone.
struct Side<'a> {
    /// Each with a sphere around it.
    flesh: Vec<(&'a TaperedCapsule, (Vec3, f32))>,
    /// The bones themselves without what lies on them, and where they are along the
    /// whole.
    core: Vec<(&'a TaperedCapsule, [f32; 2])>,
}

impl<'a> Side<'a> {
    /// From each part, where it is along the bone and whether it only lies on it.
    fn new(parts: impl Iterator<Item = (&'a TaperedCapsule, [f32; 2], bool)>) -> Self {
        let (mut flesh, mut core) = (Vec::new(), Vec::new());
        for (capsule, along, is_muscle) in parts {
            flesh.push((capsule, capsule.bounding_sphere()));
            if !is_muscle {
                core.push((capsule, along));
            }
        }
        core.sort_by(|a, b| a.1[0].total_cmp(&b.1[0]));
        Self { flesh, core }
    }

    fn height(&self, p: Vec3) -> f32 {
        let mut nearest = f32::INFINITY;
        for (capsule, (center, radius)) in &self.flesh {
            // Outside of its sphere it cannot be closer than that.
            if p.distance(*center) - radius < nearest.max(0.0) {
                nearest = nearest.min(capsule.distance(p).value);
            }
        }
        nearest
    }

    /// The nearest place on the bone, and how far along that is.
    fn nearest(&self, p: Vec3) -> (Vec3, f32) {
        let places = self.core.iter().map(|(capsule, [from, to])| {
            let bone = capsule.end() - capsule.start();
            let t = (p - capsule.start()).dot(bone) / bone.length_squared().max(1e-12);
            let t = t.clamp(0.0, 1.0);
            (capsule.start() + bone * t, from + (to - from) * t)
        });
        let nearer = places.min_by(|a, b| a.0.distance(p).total_cmp(&b.0.distance(p)));
        nearer.expect("a bone has a core")
    }

    /// A place partway along the whole bone.
    fn at(&self, t: f32) -> Vec3 {
        let (first, last) = (self.core[0].1[0], self.core[self.core.len() - 1].1[1]);
        let here = first + (last - first) * t;
        let on = |(_, [_, to]): &&(&TaperedCapsule, [f32; 2])| here <= *to;
        let (capsule, [from, to]) = self
            .core
            .iter()
            .find(on)
            .unwrap_or(&self.core[self.core.len() - 1]);
        let t = ((here - from) / (to - from).max(1e-12)).clamp(0.0, 1.0);
        capsule.start().lerp(capsule.end(), t)
    }
}

/// Where two limbs run into each other.
#[derive(Clone, Debug, PartialEq)]
pub struct Meeting {
    /// Inside the flesh, in the middle of where they do.
    pub at: Vec3,
    /// The first part of their joints' names, as in
    /// [`Armature::fuses`](crate::Armature::fuses).
    pub limbs: [Arc<str>; 2],
    /// Whether they melt there. If not, they only touch.
    pub is_fused: bool,
}

/// What two limbs that run into each other squeeze out.
#[derive(Clone, Copy, Debug)]
struct Squeeze {
    /// As if nothing of it was there at rest.
    fold: Fold,
    /// How deep they are in each other.
    depth: f32,
    /// How high the flesh rises for each unit of that, and at most.
    rise: [f32; 2],
}

impl Squeeze {
    /// What is left of it for limbs that are this deep in each other at rest.
    ///
    /// A body that is built out of limbs that overlap is not squeezed. Only what a pose
    /// adds to that is.
    fn beyond(mut self, built: f32) -> Option<Fold> {
        let [each, most] = self.rise;
        let more = self.depth - built;
        self.fold.height = (each * more).min(most);
        (more > 1e-6).then_some(self.fold)
    }
}

/// Finds where bones touch that do not melt, and what that squeezes out.
fn contacts(kin: &Kin, bounds: &Bounds, close: &[(usize, usize)], parts: &[Part]) -> Vec<Fold> {
    let melts = |bones: [usize; 2]| kin.anatomy.is_fused(bones);
    let found = presses(kin, bounds, close, parts, melts);
    let members = |bone: usize| {
        let own = (0..parts.len()).filter(move |part| kin.anatomy.owners[*part][0] == bone);
        own.map(|part| (&parts[part].rest, kin.along[part], parts[part].is_muscle))
    };
    let left = found.into_par_iter().filter_map(|(bones, squeeze)| {
        let rooms = rooms(kin.anatomy.grown(bones, &kin.ways));
        let mut digest = Digest::new();
        for bone in bones {
            digest.put(members(bone).count());
            for (rest, along, is_muscle) in members(bone) {
                rest.digest(&mut digest);
                digest.put(is_muscle);
                for end in along {
                    digest.put(end.to_bits());
                }
            }
        }
        for room in rooms {
            digest.put(room.map(f32::to_bits));
        }
        let key = digest.key();
        let built = BUILT.known(&key).unwrap_or_else(|| {
            let sides = bones.map(|bone| Side::new(members(bone)));
            let built = contact(&sides, rooms, 1.0).map_or(0.0, |squeeze| squeeze.depth);
            BUILT.keep(key, built);
            built
        });
        squeeze.beyond(built)
    });
    left.collect()
}

/// Finds where bones run into each other that would not melt by themselves. Those that
/// `skip` picks out are left out. `close` has all pairs of parts that can overlap.
fn presses(
    kin: &Kin,
    bounds: &Bounds,
    close: &[(usize, usize)],
    parts: &[Part],
    skip: impl Fn([usize; 2]) -> bool,
) -> Vec<([usize; 2], Squeeze)> {
    let anatomy = &kin.anatomy;
    let bone = |part: usize| anatomy.owners[part][0];
    let mut members = vec![Vec::new(); anatomy.limbs.len()];
    for part in 0..parts.len() {
        members[bone(part)].push(part);
    }
    // In order, so that it does not matter in which the parts come.
    let pairs = close.iter().filter_map(|&(x, y)| {
        let [x, y] = if bone(x) < bone(y) { [x, y] } else { [y, x] };
        let bones = [bone(x), bone(y)];
        let is_stub = bones.iter().any(|bone| anatomy.limbs[*bone].is_stub);
        (bones[0] < bones[1] && !is_stub && bounds.overlap(x, y)).then_some(bones)
    });
    let pairs: BTreeSet<_> = pairs.collect();

    // All that goes into a side.
    let mut keys: Vec<Option<Key>> = vec![None; parts.len()];
    let mut key = |part: usize| {
        *keys[part].get_or_insert_with(|| {
            let mut digest = Digest::new();
            parts[part].posed.digest(&mut digest);
            let digest = digest.numbers(kin.along[part]);
            digest.put(parts[part].is_muscle).key()
        })
    };
    let has_core = |bone: usize| members[bone].iter().any(|part| !parts[*part].is_muscle);
    let mut found = Vec::new();
    for bones in pairs {
        let bond = anatomy.grown(bones, &kin.ways);
        if matches!(bond, Bond::Melts | Bond::May) || skip(bones) {
            continue;
        }
        if !bones.into_iter().all(has_core) {
            continue;
        }
        let rooms = rooms(bond);
        let give = 0.5 * (anatomy.limbs[bones[0]].give + anatomy.limbs[bones[1]].give);
        let mut digest = Digest::new();
        for bone in bones {
            digest.put(members[bone].len());
            for part in &members[bone] {
                digest.put(key(*part));
            }
        }
        for room in rooms {
            digest.put(room.map(f32::to_bits));
        }
        let key = digest.number(give).key();
        found.push((bones, rooms, give, key, SQUEEZED.known(&key)));
    }

    let side = |bone: usize| {
        let near = members[bone].iter().map(|part| &parts[*part]);
        let along = members[bone].iter().map(|part| kin.along[*part]);
        Side::new(
            near.zip(along)
                .map(|(part, along)| (&part.posed, along, part.is_muscle)),
        )
    };
    let new = found.par_iter_mut().filter(|(.., fold)| fold.is_none());
    new.for_each(|(bones, rooms, give, key, fold)| {
        let squeezed = contact(&bones.map(side), *rooms, *give);
        SQUEEZED.keep(*key, squeezed);
        *fold = Some(squeezed);
    });
    let folds = found.into_iter();
    folds
        .filter_map(|(bones, .., fold)| Some((bones, fold??)))
        .collect()
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How far along each of two bones their flesh may melt.
fn rooms(bond: Bond) -> [Option<f32>; 2] {
    match bond {
        Bond::Near(rooms) => rooms,
        _ => [Some(0.0); 2],
    }
}

/// Looks along each of the two bones and goes by both, so that it makes no difference
/// which is which. The two sides of a creature would come out different otherwise.
fn contact([a, b]: &[Side<'_>; 2], rooms: [Option<f32>; 2], give: f32) -> Option<Squeeze> {
    let one = contact_along([a, b], rooms, give);
    let two = contact_along([b, a], [rooms[1], rooms[0]], give);
    let (Some(one), Some(two)) = (one, two) else {
        return one.or(two);
    };
    let alike = |v: Vec3, to: Vec3| if v.dot(to) < 0.0 { -v } else { v };
    let normal = one.fold.normal + alike(two.fold.normal, one.fold.normal);
    let fold = Fold {
        center: one.fold.center.midpoint(two.fold.center),
        along: one
            .fold
            .along
            .midpoint(alike(two.fold.along, one.fold.along)),
        radius: 0.5 * (one.fold.radius + two.fold.radius),
        normal: normal.normalize_or(one.fold.normal),
        height: 0.5 * (one.fold.height + two.fold.height),
        width: 0.5 * (one.fold.width + two.fold.width),
    };
    Some(Squeeze {
        fold,
        depth: 0.5 * (one.depth + two.depth),
        rise: [0, 1].map(|i| 0.5 * (one.rise[i] + two.rise[i])),
    })
}

/// Where between 0 and 1 something that rises gets to 0. If it does not, the end where it is
/// closest to that.
fn halfway(height: impl Fn(f32) -> f32) -> f32 {
    let (mut low, mut high) = ((0.0, height(0.0)), (1.0, height(1.0)));
    if low.1 >= 0.0 {
        return low.0;
    }
    if high.1 <= 0.0 {
        return high.0;
    }
    // On a straight line between the two, which gives an end that stays put less weight each
    // time.
    let mut was_low = None;
    for _ in 0..12 {
        let t = low.0 + (high.0 - low.0) * low.1 / (low.1 - high.1);
        let here = height(t);
        if here.abs() < 1e-7 || high.0 - low.0 < 1e-5 {
            return t;
        }
        let is_low = here < 0.0;
        if is_low {
            low = (t, here);
            if was_low == Some(true) {
                high.1 *= 0.5;
            }
        } else {
            high = (t, here);
            if was_low == Some(false) {
                low.1 *= 0.5;
            }
        }
        was_low = Some(is_low);
    }
    0.5 * (low.0 + high.0)
}

/// Whether there is air somewhere on the way from inside of one body to inside of another,
/// given how high a place on it is above each of the two. It can miss a narrow gap.
fn has_gap(heights: impl Fn(f32) -> [f32; 2]) -> bool {
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..6 {
        let t = 0.5 * (low + high);
        let [a, b] = heights(t);
        if a > 0.0 && b > 0.0 {
            return true;
        }
        if a <= 0.0 && b <= 0.0 {
            return false;
        }
        // Inside the first the gap is further on, and inside the second further back.
        if a <= 0.0 {
            low = t;
        } else {
            high = t;
        }
    }
    false
}

/// How far flesh may melt along each side is in `rooms`.
fn contact_along([a, b]: [&Side<'_>; 2], rooms: [Option<f32>; 2], give: f32) -> Option<Squeeze> {
    #[derive(Clone, Copy)]
    struct Press {
        middle: Vec3,
        across: Vec3,
        depth: f32,
        /// How thick the thinner side is.
        thick: f32,
    }
    let press = |t: f32| {
        let on_b = b.at(t);
        let (on_a, along_a) = a.nearest(on_b);
        let (on_b, along_b) = b.nearest(on_a);
        let across = (on_b - on_a).try_normalize()?;
        let middle = on_a.lerp(
            on_b,
            halfway(|t| {
                let p = on_a.lerp(on_b, t);
                a.height(p) - b.height(p)
            }),
        );
        let deep = -a.height(middle).max(b.height(middle));
        // Nothing is squeezed where they melt.
        let past = |here: f32, room: Option<f32>| {
            room.map_or(0.0, |room| (here.abs() / room.max(1e-9) - 1.0) / 0.7)
        };
        let free = if rooms == [Some(0.0); 2] {
            1.0
        } else {
            ease(past(along_a, rooms[0]).max(past(along_b, rooms[1])))
        };
        let thick = -a.height(on_a).max(b.height(on_b));
        // Nor where one is so far inside the other that there are no two sides.
        let free = free * ease(1.5 * on_a.distance(on_b) / thick.max(1e-9));
        Some(Press {
            middle,
            across,
            depth: if deep > 0.0 { deep * free } else { deep },
            thick,
        })
    };
    // Most limbs that are close to each other do not touch, and that is quick to tell.
    let places = (0..=SAMPLES).map(|i| b.at(i as f32 / SAMPLES as f32));
    if places.into_iter().all(|on_b| {
        let (on_a, _) = a.nearest(on_b);
        let (on_b, _) = b.nearest(on_a);
        has_gap(|t| {
            let p = on_a.lerp(on_b, t);
            [a.height(p), b.height(p)]
        })
    }) {
        return None;
    }
    let presses: Vec<_> = (0..=SAMPLES)
        .map(|i| press(i as f32 / SAMPLES as f32))
        .collect();
    let depth = |i: usize| presses[i].map_or(0.0, |press| press.depth);
    let most = (0..presses.len()).max_by(|i, j| depth(*i).total_cmp(&depth(*j)))?;
    let deepest = presses[most]?;
    if deepest.depth <= 0.0 {
        return None;
    }
    // How far they touch along the bones, to between two samples.
    let end = |step: isize| {
        let mut at = most;
        let mut last = deepest.middle;
        while let Some(next) = at.checked_add_signed(step).filter(|i| *i < presses.len())
            && let Some(press) = presses[next]
        {
            if press.depth <= 0.0 {
                let share = depth(at) / (depth(at) - press.depth).max(1e-12);
                return last.lerp(press.middle, share);
            }
            (at, last) = (next, press.middle);
        }
        last
    };
    let ends = [end(-1), end(1)];
    let run = 0.5 * (ends[1] - ends[0]).reject_from_normalized(deepest.across);
    let middle = 0.5 * (ends[0] + ends[1]);
    let middle = middle + deepest.across * (deepest.middle - middle).dot(deepest.across);
    let long = run
        .try_normalize()
        .unwrap_or_else(|| deepest.across.any_orthonormal_vector());
    let aside = deepest.across.cross(long);
    // And across them.
    let rim = |way: Vec3| {
        let mut out = 0.0;
        for _ in 0..24 {
            let p = deepest.middle + way * out;
            let deep = -a.height(p).max(b.height(p));
            if deep < 0.02 * deepest.thick {
                break;
            }
            out += deep;
        }
        out
    };
    let rims = [rim(aside), rim(-aside)];
    let half = 0.5 * (rims[0] + rims[1]);
    if half <= 1e-6 {
        return None;
    }
    let width = WIDTH * half;
    let radius = 1.1 * half + 2.0 * width;
    let left = 1.0 - (half / radius) * (half / radius);
    let rise = [2.0 * RISE * give, RISE_MOST * deepest.thick].map(|rise| rise / (left * left));
    let fold = Fold {
        center: middle + aside * 0.5 * (rims[0] - rims[1]),
        // It thins out toward its ends, where they barely touch.
        along: long * (run.length() - 0.7 * half).max(0.0),
        radius,
        normal: deepest.across,
        height: (rise[0] * deepest.depth).min(rise[1]),
        width,
    };
    Some(Squeeze {
        fold,
        depth: deepest.depth,
        rise,
    })
}
