use std::{f32::consts::FRAC_PI_2, sync::Arc};

use glam::{Mat3, Quat, Vec2, Vec3};

use crate::{Armature, Field, Seat, capsule::square_front, mirrored};

/// How deep the middle of an eyeball is under the skin. This and all below are relative to
/// its radius.
const DEPTH: f32 = 0.5;
/// How far out the lids are from the middle of the ball, and how broadly the skin around
/// flows into them.
const LIDS: f32 = 1.13;
const SOCKET: f32 = 0.55;
/// Half the way from one corner of an eye to the other.
const CORNER: f32 = 0.95;
/// How far the lids of a wide open eye are from the line between the corners.
const UPPER: f32 = 0.8;
const LOWER: f32 = 0.55;
/// How round the rims of the lids are.
const RIM: f32 = 0.09;
/// Past this the skin is as it was.
const REACH: f32 = 1.6;
/// The most that the distance to the skin around an eye changes per unit travelled.
pub(crate) const SLOPE: f32 = 1.35;

/// What the dark in the middle of an eye looks like.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pupil {
    #[default]
    Round,
    /// Upright, as in a cat or a snake.
    Slit,
    /// Lying down, as in a goat.
    Bar,
}

/// An eye in the skin, with lids that the skin around flows into.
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
    /// The radius of the ball, in meters.
    pub size: f32,
    /// From 0 for shut to 1 for wide open.
    pub open: f32,
    /// How far the corner at the front is turned down, in radians. That looks angry, and
    /// below zero looks sad.
    pub tilt: f32,
    pub pupil: Pupil,
}

impl Eye {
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
            open: 0.75,
            tilt: 0.2,
            pupil: Pupil::Round,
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

    pub(crate) fn problem(&self) -> Option<&'static str> {
        let is_fine = |x: f32| x.is_finite();
        if self.toward.try_normalize().is_none() {
            Some("toward must point somewhere")
        } else if !(is_fine(self.size) && self.size > 0.0) {
            Some("size must be positive")
        } else if ![self.along, self.open, self.tilt].into_iter().all(is_fine) {
            Some("along, open and tilt must be finite")
        } else {
            None
        }
    }

    /// Puts it in the skin of `flesh`, whose seats for it are `rest` and `posed`.
    /// Its lids are as far open as `open`, or else as they are at rest.
    pub(crate) fn placed(
        &self,
        flesh: &Field,
        rest: Seat,
        posed: Seat,
        open: Option<f32>,
    ) -> PosedEye {
        let way = rest.turn * self.toward.normalize();
        let skin = leave(flesh, rest.at, way);
        let h = 0.5 * self.size;
        let slope = [Vec3::X, Vec3::Y, Vec3::Z]
            .map(|e| flesh.body_at_rest(skin + e * h) - flesh.body_at_rest(skin - e * h));
        let out = Vec3::from_array(slope).normalize_or(way);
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
        let center = skin - out * DEPTH * self.size;
        PosedEye {
            name: self.name.clone(),
            home: self.home.clone(),
            center: posed.at + carry * (center - rest.at),
            turn: (carry * turn).normalize(),
            size: self.size,
            open: open.unwrap_or(self.open).clamp(0.0, 1.0),
            pupil: self.pupil,
        }
    }
}

/// Where the resting skin is on the way out of the body.
fn leave(flesh: &Field, from: Vec3, way: Vec3) -> Vec3 {
    let far = 2.0 * flesh.bounding_sphere().1;
    let mut t = 0.0;
    // It may start in the hollow of a mouth.
    for _ in 0..400 {
        let off = flesh.body_at_rest(from + way * t);
        if off < 0.0 {
            // Off the edge of it, or it would seem to be the skin.
            t += if t > 0.0 { 2e-4 * far } else { 0.0 };
            break;
        }
        t += (0.4 * off).max(1e-4);
        if t > far {
            t = 0.0;
            break;
        }
    }
    for _ in 0..400 {
        let deep = -flesh.body_at_rest(from + way * t);
        if deep < 2e-5 || t > far {
            break;
        }
        t += (0.4 * deep).max(1e-5);
    }
    from + way * t
}

/// An [`Eye`] in a pose.
#[derive(Clone, Debug)]
pub struct PosedEye {
    pub name: Arc<str>,
    pub home: Arc<str>,
    /// The middle of the ball.
    pub center: Vec3,
    /// From the eye's frame to the world. There, z is where it looks and x goes from corner
    /// to corner.
    pub turn: Quat,
    pub size: f32,
    pub open: f32,
    pub pupil: Pupil,
}

impl PosedEye {
    /// Distance to the ball.
    pub fn ball(&self, p: Vec3) -> f32 {
        p.distance(self.center) - self.size
    }

    /// A point on the edge of the lids. `way` goes around the eye: x to its corners and y
    /// to the upper lid. `over` leads from behind the lids at 0, just inside the ball, over
    /// their inner edge at 1 to their outside at 2. Below 0 it goes on behind them, to the
    /// middle at -1.
    pub fn lid(&self, way: Vec2, over: f32) -> Vec3 {
        let lid = if way.y > 0.0 { UPPER } else { LOWER };
        // The same curve as in `slot`, and just as far from it as that is.
        let edge = Vec2::new(
            CORNER * way.x,
            way.y * (self.open * lid * way.y.abs() + 0.02),
        );
        let hidden = over.clamp(0.0, 1.0);
        let (sin, cos) = ((over - hidden).clamp(0.0, 1.0) * FRAC_PI_2).sin_cos();
        // Deep enough for an eyeball of few quads, whose sides are flat.
        let inside = 0.8;
        let away = inside + (LIDS - RIM - inside) * hidden + RIM * sin;
        let flat = edge * (0.72 + 0.28 * hidden) + way * (RIM * (1.0 - cos));
        let flat = flat * (1.0 + over.min(0.0));
        let deep = (away * away - flat.length_squared()).max(0.0).sqrt();
        self.center + self.turn * flat.extend(deep) * self.size
    }

    /// How high above or below the line between the corners the edge of a lid is.
    fn edge(open: f32, lid: f32, across: f32) -> f32 {
        open * lid * (1.0 - across * across).max(0.0) + 0.02
    }

    /// How far the upper and the lower lid turn around the middle of the ball to shut the
    /// eye, in radians.
    pub fn shut_angles(&self) -> [f32; 2] {
        [UPPER, LOWER].map(|lid| (Self::edge(self.open, lid, 0.0) / (LIDS - RIM)).asin())
    }

    /// How much a point of the skin goes with the upper and the lower lid when they turn. The
    /// parts of a lid that are near a corner have less far to go.
    pub fn lid_shares(&self, p: Vec3) -> [f32; 2] {
        let q = self.turn.inverse() * (p - self.center) / self.size;
        let across = q.x / CORNER;
        let near = ((REACH - q.length()) / 0.35).clamp(0.0, 1.0);
        if q.z < 0.0 || across.abs() >= 1.0 || near == 0.0 {
            return [0.0; 2];
        }
        // Lids that are shut already have the shares that they would have open.
        let open = if self.open > 0.3 { self.open } else { 1.0 };
        let share = |lid: f32, y: f32| {
            if y <= 0.0 {
                return 0.0;
            }
            let edge = Self::edge(open, lid, across);
            let beyond = ((y - edge - RIM) / (0.5 * SOCKET + 0.2)).clamp(0.0, 1.0);
            let fade = 1.0 - beyond * beyond * (3.0 - 2.0 * beyond);
            let ball = LIDS - RIM;
            let whole = (Self::edge(open, lid, 0.0) / ball).asin();
            let own = (edge / (ball * ball - q.x * q.x).sqrt()).min(1.0).asin();
            // A share of a turn is a step along a straight line, not along the arc.
            let share = own.sin() / (own.sin() + (whole - own).max(0.0).sin());
            // Behind the lids it closes in on the middle.
            share * near * fade * (y / edge).min(1.0)
        };
        [share(UPPER, q.y), share(LOWER, -q.y)]
    }

    /// Wraps lids around the eye in skin that is `skin` away from `p`.
    pub(crate) fn lids(&self, p: Vec3, skin: f32) -> f32 {
        let q = self.turn.inverse() * (p - self.center) / self.size;
        let skin = skin / self.size;
        let away = q.length();
        // Too far out for the socket, and too far out or in for the slot.
        if away - REACH >= (skin + SOCKET).max(RIM - skin) {
            return skin * self.size;
        }
        let socket = away - LIDS;
        let near = (SOCKET - (skin - socket).abs()).max(0.0);
        let skin = skin.min(socket) - near * near / (4.0 * SOCKET);
        let slot = self.slot(q, away);
        let near = (RIM - (skin + slot).abs()).max(0.0);
        (skin.max(-slot) + near * near / (4.0 * RIM)) * self.size
    }

    /// Distance to the opening between the lids. Past the corners the lids cross, which
    /// closes it.
    fn slot(&self, q: Vec3, away: f32) -> f32 {
        let across = (q.x / CORNER).abs().min(1.5);
        let arch = self.open * (1.0 - across * across);
        let steep = 2.0 * self.open * UPPER * across / CORNER;
        let gap = (q.y - UPPER * arch).max(-q.y - LOWER * arch);
        let gap = gap / (1.0 + steep * steep).sqrt();
        // A shut eye still shows a line.
        let gap = gap - 0.02;
        gap.max(0.2 - q.z).max(away - REACH)
    }

    /// The middle and the radius of a ball around all that it changes.
    pub(crate) fn sphere(&self) -> (Vec3, f32) {
        (self.center, REACH * self.size)
    }
}
