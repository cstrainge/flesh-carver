//! Skin that stretches over a bent joint as one piece.
//!
//! Limbs with a [`Contour`](crate::Contour) follow the surface of one body together, and
//! each of them alone is a stiff piece of it. Bent like that, they would come apart like a
//! doll's. So the flesh of the bones is only ever measured as it is at rest, and a point near
//! the posed body is first carried back there. Each point of the resting body goes along
//! with the bones around it, blended as dual quaternions, so nothing gets thinner where it
//! twists. That way has no formula back, but a few steps of Broyden's method find it.
//!
//! There can be several answers: where an arm lies against the chest, and in the crook of a
//! joint, where the skin folds onto itself. The nearest of them is the body.
//!
//! On the inside of a hard bend there is no room for any of that: the skin would turn inside
//! out. There every bone keeps its own stiff flesh, and they meet in a [`Crook`]'s crease.

use std::sync::{Arc, Mutex, PoisonError};

use glam::{Mat3, Quat, Vec3, Vec4};

use crate::{Field, Part, PosedHead, contact::Anatomy};

/// Bones that a point can go back with, and the most steps to get there.
const STARTS: usize = 5;
const STEPS: usize = 24;
/// How often it changes to the bone that holds the place it found.
const HOLDERS: usize = 4;
/// A step that leaves more than this much of the way calls for a new look around.
const GOOD: f32 = 0.5;
/// Keeps steps sensible where the body is folded flat.
const EASE: f32 = 1e-3;
/// The longest step, and when it is good enough, in the thickness of the bone.
const STRIDE: f32 = 0.6;
const EXACT: f32 = 4e-4;
/// Further off than this it is no answer.
const LOST: f32 = 0.02;
/// How far apart points are that tell how much the body is squeezed there.
const PROBE: f32 = 0.02;
/// Where a bone's hold is strongest starts this far from its ends, in its thickness and
/// relative to its length. The hold then passes evenly from one bone to the next.
const CORE: [f32; 2] = [0.9, 0.42];
/// How far around a bone others have a say, in its own thickness and in theirs.
const AROUND: [f32; 2] = [1.5, 2.7];
/// Holds weaker than this, relative to the strongest, are left out.
const WEAK: f32 = 6.0;
/// Flesh is no further from its bone than this, in the thickness of the bone. The nearest
/// bone gets a try even if it is.
const NEAR: f32 = 2.2;

/// How far to the inside of a bent joint the crease is there, in the thickness of the bones,
/// and how far from the joint it ends.
const INSIDE: [f32; 2] = [-0.2, 0.5];
const CREASE_REACH: f32 = 12.0;
/// How far a joint has to bend for that, from the first sign of it to all of it, in radians.
const CREASED: [f32; 2] = [0.3, 0.8];

/// The flesh of the bones at rest, as it was the last time. It stays the same while a creature
/// is posed, and finding out where it touches takes longer than all the rest.
#[derive(Clone, Default)]
pub(crate) struct Resting(Arc<Mutex<Option<Field>>>);

impl Resting {
    pub fn flesh(&self, bones: Vec<Part>, anatomy: Anatomy) -> Field {
        let mut known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = known.as_ref().filter(|it| it.is_made_of(&bones, &anatomy)) {
            return known.clone();
        }
        let mut flesh = Field::new(bones);
        flesh.set_anatomy(anatomy);
        known.insert(flesh).clone()
    }
}

/// How a bone moves the skin around it.
#[derive(Clone, Debug)]
pub struct Hold {
    /// Where the bone starts at rest, which way it goes, and how long it is.
    pub start: Vec3,
    pub axis: Vec3,
    pub length: f32,
    /// How thick the flesh around it is on the whole.
    pub thick: f32,
    /// The same bone where it is now.
    pub posed_start: Vec3,
    pub posed_axis: Vec3,
    pub posed_length: f32,
    /// No flesh of its own is further from it than this.
    pub reach: f32,
    /// The way from rest to the pose as a dual quaternion.
    pub turn: Quat,
    pub shift: Vec4,
    /// How far its flesh is turned about it on top of that, at its start and at its end.
    pub wring: [f32; 2],
    /// The bones that have a say around this one, itself included.
    pub around: Vec<usize>,
    /// The first of the bones that move as one with it. It can be this one.
    pub kin: usize,
}

/// The inside of a bent joint. The skin has no room there to pass softly from one bone to the
/// other, so each of them keeps its own flesh and the two meet in a crease.
#[derive(Clone, Copy, Debug)]
pub struct Crook {
    pub at: Vec3,
    /// Which way the inside of the bend is.
    pub way: Vec3,
    /// How thick the bones are there.
    pub thick: f32,
    /// How much of a crease it is, from 0 to 1.
    pub sharp: f32,
}

impl Crook {
    /// How far a point is on the inside of the bend, from 0 to 1.
    fn holds(&self, p: Vec3) -> f32 {
        let from = (p - self.at) / self.thick;
        let fade = (1.0 - from.length_squared() / (CREASE_REACH * CREASE_REACH)).max(0.0);
        self.sharp * smoothly(INSIDE, from.dot(self.way)) * fade * (2.0 - fade)
    }
}

/// Goes from 0 to 1 between two places.
fn smoothly([from, to]: [f32; 2], x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Where the bones are bent against each other.
fn crooks(holds: &[Hold]) -> Vec<Crook> {
    let mut crooks: Vec<([usize; 2], Vec3, Crook)> = Vec::new();
    for bone in holds {
        for other in holds {
            let is_joint = other.kin != bone.kin
                && other.away(bone.start) < 1e-3
                && bone.length > 0.5 * bone.thick
                && other.length > 0.5 * other.thick;
            let pair = [bone.kin.min(other.kin), bone.kin.max(other.kin)];
            let is_known = |(known, at, _): &([usize; 2], Vec3, Crook)| {
                *known == pair && at.distance(bone.start) < 1e-3
            };
            if !is_joint || crooks.iter().any(is_known) {
                continue;
            }
            let [before, own] = [other, bone].map(|hold| hold.turn_at(hold.along(bone.start)));
            let turn = (before.inverse() * own).normalize();
            let turn = if turn.w < 0.0 { -turn } else { turn };
            let bend = turn.to_scaled_axis().reject_from_normalized(bone.axis);
            let angle = bend.length();
            if angle <= CREASED[0] {
                continue;
            }
            let half = Quat::from_scaled_axis(bend * 0.5);
            let way = before * half * bend.cross(bone.axis).normalize_or_zero();
            let crook = Crook {
                at: bone.posed_start,
                way,
                thick: 0.5 * (bone.thick + other.thick),
                sharp: smoothly(CREASED, angle),
            };
            crooks.push((pair, bone.start, crook));
        }
    }
    crooks.into_iter().map(|(_, _, crook)| crook).collect()
}

impl Hold {
    fn new(part: &Part, heads: &[PosedHead]) -> Self {
        let [from, to] = [&part.rest, &part.posed];
        let frame = |[side, axis, front]: [Vec3; 3]| {
            Quat::from_mat3(&Mat3::from_cols(side, axis, front)).normalize()
        };
        let turn = (frame(to.frame()) * frame(from.frame()).inverse()).normalize();
        let away = to.start() - turn * from.start();
        let shift = Quat::from_xyzw(away.x, away.y, away.z, 0.0) * turn * 0.5;
        let (_, sphere) = from.bounding_sphere();
        let head = heads.iter().any(|head| head.home == part.name);
        let thick = if head {
            HEAD * from.length()
        } else {
            let [a, b] = from.radii();
            0.5 * (a + b) * from.shape().map_or(1.0, |shaped| shaped.mean())
        };
        Self {
            start: from.start(),
            axis: from.frame()[1],
            length: from.length(),
            thick: thick.max(1e-4),
            posed_start: to.start(),
            posed_axis: to.frame()[1],
            posed_length: to.length(),
            reach: sphere - 0.5 * from.length(),
            turn,
            shift: Vec4::from(shift),
            wring: [0, 1].map(|end| to.wring()[end] - from.wring()[end]),
            around: Vec::new(),
            kin: 0,
        }
    }

    /// How far a point is from the resting bone.
    pub fn away(&self, q: Vec3) -> f32 {
        from_line(self.start, self.axis, self.length, q)
    }

    /// How far a point is from the bone now.
    fn away_now(&self, p: Vec3) -> f32 {
        from_line(self.posed_start, self.posed_axis, self.posed_length, p)
    }

    /// The square of how far a point is from what holds on to it, in the bone's thickness.
    fn loose(&self, q: Vec3) -> f32 {
        let inset = (CORE[0] * self.thick).min(CORE[1] * self.length);
        let core = self.start + self.axis * inset;
        let away = from_line(core, self.axis, self.length - 2.0 * inset, q) / self.thick;
        away * away
    }

    /// How far along the resting bone a point is, from 0 to 1.
    fn along(&self, q: Vec3) -> f32 {
        ((q - self.start).dot(self.axis) / self.length.max(1e-6)).clamp(0.0, 1.0)
    }

    /// The same along the bone as it is now.
    fn along_now(&self, p: Vec3) -> f32 {
        let along = (p - self.posed_start).dot(self.posed_axis);
        (along / self.posed_length.max(1e-6)).clamp(0.0, 1.0)
    }

    /// How its flesh is turned at `t` along it.
    fn turn_at(&self, t: f32) -> Quat {
        let [from, to] = self.wring;
        if self.wring == [0.0; 2] {
            return self.turn;
        }
        self.turn * Quat::from_axis_angle(self.axis, from + (to - from) * t)
    }

    /// The second half of the dual quaternion for one of those turns.
    fn shift_with(&self, turn: Quat) -> Vec4 {
        if self.wring == [0.0; 2] {
            return self.shift;
        }
        let away = self.posed_start - turn * self.start;
        Vec4::from(Quat::from_xyzw(away.x, away.y, away.z, 0.0) * turn * 0.5)
    }

    /// Whether two bones move as one.
    fn is_with(&self, other: &Self) -> bool {
        if self.wring != [0.0; 2] || other.wring != [0.0; 2] {
            // One that is wrung does not even move as one with itself.
            return std::ptr::eq(self, other);
        }
        self.turn.dot(other.turn).abs() > 0.999_999
            && self.carried(self.start).distance(other.carried(self.start)) < 1e-5
    }

    fn carried(&self, q: Vec3) -> Vec3 {
        self.turn_at(self.along(q)) * (q - self.start) + self.posed_start
    }

    fn carried_back(&self, p: Vec3) -> Vec3 {
        self.turn_at(self.along_now(p)).inverse() * (p - self.posed_start) + self.start
    }

    /// How much longer the bone is now than at rest, up to where the point is.
    fn stretch(&self, q: Vec3) -> Vec3 {
        let along = (q - self.start).dot(self.axis).clamp(0.0, self.length);
        let more = self.posed_length / self.length.max(1e-6) - 1.0;
        self.posed_axis * (along * more)
    }
}

/// How much closer together the skin is than at rest, at most, where rays still go safely.
pub(crate) const SQUEEZE: f32 = 1.5;
/// How far out nobody needs to know exactly how far the skin is, in the thickness of the
/// thickest bone.
const FAR: f32 = 0.2;
/// Muscles melt into flesh that is up to this many times their own softness under them.
const MELTS: f32 = 1.3;
/// How thick a head counts as, relative to its bone. The bone itself is hidden inside.
const HEAD: f32 = 0.7;

fn from_line(start: Vec3, axis: Vec3, length: f32, p: Vec3) -> f32 {
    let from = p - start;
    (from - axis * from.dot(axis).clamp(0.0, length)).length()
}

/// The flesh of a creature's bones in a pose, as one piece.
#[derive(Clone, Debug)]
pub struct OneSkin {
    /// Only the bones, at rest.
    rest: Field,
    holds: Vec<Hold>,
    crooks: Vec<Crook>,
    /// How far out nobody needs to know exactly how far it is.
    far: f32,
}

impl OneSkin {
    /// `rest` is the flesh of the bones among `parts` at rest. `None` if nothing has moved.
    /// `heads` are all of them, also those with a mouth, which `rest` leaves out.
    pub(crate) fn new(rest: Field, parts: &[Part], heads: &[PosedHead]) -> Option<Self> {
        let bones = parts.iter().filter(|part| !part.is_muscle);
        let mut holds: Vec<Hold> = bones.map(|part| Hold::new(part, heads)).collect();
        let is_still = |hold: &Hold| {
            hold.is_with(&holds[0]) && hold.wring == [0.0; 2] && hold.length == hold.posed_length
        };
        if holds.iter().all(is_still) {
            return None;
        }
        let around = |a: &Hold| {
            let middle = a.start + a.axis * (0.5 * a.length);
            let near = holds.iter().enumerate().filter(|(_, b)| {
                b.away(middle) < 0.5 * a.length + AROUND[0] * a.thick + AROUND[1] * b.thick
            });
            near.map(|(i, _)| i).collect::<Vec<_>>()
        };
        let around: Vec<_> = holds.iter().map(around).collect();
        let kin = |a: &Hold| holds.iter().position(|b| a.is_with(b)).unwrap_or(0);
        let kin: Vec<_> = holds.iter().map(kin).collect();
        for ((hold, around), kin) in holds.iter_mut().zip(around).zip(kin) {
            hold.around = around;
            hold.kin = kin;
        }
        let muscles = parts.iter().filter(|part| part.is_muscle);
        let softest = muscles.map(|part| part.softness).fold(0.0, f32::max);
        let thickest = holds.iter().map(|hold| hold.thick).fold(0.0, f32::max);
        let crooks = crooks(&holds);
        Some(Self {
            rest,
            holds,
            crooks,
            far: (FAR * thickest).max(MELTS * softest),
        })
    }

    pub fn rest(&self) -> &Field {
        &self.rest
    }

    pub fn holds(&self) -> &[Hold] {
        &self.holds
    }

    pub fn crooks(&self) -> &[Crook] {
        &self.crooks
    }

    pub fn far(&self) -> f32 {
        self.far
    }

    pub(crate) fn with_shortcuts(mut self) -> Self {
        self.rest = self.rest.with_shortcuts();
        self
    }

    /// Where a point of the resting body is now, with only the bones around `hold`.
    fn carry(&self, hold: &Hold, q: Vec3) -> Vec3 {
        let bones = || hold.around.iter().map(|i| &self.holds[*i]);
        let tightest = bones().map(|b| b.loose(q)).fold(f32::INFINITY, f32::min);
        let (mut turn, mut shift, mut longer) = (Vec4::ZERO, Vec4::ZERO, Vec3::ZERO);
        let mut total = 0.0;
        for bone in bones() {
            let loose = bone.loose(q) - tightest;
            if loose > WEAK {
                continue;
            }
            // It fades to nothing where it is left out.
            let weight = (-loose).exp() - (-WEAK).exp();
            // Both signs are the same turn.
            let own = bone.turn_at(bone.along(q));
            let away = bone.shift_with(own);
            let own = Vec4::from(own);
            let share = weight
                * if own.dot(Vec4::from(hold.turn)) < 0.0 {
                    -1.0
                } else {
                    1.0
                };
            turn += own * share;
            shift += away * share;
            longer += bone.stretch(q) * weight;
            total += weight;
        }
        let long = turn.length().max(1e-6);
        let (turn, shift) = (Quat::from_vec4(turn / long), Quat::from_vec4(shift / long));
        let away = shift * turn.conjugate() * 2.0;
        turn * q + Vec3::new(away.x, away.y, away.z) + longer / total
    }

    /// How the body around a resting point, which is `here` now, is turned and pulled.
    fn pull(&self, hold: &Hold, q: Vec3, here: Vec3) -> Mat3 {
        let probe = PROBE * hold.thick;
        let [x, y, z] = [Vec3::X, Vec3::Y, Vec3::Z]
            .map(|way| (self.carry(hold, q + way * probe) - here) / probe);
        Mat3::from_cols(x, y, z)
    }

    /// Looks from `q` for the resting point that is at `p` now, with the bones around one.
    /// Returns where that ends, and how far off it is.
    fn follow(&self, hold: &Hold, p: Vec3, mut q: Vec3) -> (Vec3, f32) {
        let mut off = self.carry(hold, q) - p;
        let mut back = Mat3::from_quat(hold.turn_at(hold.along(q)).inverse());
        let (mut is_fresh, mut stride) = (false, 1.0);
        for _ in 0..STEPS {
            if off.length() < EXACT * hold.thick {
                break;
            }
            let step = (back * off * -stride).clamp_length_max(STRIDE * hold.thick);
            let next = self.carry(hold, q + step) - p;
            let gain = next.length() / off.length();
            if gain < 1.0 {
                let turned = back * (next - off);
                let along = step.dot(turned);
                q += step;
                off = next;
                stride = 1.0;
                if gain < GOOD {
                    if along.abs() > 1e-12 {
                        let row = back.transpose() * step;
                        let column = (step - turned) / along;
                        back += Mat3::from_cols(column * row.x, column * row.y, column * row.z);
                    }
                    is_fresh = false;
                    continue;
                }
            } else if is_fresh {
                stride *= 0.4;
                continue;
            }
            // The guess is no good any more, so it takes a look around.
            let pull = self.pull(hold, q, off + p);
            let across = pull.transpose();
            back = (across * pull + Mat3::IDENTITY * EASE).inverse() * across;
            (is_fresh, stride) = (true, 1.0);
        }
        // What is left of the way costs nothing more, and the shading would show it.
        if off.length() < EXACT * hold.thick {
            q -= back * off;
        }
        (q, off.length())
    }

    /// Where the skin folds, two resting points are at the same place, and one of them is
    /// inside out. From that one, this is about where the other is.
    fn unfolded(&self, hold: &Hold, q: Vec3, pull: Mat3) -> Vec3 {
        let [x, y, z] = [pull.x_axis, pull.y_axis, pull.z_axis];
        // The way in which the body is pressed flat.
        let rows = Mat3::from_cols(y.cross(z), z.cross(x), x.cross(y)).transpose();
        let longer = |a: Vec3, b: Vec3| if a.length() > b.length() { a } else { b };
        let flat = longer(rows.x_axis, longer(rows.y_axis, rows.z_axis)).normalize_or_zero();
        let probe = PROBE * hold.thick;
        let aside = q + flat * probe;
        let room = pull.determinant();
        let more = self
            .pull(hold, aside, self.carry(hold, aside))
            .determinant()
            - room;
        let away = -2.0 * room * probe / more;
        let most = 2.0 * hold.thick;
        q + flat
            * if away.is_finite() {
                away.clamp(-most, most)
            } else {
                0.0
            }
    }

    /// The place of the resting body that is at `p` now, and how far that is from the flesh.
    /// Of several the one deepest in the flesh, as that is what shows.
    fn back(&self, p: Vec3) -> Option<(Vec3, f32)> {
        let mut starts = [usize::MAX; STARTS];
        let mut near = [f32::INFINITY; STARTS];
        for (i, hold) in self.holds.iter().enumerate() {
            let away = hold.away_now(p) / hold.thick;
            // One is enough of those that move as one.
            let twin = (0..STARTS).find(|k| {
                let at = starts[*k];
                at != usize::MAX && self.holds[at].kin == hold.kin && hold.around.contains(&at)
            });
            let from = match twin {
                Some(k) if near[k] <= away => continue,
                Some(k) => k,
                None if away >= near[STARTS - 1] => continue,
                None => STARTS - 1,
            };
            let mut k = from;
            while k > 0 && near[k - 1] > away {
                (starts[k], near[k]) = (starts[k - 1], near[k - 1]);
                k -= 1;
            }
            (starts[k], near[k]) = (i, away);
        }
        let mut nearest: Option<(Vec3, f32)> = None;
        let mut before = [Vec3::INFINITY; STARTS];
        for (k, start) in starts.into_iter().enumerate() {
            let Some(mut hold) = self.holds.get(start) else {
                break;
            };
            if k > 0 && near[k] > NEAR {
                break;
            }
            let (mut q, mut off);
            (hold, q, off) = self.settle(hold, p, hold.carried_back(p));
            let is_known = |other: &Vec3| other.distance(q) < 2.0 * EXACT * hold.thick;
            if before[..k].iter().any(is_known) {
                continue;
            }
            before[k] = q;
            let mut room = self.pull(hold, q, self.carry(hold, q));
            if off <= LOST * hold.thick && room.determinant() <= 0.0 {
                let (holder, other, least) = self.settle(hold, p, self.unfolded(hold, q, room));
                let there = self.pull(holder, other, self.carry(holder, other));
                if least <= LOST * holder.thick && there.determinant() > 0.0 {
                    (hold, q, off, room) = (holder, other, least, there);
                }
            }
            let room = room.determinant();
            let flesh = self.rest.body(q);
            let away = if off > LOST * hold.thick || room <= 0.0 {
                // Nothing is there, or only what is hidden in a fold.
                flesh.max(0.0) + off
            } else {
                // The edge of a fold is the deepest place of a crease.
                flesh.max(-0.5 * hold.thick * room * room)
            };
            if nearest.is_none_or(|(_, least)| away < least) {
                nearest = Some((q, away));
            }
        }
        nearest
    }

    /// Looks from `q` for the resting point that is at `p` now. Every place goes with the
    /// bones around the one that holds it most, so that one is part of the answer.
    fn settle<'a>(&'a self, mut hold: &'a Hold, p: Vec3, q: Vec3) -> (&'a Hold, Vec3, f32) {
        let (mut q, mut off) = self.follow(hold, p, q);
        for _ in 0..HOLDERS {
            let holder = self.holder(q).unwrap_or(hold);
            if std::ptr::eq(holder, hold) {
                return (hold, q, off);
            }
            hold = holder;
            (q, off) = self.follow(hold, p, q);
        }
        // Torn between bones that know nothing of each other.
        (hold, q, off.max(2.0 * LOST * hold.thick))
    }

    /// The bone that holds a resting point most.
    fn holder(&self, q: Vec3) -> Option<&Hold> {
        let loose = |hold: &&Hold| hold.loose(q);
        self.holds
            .iter()
            .min_by(|a, b| loose(a).total_cmp(&loose(b)))
    }

    /// How much a point is on the inside of a bent joint, from 0 to 1.
    pub(crate) fn crease(&self, p: Vec3) -> f32 {
        let crooks = self.crooks.iter().map(|crook| crook.holds(p));
        crooks.fold(0.0, f32::max)
    }

    /// Distance to the flesh, or to something in front of it from far away.
    pub(crate) fn distance(&self, p: Vec3) -> f32 {
        let least = self.holds.iter().map(|hold| hold.away_now(p) - hold.reach);
        let least = least.fold(f32::INFINITY, f32::min);
        if least > self.far {
            return least;
        }
        self.back(p).map_or(self.far, |(_, away)| away)
    }

    /// The place of the resting body that is at a point of the skin.
    pub(crate) fn to_rest(&self, p: Vec3) -> Option<Vec3> {
        let crease = self.crease(p);
        let stiff = |hold: &Hold| hold.carried_back(p);
        if crease >= 1.0 {
            return self.nearest_now(p).map(stiff);
        }
        let (soft, _) = self.back(p)?;
        let stiff = self.nearest_now(p).filter(|_| crease > 0.0).map(stiff);
        Some(stiff.map_or(soft, |stiff| soft.lerp(stiff, crease)))
    }

    /// The bone that is nearest to a point now, in its own thickness.
    fn nearest_now(&self, p: Vec3) -> Option<&Hold> {
        let away = |hold: &Hold| hold.away_now(p) / hold.thick;
        self.holds.iter().min_by(|a, b| away(a).total_cmp(&away(b)))
    }

    /// Where a place of the resting body is now, and how it is turned.
    pub(crate) fn out_of_rest(&self, q: Vec3) -> (Vec3, Quat) {
        let Some(hold) = self.holder(q) else {
            return (q, Quat::IDENTITY);
        };
        let place = self.carry(hold, q);
        let pull = self.pull(hold, q, place);
        let side = pull.x_axis.normalize_or(Vec3::X);
        let up = pull.y_axis.reject_from_normalized(side);
        let up = up.normalize_or(side.any_orthonormal_vector());
        let turn = Mat3::from_cols(side, up, side.cross(up));
        (place, Quat::from_mat3(&turn))
    }
}
