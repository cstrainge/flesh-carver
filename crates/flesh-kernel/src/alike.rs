//! Doing the same to limbs that are alike, such as fingers, whatever their size.

use std::sync::Arc;

use glam::Vec3;

use crate::{
    Anchor, Armature, Brush, Clay, Coords, Field, JointId, Scar, SegmentBox, Side, TaperedCapsule,
    mirrored,
};

/// What belongs to what on two limbs that are alike, and on the limbs that hang on them.
#[derive(Clone, Debug, PartialEq)]
pub struct Alike {
    /// Each limb and its counterpart.
    limbs: Vec<[Line; 2]>,
    /// Whether one is a left one and the other a right one.
    is_flipped: bool,
    /// Two segments of one bone, instead of limbs.
    boxes: Option<(Arc<str>, [SegmentBox; 2])>,
}

/// The bones of a limb in order.
#[derive(Clone, Debug, PartialEq)]
struct Line {
    /// The one that hides in the body, up to where the limb starts.
    stub: Arc<str>,
    bones: Vec<Arc<str>>,
    /// Where each bone starts and the last one ends, from 0 to 1.
    stops: Vec<f32>,
    /// The same counted in the limb's points. Muscles and curves have bones that end between
    /// two of them.
    points: Vec<f32>,
}

impl Line {
    /// The limb that starts at a joint, and all joints on it.
    fn new(body: &Armature, first: JointId) -> (Self, Vec<JointId>) {
        let name = body.name(first);
        let limb = name.strip_suffix(".0").unwrap_or(name);
        let next = (1..).map_while(|i| body.find(&format!("{limb}.{i}")));
        let mains: Vec<_> = std::iter::once(first).chain(next).collect();
        // From its end back to its start, because there can be more joints between the points.
        let end = mains[mains.len() - 1];
        let back = std::iter::successors(Some(end), |joint| body.parent_of(*joint));
        let mut joints: Vec<_> = back.take_while(|joint| *joint != first).collect();
        joints.push(first);
        joints.reverse();
        let places = joints.iter().map(|joint| body.joint_at_rest(*joint));
        let places: Vec<_> = places.map(|joint| joint.position).collect();
        let mut stops = vec![0.0];
        for ends in places.windows(2) {
            stops.push(stops[stops.len() - 1] + ends[0].distance(ends[1]));
        }
        let mut points = vec![0.0; joints.len()];
        let at = |main: &JointId| joints.iter().position(|joint| joint == main);
        let mains: Vec<_> = mains.iter().filter_map(at).collect();
        for (i, ends) in mains.windows(2).enumerate() {
            let [from, to] = [stops[ends[0]], stops[ends[1]]];
            for j in ends[0] + 1..=ends[1] {
                points[j] = i as f32 + (stops[j] - from) / (to - from).max(1e-9);
            }
            points[ends[1]] = (i + 1) as f32;
        }
        let long = stops[stops.len() - 1].max(1e-9);
        let line = Self {
            stub: name.into(),
            bones: joints[1..].iter().map(|j| body.name(*j).into()).collect(),
            stops: stops.into_iter().map(|stop| stop / long).collect(),
            points,
        };
        (line, joints)
    }

    /// The bone in the same place on another limb, and how far along it.
    fn across(&self, other: &Self, bone: &str, t: f32) -> Option<(Arc<str>, f32)> {
        if *self.stub == *bone {
            return Some((other.stub.clone(), t));
        }
        let i = self.bones.iter().position(|own| **own == *bone)?;
        // Between the same two points if there are as many. With more or fewer of them, what
        // counts is how far along the limb it is.
        let [own, there] = if self.points.last() == other.points.last() {
            [&self.points, &other.points]
        } else {
            [&self.stops, &other.stops]
        };
        let is_same = |[a, b]: [&f32; 2]| (a - b).abs() < 1e-3;
        if own.len() == there.len() && own.iter().zip(there).all(|(a, b)| is_same([a, b])) {
            return Some((other.bones[i].clone(), t));
        }
        let at = own[i] + (own[i + 1] - own[i]) * t;
        let i = there[1..].iter().position(|stop| at <= *stop);
        let i = i.unwrap_or(other.bones.len().checked_sub(1)?);
        let [from, to] = [there[i], there[i + 1]];
        let t = (at - from) / (to - from).max(1e-9);
        Some((other.bones.get(i)?.clone(), t.clamp(0.0, 1.0)))
    }
}

impl Alike {
    /// Matches two limbs by the joints that they start at. `None` if that is one limb, or if
    /// one of them is only a point.
    pub fn new(body: &Armature, from: JointId, to: JointId) -> Option<Self> {
        if from == to {
            return None;
        }
        let side = |joint| Side::of(body.name(joint));
        let is_flipped = match [side(from), side(to)] {
            [Some(a), Some(b)] => a != b,
            _ => false,
        };
        let mut limbs = Vec::new();
        let mut pairs = vec![[from, to]];
        while let Some(pair) = pairs.pop() {
            let [(a, on_a), (b, on_b)] = pair.map(|first| Line::new(body, first));
            // What hangs on them only belongs together if there is as much of it.
            let hung = |joints: &[JointId]| -> Vec<JointId> {
                let all = body.joints(&crate::Pose::default()).into_iter();
                let all = all.map(|(joint, _)| joint);
                let hangs = |joint: &JointId| {
                    let parent = body.parent_of(*joint);
                    !joints.contains(joint) && parent.is_some_and(|p| joints.contains(&p))
                };
                all.filter(hangs).collect()
            };
            let [on_a, on_b] = [hung(&on_a), hung(&on_b)];
            if on_a.len() == on_b.len() {
                pairs.extend(on_a.into_iter().zip(on_b).map(|(a, b)| [a, b]));
            }
            if !a.bones.is_empty() && !b.bones.is_empty() {
                limbs.push([a, b]);
            }
        }
        (!limbs.is_empty()).then_some(Self {
            limbs,
            is_flipped,
            boxes: None,
        })
    }

    /// The same for limbs that belong together already, each by the joints that they start
    /// at. `is_flipped` is whether left and right change places. `None` if none of them has a
    /// bone.
    pub fn of(body: &Armature, pairs: &[[JointId; 2]], is_flipped: bool) -> Option<Self> {
        let pairs = pairs.iter();
        let lines = pairs.map(|pair| pair.map(|first| Line::new(body, first).0));
        let has_bones = |[a, b]: &[Line; 2]| !a.bones.is_empty() && !b.bones.is_empty();
        let limbs: Vec<_> = lines.filter(has_bones).collect();
        (!limbs.is_empty()).then_some(Self {
            limbs,
            is_flipped,
            boxes: None,
        })
    }

    /// The same for a segment with this name and another one. One can be flat and the other
    /// long, so what counts is where in its box a place is.
    pub fn segments(name: &str, from: SegmentBox, to: SegmentBox) -> Self {
        Self {
            limbs: Vec::new(),
            is_flipped: false,
            boxes: Some((name.into(), [from, to])),
        }
    }

    /// Whether a bone is one of the limbs that this goes from.
    pub fn has(&self, bone: &str) -> bool {
        let mut from = self.limbs.iter().map(|[from, _]| from);
        from.any(|line| *line.stub == *bone || line.bones.iter().any(|own| **own == *bone))
    }

    /// Where a place on the resting skin of one limb is on the other, given by what holds it,
    /// and how much bigger all is there.
    pub fn counterpart(&self, clay: &Clay, anchors: &[Anchor]) -> Option<(Vec3, f32)> {
        let spot = self.place(clay.body()?, anchors)?;
        Some((clay.surface(spot.at, 0.0).0, spot.bigger))
    }

    fn across(&self, anchor: &Anchor) -> Option<Anchor> {
        let mut limbs = self.limbs.iter();
        let found = limbs.find_map(|[from, to]| from.across(to, &anchor.bone, anchor.coords.t));
        let (bone, t) = found?;
        let direction = if self.is_flipped {
            mirrored(anchor.coords.direction)
        } else {
            anchor.coords.direction
        };
        Some(Anchor {
            bone,
            coords: Coords {
                t,
                direction,
                height: anchor.coords.height,
            },
            weight: anchor.weight,
        })
    }

    /// Where a point of a stroke belongs on the other limb, and how much bigger that is there.
    /// `None` if it is not on this limb.
    fn place(&self, body: &Field, anchors: &[Anchor]) -> Option<Spot> {
        if let Some((name, [from, to])) = &self.boxes {
            let own = anchors.iter().filter(|anchor| anchor.bone == *name);
            let total: f32 = own.clone().map(|anchor| anchor.weight).sum();
            let part = body.part(name).filter(|_| total > 0.5)?;
            let at = own.map(|anchor| part.rest.point(anchor.coords) * anchor.weight);
            return Some(Spot {
                at: from.across(to, at.sum::<Vec3>() / total),
                bigger: to.size() / from.size(),
                frames: [from.axes, to.axes],
            });
        }
        let mut sum = Vec3::ZERO;
        let mut size = 0.0;
        let mut total = 0.0;
        let mut most = (0.0, None);
        for anchor in anchors {
            let Some(there) = self.across(anchor) else {
                continue;
            };
            let bone = |anchor: &Anchor| body.part(&anchor.bone).map(|part| &part.rest);
            let (Some(from), Some(to)) = (bone(anchor), bone(&there)) else {
                continue;
            };
            let bigger = thickness(to, there.coords.t) / thickness(from, anchor.coords.t);
            let at = to.point(Coords {
                height: there.coords.height * bigger,
                ..there.coords
            });
            sum += at * anchor.weight;
            size += bigger * anchor.weight;
            total += anchor.weight;
            if anchor.weight > most.0 {
                most = (anchor.weight, Some([from.frame(), to.frame()]));
            }
        }
        let frames = most.1.filter(|_| total > 0.5)?;
        Some(Spot {
            at: sum / total,
            bigger: size / total,
            frames,
        })
    }

    /// Takes a way from one limb to the other.
    fn turn(&self, [from, to]: [[Vec3; 3]; 2], way: Vec3) -> Vec3 {
        let way = Vec3::from_array(from.map(|axis| axis.dot(way)));
        let way = if self.is_flipped { mirrored(way) } else { way };
        to[0] * way.x + to[1] * way.y + to[2] * way.z
    }
}

struct Spot {
    at: Vec3,
    bigger: f32,
    frames: [[Vec3; 3]; 2],
}

/// How thick a bone is, some way along it.
pub(crate) fn thickness(bone: &TaperedCapsule, t: f32) -> f32 {
    let [a, b] = bone.radii();
    (a + (b - a) * t.clamp(0.0, 1.0)).max(1e-6)
}

/// The same stretch of a stroke on a limb that is alike. It grows along with the stretch.
#[derive(Clone, Debug)]
pub struct Echo {
    alike: Arc<Alike>,
    scar: Option<Scar>,
    /// How many points of the stretch it knows.
    heard: usize,
    /// Its last point.
    end: Option<Vec3>,
}

impl Echo {
    pub fn new(alike: Arc<Alike>) -> Self {
        Self {
            alike,
            scar: None,
            heard: 0,
            end: None,
        }
    }

    /// What there is of it so far.
    pub fn scar(&self) -> Option<&Scar> {
        self.scar.as_ref()
    }

    /// Adds what is new in the stretch. `clay` is the skin that both are on.
    pub fn follow(&mut self, clay: &Clay, scar: &Scar) {
        let Some(body) = clay.body() else {
            return;
        };
        if let (true, [start, end, ..]) = (scar.grabs(), scar.points()) {
            self.scar = self.pull(clay, body, scar, [start, end]);
            return;
        }
        if matches!(scar.brush(), Some((Brush::Trim, _))) {
            let points = scar.points().iter();
            let spots: Option<Vec<_>> = points.map(|p| self.alike.place(body, p)).collect();
            self.scar = spots.filter(|spots| !spots.is_empty()).map(|spots| {
                let same = scar.with_width(scar.width() * spots[0].bigger);
                same.with_points(spots.iter().map(|spot| clay.bind(spot.at)).collect())
            });
            return;
        }
        for (i, anchors) in scar.points().iter().enumerate().skip(self.heard) {
            let Some(spot) = self.alike.place(body, anchors) else {
                // It left the limb, and may come back somewhere else.
                self.end = None;
                continue;
            };
            let echo = self.scar.get_or_insert_with(|| {
                let same = scar.with_width(scar.width() * spot.bigger);
                same.with_points(Vec::new())
            });
            let press = scar.press(i);
            let spacing = Clay::spacing_for(echo, press);
            let mut add = |q: Vec3| echo.extend_with(clay.bind(q), press, scar.numbers(i));
            let Some(mut end) = self.end else {
                add(spot.at);
                self.end = Some(spot.at);
                continue;
            };
            while end.distance(spot.at) >= spacing {
                end += (spot.at - end).normalize() * spacing;
                add(end);
            }
            self.end = Some(end);
        }
        self.heard = scar.points().len();
    }

    /// Where a lump was taken hold of has a place on the other limb. Where it went is only a
    /// way from there.
    fn pull(
        &self,
        clay: &Clay,
        body: &Field,
        scar: &Scar,
        [start, end]: [&Vec<Anchor>; 2],
    ) -> Option<Scar> {
        let spot = self.alike.place(body, start)?;
        let ends = scar
            .with_points(vec![start.clone(), end.clone()])
            .places(body);
        let way = ends[1]? - ends[0]?;
        let to = spot.at + self.alike.turn(spot.frames, way) * spot.bigger;
        let mut same = scar.with_width(scar.width() * spot.bigger);
        if self.alike.is_flipped {
            same = same.turned_over();
        }
        Some(same.with_points(vec![clay.bind(spot.at), clay.bind(to)]))
    }
}
