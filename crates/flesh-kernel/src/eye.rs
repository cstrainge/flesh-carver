use std::{
    f32::consts::{FRAC_PI_2, PI, TAU},
    sync::Arc,
};

use glam::{Mat3, Quat, Vec2, Vec3};

use crate::{Armature, Field, Pose, Seat, Shades, Stuff, capsule::square_front, mirrored};

/// How far out the lids are from the middle of the ball, and how broadly the skin around
/// flows into them. This and all below are relative to the size of the opening.
const LIDS: f32 = 1.13;
const SOCKET: f32 = 0.55;
/// How round the rims of the lids are.
const RIM: f32 = 0.09;
/// Past this the skin is as it was.
const REACH: f32 = 1.6;
/// How far down no light gets into an empty opening.
const DARK: f32 = 0.7;
/// The most that the distance to the skin around an eye changes per unit travelled.
pub(crate) const SLOPE: f32 = 1.35;

/// Behind this the flesh around a ball is whole.
const BEHIND: f32 = 0.2;
/// The least that the opening between shut lids shows, as a line.
const LINE: f32 = 0.02;
/// How deep that line is. The front of a ball that bulges stays behind it.
const GROOVE: f32 = 0.035;
/// Lids never fold up more than this, or they would have no shape left.
const FOLDED: f32 = 0.02;
/// How big the round hollow of a socket is, next to the ball that it is for, and how round
/// the inner edges of the lids in front of it are.
const HOLLOW: f32 = 1.0;
const INNER: f32 = 0.06;
/// How far around the opening the skin comes along when a lid stands out, and the most that
/// it can.
const RISE: f32 = 0.9;
const MOST_LIFT: f32 = 0.45;
/// Closer to the middle than this, lids stand out alike all around.
const ALIKE: f32 = 0.3;
/// The front of a ball bulges as a smaller ball does. Its radius, and how far out it goes
/// at the most.
const CORNEA: f32 = 0.62;
const BULGE: f32 = 0.08;
/// This near to the edge, relative to how far that is from the middle, distances to it are
/// as they should be.
const NEAR: f32 = 0.05;
/// How many steps around an opening its rim is measured in.
pub const SPOKES: usize = 48;

/// What the dark in the middle of an eye looks like.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Pupil {
    #[default]
    Round,
    /// Upright, as in a cat or a snake.
    Slit,
    /// Lying down, as in a goat.
    Bar,
}

/// An opening in the skin. It can have lids that slide over it and a ball that turns in it,
/// which makes it an eye. With one lid it is a gill, with many it shuts like a purse, and
/// without any it is a hole.
#[derive(Clone, Debug, PartialEq)]
pub struct Eye {
    /// Unique among everything in a creature that has a name.
    pub name: Arc<str>,
    /// The bone it moves with.
    pub home: Arc<str>,
    /// How far along that bone its seat is, from 0 to 1.
    pub along: f32,
    /// Which way it is from the seat, in the bone's frame: side, along, front. It sits
    /// where that leaves the resting skin, so it stays on skin that changes shape.
    pub toward: Vec3,
    /// The radius of the ball, in meters. Everything below that is a length is relative to
    /// it.
    pub size: f32,
    /// Points on the edge when it is wide open, counterclockwise around the middle as seen
    /// from outside. x goes to the front of the creature or to its middle, y goes up, and z
    /// is how sharp the corner there is, from 0 to 1.
    pub rim: Arc<[Vec3]>,
    /// How much further than usual the edge stands out at each point of the rim. Empty if it
    /// does nowhere.
    pub lift: Arc<[f32]>,
    /// How far the middle is under the skin.
    pub sunk: f32,
    /// How deep the hole is when there is no ball in it.
    pub depth: f32,
    /// How many lids there are, spread evenly around, and the angle that the first one
    /// comes from, in radians. 0 is the front and a quarter turn is up.
    pub lids: usize,
    pub lids_from: f32,
    /// Where two lids meet: 0 in the middle, more nearer to the first one.
    pub meet: f32,
    /// From 0 for shut to 1 for wide open.
    pub open: f32,
    pub has_ball: bool,
    /// Whether it is round behind the lids where there is no ball, as if one was taken out.
    /// Otherwise it goes straight in.
    pub is_socket: bool,
    /// Where the ball looks, in radians: to the front and up.
    pub look: Vec2,
    /// How much the front of the ball bulges, from 0 to 1.
    pub bulge: f32,
    /// The colors of the ball around the pupil and of the rest of it, as light.
    pub iris: Vec3,
    pub white: Vec3,
    /// How far the corner at the front is turned down, in radians. That looks angry, and
    /// below zero looks sad.
    pub tilt: f32,
    pub pupil: Pupil,
}

impl Eye {
    /// The colors that a ball has unless it says so.
    pub const IRIS: Vec3 = Stuff::Iris.standard();
    pub const WHITE: Vec3 = Stuff::Eye.standard();
    /// How deep a ball sits.
    pub const SUNK: f32 = 0.5;
    /// How deep the middle of an empty opening is.
    pub const HOLE: f32 = 0.9;
    pub const MOST_LIDS: usize = 8;
    /// The most that an edge can [stand out](Self::lift).
    pub const MOST_LIFT: f32 = MOST_LIFT;

    /// The edge of an opening for a ball between two lids.
    pub fn almond() -> Arc<[Vec3]> {
        let points = [
            (0.95, 0.0, 1.0),
            (0.6, 0.48, 0.0),
            (0.0, 0.8, 0.0),
            (-0.6, 0.48, 0.0),
            (-0.95, 0.0, 1.0),
            (-0.6, -0.33, 0.0),
            (0.0, -0.55, 0.0),
            (0.6, -0.33, 0.0),
        ];
        points.map(Vec3::from).into()
    }

    /// A round edge.
    pub fn ring() -> Arc<[Vec3]> {
        let point = |i: usize| Vec2::from_angle(i as f32 * TAU / 8.0) * 0.8;
        (0..8).map(|i| point(i).extend(0.0)).collect()
    }

    /// An eye that opens in the skin at a point of `flesh`, looking straight out.
    /// `None` if there is no bone there.
    pub fn on(name: impl Into<Arc<str>>, flesh: &Field, p: Vec3, size: f32) -> Option<Self> {
        let part = match flesh.head_at(p) {
            Some(head) => flesh.part(&head.home)?,
            None => {
                let weights = flesh.weights(p, 0.0);
                let nearest = weights.into_iter().max_by(|a, b| a.1.total_cmp(&b.1));
                nearest?.0
            }
        };
        let along = part.posed.coords(p).t.clamp(0.01, 1.0);
        let toward = Seat::on(&part.posed, along).inside(p).try_normalize()?;
        Some(Self {
            name: name.into(),
            home: part.name.clone(),
            along,
            toward,
            size,
            rim: Self::almond(),
            lift: Arc::default(),
            is_socket: false,
            sunk: Self::SUNK,
            depth: 1.0,
            lids: 2,
            lids_from: FRAC_PI_2,
            meet: 0.0,
            has_ball: true,
            look: Vec2::ZERO,
            bulge: 0.0,
            iris: Self::IRIS,
            white: Self::WHITE,
            open: 0.75,
            tilt: 0.2,
            pupil: Pupil::Round,
        })
    }

    /// The same eye on the same bone, where its way out goes through `p`.
    pub(crate) fn moved_to(&self, flesh: &Field, p: Vec3) -> Option<Self> {
        let part = flesh.part(&self.home)?;
        let along = part.posed.coords(p).t.clamp(0.01, 1.0);
        let toward = Seat::on(&part.posed, along).inside(p).try_normalize()?;
        Some(Self {
            along,
            toward,
            ..self.clone()
        })
    }

    /// The same eye on the other side of `body`. `None` if it is in the middle, or if the
    /// bone that it is on has no twin. Name it before use.
    pub fn twin(&self, body: &Armature) -> Option<Self> {
        let home = body.twin(&self.home)?;
        (home != self.home || self.toward.x != 0.0).then(|| Self {
            home,
            toward: mirrored(self.toward),
            ..self.clone()
        })
    }

    /// Whether `name` is something of this eye that a [`Pose`] can move.
    pub(crate) fn opens(&self, name: &str) -> bool {
        let Some(part) = name.strip_prefix(&*self.name) else {
            return false;
        };
        let is_lid = |part: &str| {
            let number = part.strip_prefix(".lid").and_then(|n| n.parse().ok());
            number.is_some_and(|n: usize| (1..=self.lids).contains(&n))
        };
        part.is_empty() || matches!(part, ".look_front" | ".look_up") || is_lid(part)
    }

    pub(crate) fn problem(&self) -> Option<&'static str> {
        let is_fine = |x: f32| x.is_finite();
        if self.toward.try_normalize().is_none() {
            Some("toward must point somewhere")
        } else if !(is_fine(self.size) && self.size > 0.0) {
            Some("size must be positive")
        } else if ![
            self.along,
            self.open,
            self.tilt,
            self.sunk,
            self.depth,
            self.lids_from,
            self.meet,
            self.bulge,
        ]
        .into_iter()
        .chain(self.look.to_array())
        .chain(self.lift.iter().copied())
        .chain(self.iris.to_array())
        .chain(self.white.to_array())
        .all(is_fine)
        {
            Some("every number must be finite")
        } else if self.lids > Self::MOST_LIDS {
            Some("there is room for eight lids")
        } else if !self.lift.is_empty() && self.lift.len() != self.rim.len() {
            Some("needs as many numbers in its lift as it has points in its rim")
        } else if !goes_around(&self.rim) {
            Some("the rim must go around the middle once, counterclockwise, within 1 of it")
        } else {
            None
        }
    }

    /// Where it leaves the resting skin, and the way out of that there.
    pub(crate) fn bed(&self, flesh: &Field, rest: Seat) -> [Vec3; 2] {
        // The way out may go through a mouth, and there it would stop in the throat.
        let flesh = &flesh.without_openings();
        let way = rest.turn * self.toward.normalize();
        let skin = leave(flesh, rest.at, way);
        let h = 0.5 * self.size;
        let slope = [Vec3::X, Vec3::Y, Vec3::Z]
            .map(|e| flesh.body_at_rest(skin + e * h) - flesh.body_at_rest(skin - e * h));
        [skin, Vec3::from_array(slope).normalize_or(way)]
    }

    /// Puts it in the skin of `flesh`, whose seats for it are `rest` and `posed`.
    pub(crate) fn placed(
        &self,
        [skin, out]: [Vec3; 2],
        rest: Seat,
        posed: Seat,
        pose: &Pose,
    ) -> PosedEye {
        let up = square_front(Vec3::Y, out);
        let side = up.cross(out);
        // Creatures face along z, and that is where the inner corner is.
        let ahead = if side.z.abs() < 1e-3 {
            0.0
        } else {
            side.z.signum()
        };
        let turn = Quat::from_mat3(&Mat3::from_cols(side, up, out));
        let turn = turn * Quat::from_rotation_z(-self.tilt * ahead);
        let carry = posed.turn * rest.turn.inverse();
        let center = skin - out * self.sunk * self.size;
        let turn = (carry * turn).normalize();
        // Its x goes to the back or the front, depending on the side.
        let front = if ahead < 0.0 { -1.0 } else { 1.0 };
        let posed_to = |part: &str, rest: f32| {
            let to = pose.opening(&format!("{}{part}", self.name));
            to.unwrap_or(rest)
        };
        let all = posed_to("", self.open);
        let lids = (0..self.lids).map(|i| {
            let angle = self.lids_from + TAU * i as f32 / self.lids as f32;
            let way = Vec2::from_angle(angle) * Vec2::new(front, 1.0);
            Lid {
                way,
                open: posed_to(&format!(".lid{}", i + 1), all).clamp(0.0, 1.0),
                shut: 0.0,
            }
        });
        let rim = spokes(&self.rim, front);
        let lift = lifts(&self.rim, &self.lift, front);
        let is_round = self.has_ball || self.is_socket;
        let mut lids: Vec<Lid> = lids.collect();
        match &mut lids[..] {
            [only] => only.shut = -radius(&rim, -only.way).0,
            [first, second] => (first.shut, second.shut) = (self.meet, -self.meet),
            _ => {}
        }
        let look = Vec2::new(
            posed_to(".look_front", self.look.x),
            posed_to(".look_up", self.look.y),
        );
        PosedEye {
            name: self.name.clone(),
            home: self.home.clone(),
            center: posed.at + carry * (center - rest.at),
            turn,
            front,
            size: self.size,
            least: least(&rim),
            rim,
            lids,
            most_lift: lift.iter().copied().fold(0.0, f32::max),
            mean_lift: lift.iter().sum::<f32>() / SPOKES as f32,
            lift,
            is_round,
            back: (self.depth - self.sunk).clamp(0.3, 1.5),
            floor: if is_round {
                BEHIND
            } else {
                self.sunk - self.depth
            },
            skin: self.sunk,
            has_ball: self.has_ball,
            stays_open: !self.has_ball,
            gaze: turn * Quat::from_rotation_y(look.x * front) * Quat::from_rotation_x(-look.y),
            bulge: self.bulge.clamp(0.0, 1.0),
            iris: self.iris,
            white: self.white,
            pupil: self.pupil,
        }
    }
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Whether points go once around the middle, counterclockwise.
fn goes_around(rim: &[Vec3]) -> bool {
    let steps = (0..rim.len()).map(|i| {
        let (a, b) = (rim[i].truncate(), rim[(i + 1) % rim.len()].truncate());
        a.angle_to(b)
    });
    let is_ahead = |step: &f32| *step > 1e-3 && *step < PI - 1e-3;
    let is_near = |p: &Vec3| (0.05..=1.0).contains(&p.truncate().length());
    (3..=16).contains(&rim.len())
        && rim.iter().all(|p| p.is_finite() && is_near(p))
        && steps.clone().all(|step| is_ahead(&step))
        && (steps.sum::<f32>() - TAU).abs() < 0.1
}

/// How far a smooth line through the points of a rim is from the middle, for even steps
/// around it. `front` is -1 to mirror it.
fn spokes(rim: &[Vec3], front: f32) -> [f32; SPOKES] {
    const STEPS: usize = 32;
    let count = rim.len();
    let at = |i: usize| rim[i % count].truncate();
    let mut line = Vec::with_capacity(count * STEPS + 1);
    for i in 0..count {
        let (a, b) = (at(i), at(i + 1));
        let bend = |i: usize, own: Vec2| {
            let smooth = 0.5 * (at(i + 1) - at(i + count - 1));
            smooth.lerp(own, rim[i % count].z.clamp(0.0, 1.0))
        };
        let (from, to) = (bend(i, b - a), bend(i + 1, b - a));
        line.extend((0..STEPS).map(|step| {
            let t = step as f32 / STEPS as f32;
            let (t2, t3) = (t * t, t * t * t);
            a * (2.0 * t3 - 3.0 * t2 + 1.0)
                + from * (t3 - 2.0 * t2 + t)
                + b * (3.0 * t2 - 2.0 * t3)
                + to * (t3 - t2)
        }));
    }
    std::array::from_fn(|i| {
        let mut way = Vec2::from_angle(i as f32 * TAU / SPOKES as f32);
        way.x *= front;
        let mut found = 0.0f32;
        for (k, a) in line.iter().enumerate() {
            let b = line[(k + 1) % line.len()];
            let (from, to) = (way.perp_dot(*a), way.perp_dot(b));
            if from <= 0.0 && to > 0.0 {
                let on = a.lerp(b, from / (from - to));
                found = found.max(on.dot(way));
            }
        }
        found.max(0.02)
    })
}

/// How much the edge stands out for even steps around it, as [`spokes`].
fn lifts(points: &[Vec3], lift: &[f32], front: f32) -> [f32; SPOKES] {
    if lift.is_empty() {
        return [0.0; SPOKES];
    }
    std::array::from_fn(|i| {
        let mut way = Vec2::from_angle(i as f32 * TAU / SPOKES as f32);
        way.x *= front;
        for (k, a) in points.iter().enumerate() {
            let next = (k + 1) % points.len();
            let (a, b) = (a.truncate(), points[next].truncate());
            let (gap, along) = (a.angle_to(b), a.angle_to(way));
            if (0.0..=gap).contains(&along) {
                let t = along / gap;
                let t = t * t * (3.0 - 2.0 * t);
                let [from, to] = [lift[k], lift[next]].map(|lift| lift.clamp(0.0, MOST_LIFT));
                return from + (to - from) * t;
            }
        }
        // Right on one of the points.
        let away = |i: &usize| points[*i].truncate().angle_to(way).abs();
        let nearest = (0..points.len()).min_by(|a, b| away(a).total_cmp(&away(b)));
        nearest.map_or(0.0, |i| lift[i].clamp(0.0, MOST_LIFT))
    })
}

/// How far a rim is from the middle in a direction, and how fast that changes with the
/// angle.
fn radius(rim: &[f32; SPOKES], q: Vec2) -> (f32, f32) {
    let turn = if q == Vec2::ZERO {
        0.0
    } else {
        q.y.atan2(q.x) / TAU
    };
    let step = (turn + 1.0) * SPOKES as f32;
    let first = step as usize;
    let t = step - first as f32;
    let [a, b, c, d] = [SPOKES - 1, 0, 1, 2].map(|on| rim[(first + on) % SPOKES]);
    let (one, two, three) = (
        0.5 * (c - a),
        a - 2.5 * b + 2.0 * c - 0.5 * d,
        0.5 * (d - a) + 1.5 * (b - c),
    );
    let radius = b + t * (one + t * (two + t * three));
    let slope = one + t * (2.0 * two + t * 3.0 * three);
    (radius, slope * SPOKES as f32 / TAU)
}

/// How much further out than a rim a place is, relative to the rim there, and which way
/// that grows.
fn beyond(rim: &[f32; SPOKES], q: Vec2) -> (f32, Vec2) {
    let (radius, slope) = radius(rim, q);
    let out = q.normalize_or(Vec2::X);
    let grows = (out - out.perp() * (slope / radius)) / radius;
    (q.length() / radius - 1.0, grows)
}

/// The shortest way over which [`beyond`] grows by 1.
fn least(rim: &[f32; SPOKES]) -> f32 {
    let spokes = (0..2 * SPOKES).map(|i| Vec2::from_angle(i as f32 * PI / SPOKES as f32));
    let ways = spokes.map(|way| 1.0 / beyond(rim, way).1.length());
    ways.fold(f32::MAX, f32::min)
}

/// Turns how far a place is beyond a rim into a distance. Further from the rim it is less
/// than that, because `grows` changes at once near a sharp corner. `least` is how long the
/// way is at the least.
fn evened(beyond: f32, grows: f32, least: f32) -> f32 {
    let near = beyond.clamp(-NEAR, NEAR);
    near / grows + (beyond - near) * least
}

/// Where the resting skin is on the way out of the body. A mouth on the way is not outside.
fn leave(flesh: &Field, from: Vec3, way: Vec3) -> Vec3 {
    let far = flesh.rest_size();
    let mut t = 0.0;
    loop {
        // It may start in the hollow of a mouth.
        let start = t;
        for _ in 0..400 {
            let off = flesh.body_at_rest(from + way * t);
            if off < 0.0 {
                // Off the edge of it, or it would seem to be the skin.
                t += if t > 0.0 { 2e-4 * far } else { 0.0 };
                break;
            }
            t += (0.4 * off).max(1e-4);
            if t > far {
                return from + way * start;
            }
        }
        for _ in 0..400 {
            let deep = -flesh.body_at_rest(from + way * t);
            if deep < 2e-5 || t > far {
                break;
            }
            t += (0.4 * deep).max(1e-5);
        }
        let at = from + way * t;
        let mut heads = flesh.heads().iter();
        if t > far || !heads.any(|head| head.covers_at_rest(at)) {
            return at;
        }
        t += 1e-4;
    }
}

/// One lid of a [`PosedEye`].
#[derive(Clone, Copy, Debug)]
pub struct Lid {
    /// Which way it comes from, across the opening.
    pub way: Vec2,
    pub open: f32,
    /// How far along `way` its edge is when it is shut.
    pub shut: f32,
}

impl Lid {
    /// The place that would be at `q` if the lid was wide open.
    fn unfolded(&self, q: Vec2) -> Vec2 {
        let beyond = q.dot(self.way) - self.shut;
        q + self.way * (beyond * (1.0 / self.open.max(FOLDED) - 1.0))
    }

    /// Where a place on the edge of the open lid is now.
    fn folded(&self, q: Vec2) -> Vec2 {
        let beyond = (q.dot(self.way) - self.shut).max(0.0);
        q + self.way * (beyond * (self.open.max(FOLDED) - 1.0))
    }
}

/// An [`Eye`] in a pose.
#[derive(Clone, Debug)]
pub struct PosedEye {
    pub name: Arc<str>,
    pub home: Arc<str>,
    /// The middle of the ball.
    pub center: Vec3,
    /// From the opening's frame to the world. There, z is out of the skin and y is up.
    pub turn: Quat,
    /// 1 if x goes to the front of the creature, and -1 if it goes to the back.
    pub front: f32,
    pub size: f32,
    /// How far the edge is from the middle, for even steps around it from x to y.
    pub rim: [f32; SPOKES],
    /// The shortest way on which places get twice as far out as the rim is.
    pub least: f32,
    /// How much further than usual the edge stands out, for the same steps, and the most and
    /// the mean of that.
    pub lift: [f32; SPOKES],
    pub most_lift: f32,
    pub mean_lift: f32,
    pub lids: Vec<Lid>,
    /// Where the hole ends, along z.
    pub floor: f32,
    /// Where the skin was, along z.
    pub skin: f32,
    pub has_ball: bool,
    /// Whether clay does not close it, because there never was a ball.
    pub stays_open: bool,
    /// Whether the lids bend around a ball, be it there or not.
    pub is_round: bool,
    /// How far the hollow of a socket goes back from the middle.
    pub back: f32,
    /// From the ball's frame to the world. There, z is where it looks.
    pub gaze: Quat,
    pub bulge: f32,
    pub iris: Vec3,
    pub white: Vec3,
    pub pupil: Pupil,
}

impl PosedEye {
    /// The colors of its iris and the rest in some clay, and whether nobody painted either of
    /// them. Then it is a ball of clay, with the iris and the pupil cut into it.
    pub fn colors(&self, clay: &Shades) -> ([Vec3; 2], bool) {
        let all = [(Stuff::Iris, self.iris), (Stuff::Eye, self.white)];
        let is_clay = all.iter().all(|(stuff, color)| stuff.is_unpainted(*color));
        (all.map(|(stuff, color)| clay.worn(stuff, color)), is_clay)
    }

    /// Distance to the ball. Far away if there is none.
    pub fn ball(&self, p: Vec3) -> f32 {
        if !self.has_ball {
            return f32::MAX;
        }
        let ball = p.distance(self.center) - self.size;
        let ahead = self.gaze * Vec3::Z * (self.cornea() * self.size);
        ball.min(p.distance(self.center + ahead) - CORNEA * self.size)
    }

    /// A place in the frame that the points of an [`Eye::rim`] are in, as if all lids were
    /// wide open, and how far out it is relative to the edge.
    pub fn on_rim(&self, p: Vec3) -> (Vec2, f32) {
        let q = self.turn.inverse() * (p - self.center) / self.size;
        let q = self.flat(q, q.length()).0;
        let over = |lid: &&Lid| q.dot(lid.way) > lid.shut;
        let lids = self.lids.iter().filter(over);
        let q = lids.fold(q, |q, lid| lid.unfolded(q));
        let share = q.length() / radius(&self.rim, q).0;
        (q * Vec2::new(self.front, 1.0), share)
    }

    /// Where a ray that ends at `hit` went into the opening, if that is down in an empty one,
    /// or else `hit`.
    pub fn entered(&self, origin: Vec3, ray: Vec3, hit: Vec3) -> Vec3 {
        let inside = |p: Vec3| self.turn.inverse() * (p - self.center) / self.size;
        let (from, to) = (inside(origin), inside(hit));
        if self.has_ball || to.z >= self.skin || from.z <= self.skin {
            return hit;
        }
        let share = (from.z - self.skin) / (from.z - to.z);
        let at = origin + ray * (ray.dot(hit - origin) * share);
        let is_in = self.on_rim(at).1 < 1.0;
        if is_in { at } else { hit }
    }

    /// Where a place is across the opening, and by how much distances there are too long.
    /// Through the lids it is cut straight at the middle of the ball, so their edges stand on
    /// it and do not thin out toward the corners. Skin on top of them is cut straight down.
    fn flat(&self, q: Vec3, away: f32) -> (Vec2, f32) {
        if !self.is_round {
            return (q.truncate(), 1.0);
        }
        let wider = LIDS / away.clamp(HOLLOW, LIDS);
        (q.truncate() * wider, 1.0 / wider)
    }

    /// How far ahead the middle of the smaller ball in front is.
    pub fn cornea(&self) -> f32 {
        1.0 - CORNEA + BULGE * self.bulge
    }

    /// Where the surface of the ball is in a direction from its middle.
    pub fn on_ball(&self, way: Vec3) -> Vec3 {
        let ahead = way.dot(self.gaze * Vec3::Z) * self.cornea();
        let room = ahead * ahead - self.cornea().powi(2) + CORNEA * CORNEA;
        let front = if room > 0.0 { ahead + room.sqrt() } else { 0.0 };
        self.center + way * (front.max(1.0) * self.size)
    }

    /// Where the edge of the opening between the lids is in a direction from its middle.
    fn edge(&self, way: Vec2) -> Vec2 {
        let on = way * radius(&self.rim, way).0;
        if self.lids.len() <= 2 {
            return self.lids.iter().fold(on, |on, lid| lid.folded(on));
        }
        // Many lids shut around the middle, which stays open the longest.
        let (mut open, mut shut) = (0.0, 1.0);
        for _ in 0..20 {
            let middle = 0.5 * (open + shut);
            if self.gap(on * middle) < 0.0 {
                open = middle;
            } else {
                shut = middle;
            }
        }
        on * open
    }

    /// A point on the edge of the lids. `way` goes around the opening. `over` leads from
    /// behind the lids at 0, just inside the ball or on the floor of an empty hole, over
    /// their inner edge at 1 to their outside at 2. Below 0 it goes on behind them, to the
    /// middle at -1.
    pub fn lid(&self, way: Vec2, over: f32) -> Vec3 {
        let edge = self.edge(way.normalize_or(Vec2::X)) + way * LINE;
        let hidden = over.clamp(0.0, 1.0);
        let (sin, cos) = ((over - hidden).clamp(0.0, 1.0) * FRAC_PI_2).sin_cos();
        let round = way * (RIM * (1.0 - cos));
        if !self.is_round {
            let flat = (edge + round) * (1.0 + over.min(0.0));
            let top = self.skin - RIM * (1.0 - sin);
            let deep = self.floor + (top - self.floor) * hidden;
            return self.center + self.turn * flat.extend(deep) * self.size;
        }
        if over < 0.0 {
            // Around the hollow, from the inside of the lids to the back.
            let front = (edge.length() / LIDS).min(1.0).asin();
            let (away, ahead) = (front + (PI - front) * -over).sin_cos();
            let back = if ahead < 0.0 { self.back } else { HOLLOW };
            let q = (way.normalize_or_zero() * (away * HOLLOW)).extend(ahead * back);
            return self.center + self.turn * q * self.size;
        }
        let lift = self.lifted(edge, 0.0);
        let away = HOLLOW + (LIDS - RIM + lift - HOLLOW) * hidden + RIM * sin;
        let flat = (edge + round) / LIDS;
        let ahead = (1.0 - flat.length_squared()).max(0.0).sqrt();
        self.center + self.turn * flat.extend(ahead) * (away * self.size)
    }

    /// How far along its way a lid would reach if it was wide open, at a place across it.
    fn reach(&self, lid: &Lid, across: f32) -> Option<f32> {
        let side = lid.way.perp() * across;
        let is_in = |along: f32| beyond(&self.rim, side + lid.way * along).0 < 0.0;
        let steps = (0..=40).map(|i| 1.0 - 0.05 * i as f32);
        let mut inside = steps.into_iter().find(|along| is_in(*along))?;
        let mut outside = inside + 0.05;
        for _ in 0..12 {
            let middle = 0.5 * (inside + outside);
            if is_in(middle) {
                inside = middle;
            } else {
                outside = middle;
            }
        }
        (inside > lid.shut).then_some(inside)
    }

    /// How far a lid at a height is turned around the middle, `across` from its line.
    fn turned(along: f32, across: f32) -> f32 {
        let ring = (LIDS * LIDS - across * across).max(0.01).sqrt();
        (along / ring).clamp(-1.0, 1.0).asin()
    }

    /// Where a ball looks that is turned this far to the front and up, from its frame to the
    /// world.
    pub fn gaze_to(&self, look: Vec2) -> Quat {
        self.turn * Quat::from_rotation_y(look.x * self.front) * Quat::from_rotation_x(-look.y)
    }

    /// The turns around the middle of the ball that shut each lid, in the world.
    pub fn shutting(&self) -> Vec<Quat> {
        let turns = self.lids.iter().map(|lid| {
            let open = self.reach(lid, 0.0).unwrap_or(lid.shut);
            let edge = lid.shut + (open - lid.shut) * lid.open;
            let angle = Self::turned(edge, 0.0) - Self::turned(lid.shut, 0.0);
            let axis = self.turn * lid.way.extend(0.0).cross(Vec3::Z);
            Quat::from_axis_angle(axis.normalize(), angle)
        });
        turns.collect()
    }

    /// How much a point of the skin goes with each lid when it turns. The parts of a lid
    /// that are near a corner have less far to go.
    pub fn lid_shares(&self, p: Vec3) -> Vec<f32> {
        let q = self.turn.inverse() * (p - self.center) / self.size;
        let near = ((REACH - q.length()) / 0.35).clamp(0.0, 1.0);
        let is_far = q.z < self.floor.min(0.0) || near == 0.0;
        let flat = self.flat(q, q.length()).0;
        let share = |lid: &Lid| {
            let (along, across) = (flat.dot(lid.way), flat.dot(lid.way.perp()));
            let above = along - lid.shut;
            if is_far || above <= 0.0 {
                return 0.0;
            }
            let reach = |across: f32| Some(self.reach(lid, across)? - lid.shut);
            let (Some(whole), Some(own)) = (reach(0.0), reach(across)) else {
                return 0.0;
            };
            // Lids that are shut already have the shares that they would have open.
            let open = if lid.open > 0.3 { lid.open } else { 1.0 };
            let edge = own * open + LINE;
            let past = ((above - edge - RIM) / (0.5 * SOCKET + 0.2)).clamp(0.0, 1.0);
            let fade = 1.0 - past * past * (3.0 - 2.0 * past);
            let angle = |to: f32, across: f32| {
                Self::turned(lid.shut + to, across) - Self::turned(lid.shut, across)
            };
            let whole = angle(whole * open + LINE, 0.0);
            let own = angle(edge, across).clamp(0.0, whole);
            // A share of a turn is a step along a straight line, not along the arc.
            let share = own.sin() / (own.sin() + (whole - own).sin()).max(1e-6);
            // Behind the lids it closes in on the middle.
            share * near * fade * (above / edge).min(1.0)
        };
        let mut shares: Vec<f32> = self.lids.iter().map(share).collect();
        if shares.len() > 2 {
            // Neighbors share what is between them.
            let toward = q.truncate().normalize_or_zero();
            let own = |lid: &Lid| toward.dot(lid.way).max(0.0).powi(6);
            let sum: f32 = self.lids.iter().map(own).sum();
            for (share, lid) in shares.iter_mut().zip(&self.lids) {
                *share *= own(lid) / sum.max(1e-6);
            }
        }
        shares
    }

    /// Wraps lids around the eye in skin that is `skin` away from `p`.
    pub(crate) fn lids(&self, p: Vec3, skin: f32) -> f32 {
        let q = self.turn.inverse() * (p - self.center) / self.size;
        let mut skin = skin / self.size;
        let away = q.length();
        // Too far out for the socket, and too far out or in for the slot.
        let reach = REACH + self.most_lift;
        if away - reach >= (skin + SOCKET).max(RIM - skin) {
            return skin * self.size;
        }
        let (flat, scale) = self.flat(q, away);
        let gap = self.gap(flat) * scale;
        let lifted = self.lifted(flat, gap);
        if self.is_round {
            let socket = away - LIDS - lifted;
            let near = (SOCKET - (skin - socket).abs()).max(0.0);
            skin = skin.min(socket) - near * near / (4.0 * SOCKET);
        }
        let slot = self.opening(q, away, gap, lifted);
        let near = (RIM - (skin + slot).abs()).max(0.0);
        (skin.max(-slot) + near * near / (4.0 * RIM)) * self.size
    }

    /// Cuts the opening again through what lies on the skin and is `high` there.
    pub(crate) fn reopened(&self, p: Vec3, skin: f32, high: f32) -> f32 {
        let mut q = self.turn.inverse() * (p - self.center) / self.size;
        // Goes on through all of it, however high that is.
        q.z -= (high / self.size).clamp(0.0, (q.z - self.skin).max(0.0));
        let (skin, away) = (skin / self.size, q.length());
        if away - REACH - self.most_lift >= RIM - skin {
            return skin * self.size;
        }
        let (flat, scale) = self.flat(q, away);
        let gap = self.gap(flat) * scale;
        let slot = self.opening(q, away, gap, self.lifted(flat, gap));
        // Where nothing lies on it, its rim is round already.
        let covers = (high / (RIM * self.size)).clamp(0.0, 1.0);
        let near = (RIM - (skin + slot).abs()).max(0.0);
        (skin.max(-slot) + covers * near * near / (4.0 * RIM)) * self.size
    }

    /// How dark it is at a point in an empty opening, from 0 outside to 1 far down.
    pub(crate) fn dark(&self, p: Vec3) -> f32 {
        let q = self.turn.inverse() * (p - self.center) / self.size;
        if self.is_round || q.length() > REACH || self.gap(q.truncate()) > RIM {
            return 0.0;
        }
        smooth((self.skin - RIM - q.z) / DARK)
    }

    /// Distance to the edge of the opening between the lids, across it.
    fn gap(&self, q: Vec2) -> f32 {
        let (gap, up) = beyond(&self.rim, q);
        let gap = evened(gap, up.length(), self.least);
        self.lids.iter().fold(gap, |gap, lid| {
            // On the other side of where it shuts, it is that much further away.
            let past = (lid.shut - q.dot(lid.way)).max(0.0);
            let (own, up) = beyond(&self.rim, lid.unfolded(q + lid.way * past));
            let folds = 1.0 / lid.open.max(FOLDED);
            let up = up + lid.way * (up.dot(lid.way) * (folds - 1.0));
            gap.max(evened(own, up.length(), self.least / folds) - past)
        })
    }

    /// Distance to the round hollow behind the lids. It can be deeper than it is wide.
    fn hollow(&self, q: Vec3) -> f32 {
        let deep = q.z.min(0.0) * (HOLLOW / self.back) + q.z.max(0.0);
        (q.truncate().extend(deep).length() - HOLLOW) * self.back.min(1.0)
    }

    /// How much a point of the skin is in the socket or on the inside of a lid, from 0 to 1.
    pub fn in_socket(&self, p: Vec3) -> f32 {
        let q = self.turn.inverse() * (p - self.center) / self.size;
        if !self.is_round || q.length() > REACH {
            return 0.0;
        }
        let out = (self.hollow(q) / INNER).clamp(0.0, 1.0);
        1.0 - out * out * (3.0 - 2.0 * out)
    }

    /// How much further than usual the skin stands out at a place, seen from the front.
    fn lifted(&self, q: Vec2, gap: f32) -> f32 {
        if self.most_lift == 0.0 {
            return 0.0;
        }
        let away = (gap / RISE).clamp(0.0, 1.0);
        let fade = (1.0 - away * away).powi(2);
        let turn = if q == Vec2::ZERO {
            0.0
        } else {
            q.y.atan2(q.x) / TAU
        };
        let step = (turn + 1.0) * SPOKES as f32;
        let first = step as usize;
        let [a, b] = [0, 1].map(|on| self.lift[(first + on) % SPOKES]);
        let here = a + (b - a) * (step - first as f32);
        fade * (self.mean_lift + (here - self.mean_lift) * (q.length() / ALIKE).min(1.0))
    }

    /// The most that the distance to the skin around it changes per unit travelled.
    pub fn slope(&self) -> f32 {
        let step = TAU / SPOKES as f32;
        let around = (0..SPOKES).map(|i| (self.lift[(i + 1) % SPOKES] - self.lift[i]).abs());
        let around = around.fold(0.0, f32::max) / (step * ALIKE);
        SLOPE + 1.54 / RISE * self.most_lift + around
    }

    /// The same as [`slot`](Self::slot) with the round hollow behind it, if there is one
    /// without a ball.
    fn opening(&self, q: Vec3, away: f32, gap: f32, lifted: f32) -> f32 {
        let slot = self.slot(q, away, gap, lifted);
        if !self.is_round || self.has_ball {
            return slot;
        }
        let hollow = self.hollow(q);
        let near = (INNER - (slot - hollow).abs()).max(0.0);
        slot.min(hollow) - near * near / (4.0 * INNER)
    }

    /// Distance to the opening, by that to its edge.
    fn slot(&self, q: Vec3, away: f32, gap: f32, lifted: f32) -> f32 {
        // Shut lids still show a line, but nothing through it.
        let groove = if self.is_round {
            LIDS + lifted - GROOVE - away
        } else {
            self.skin - GROOVE - q.z
        };
        let gap = (gap + LINE).min((gap - LINE).max(groove));
        gap.max(self.floor - q.z).max(away - REACH - self.most_lift)
    }

    /// The middle and the radius of a ball around all that it changes.
    pub(crate) fn sphere(&self) -> (Vec3, f32) {
        (self.center, (REACH + self.most_lift) * self.size)
    }
}
