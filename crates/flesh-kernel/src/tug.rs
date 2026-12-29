//! Pulling at skin, for faces that move.

use std::sync::Arc;

use glam::{Quat, Vec3};

use crate::{Armature, Eye, Field, Mouth, Pose, PosedHead, Seat, Side, mirrored, mirrored_turn};

/// The most that the falloff of a tug changes over its reach.
const FALLOFF: f32 = 1.5396;
/// How far tugs in one place can strain the skin before it would fold over itself, at 1.
const MOST_STRAIN: f32 = 0.85;
/// How far around a new tug the skin comes along, on a head and on a bone. A real lip that is
/// pulled up takes the skin along for a fifth of the head's length.
const REACH: [f32; 2] = [0.2, 1.0];
/// A tug this close to another one, relative to how far they reach, is the same.
const SAME: f32 = 0.45;

/// Something that a face or any other body can do, such as a snarl or a breath.
///
/// It says what is different when it is fully there. A [`Pose`] says how much of it is, so
/// that several can happen at once.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Expression {
    pub name: Arc<str>,
    /// How far openings are open, by the names that [`Pose::open`] takes. One that the
    /// creature does not have does nothing.
    pub openings: Vec<(Arc<str>, f32)>,
    /// How joints are turned, by name.
    pub bends: Vec<(Arc<str>, Quat)>,
}

/// A pull at the skin around one place.
///
/// It drags skin along with everything on it, but not teeth, eyeballs or plates. One on a lip
/// leaves the other lip alone, so that it can peel off the teeth.
#[derive(Clone, Debug, PartialEq)]
pub struct Tug {
    pub name: Arc<str>,
    /// The [`Expression`] that it is a part of.
    pub of: Arc<str>,
    /// The bone that it is on, and how far along that.
    pub home: Arc<str>,
    pub along: f32,
    /// Where it is on the resting skin, from there. If the bone has a [`Head`](crate::Head),
    /// this and the rest are in that head's frame and relative to its length. Otherwise they
    /// are in the bone's frame, side, along and front, and relative to how thick it is there.
    pub at: Vec3,
    /// How far around that the skin comes along.
    pub reach: f32,
    /// Where it takes the skin when the expression is fully there. It never goes further than
    /// [`MOST`](Self::MOST) of the reach.
    pub pull: Vec3,
}

impl Tug {
    /// Beyond this the skin would fold over itself.
    pub const MOST: f32 = 0.4;

    /// A tug at a point of the skin of a posed body, which does not pull yet. `None` if there
    /// is no bone there.
    pub fn on(
        name: impl Into<Arc<str>>,
        of: impl Into<Arc<str>>,
        flesh: &Field,
        p: Vec3,
    ) -> Option<Self> {
        let bare = flesh.untugged(p);
        let head = flesh.head_at(p);
        let part = match head {
            Some(head) => flesh.part(&head.home)?,
            None => {
                let weights = flesh.weights(bare, 0.0);
                let nearest = weights.into_iter().max_by(|a, b| a.1.total_cmp(&b.1));
                nearest?.0
            }
        };
        let along = part.posed.coords(bare).t.clamp(0.0, 1.0);
        let on_bone = Footing::on_bone(flesh, &part.name, along)?;
        let (at, reach) = match head {
            Some(head) => (head.inside(head.relaxed(bare)), REACH[0]),
            None => (on_bone.inside(bare), REACH[1]),
        };
        Some(Self {
            name: name.into(),
            of: of.into(),
            home: part.name.clone(),
            along,
            at,
            reach,
            pull: Vec3::ZERO,
        })
    }

    /// Whether both hold the same skin of a posed body.
    pub fn meets(&self, other: &Self, flesh: &Field) -> bool {
        let is_near = self.at.distance(other.at) < SAME * self.reach.min(other.reach);
        let lip = |tug: &Self| Footing::of(flesh, tug).and_then(|(_, head)| ride(head, tug.at).0);
        // Where it is along a bone says the rest.
        let on_head = matches!(Footing::of(flesh, self), Some((_, Some(_))));
        let is_level = on_head || (self.along - other.along).abs() < SAME;
        self.home == other.home && is_near && is_level && lip(self) == lip(other)
    }

    /// Where it holds the skin of a posed body, before it pulls.
    pub fn center(&self, flesh: &Field) -> Option<Vec3> {
        let (footing, head) = Footing::of(flesh, self)?;
        let (_, turn) = ride(head, self.at);
        Some(footing.outside(turned(head, self.at, turn)))
    }

    /// Where it takes that skin when the expression is fully there.
    pub fn tip(&self, flesh: &Field) -> Option<Vec3> {
        let (footing, head) = Footing::of(flesh, self)?;
        let (_, turn) = ride(head, self.at);
        Some(footing.outside(turned(head, self.at + self.pull, turn)))
    }

    /// The same tug, pulling as much further as `by` in the world of a posed body.
    pub fn pulled(&self, flesh: &Field, by: Vec3) -> Option<Self> {
        let (footing, head) = Footing::of(flesh, self)?;
        let (_, turn) = ride(head, self.at);
        let by = footing.turn.inverse() * by / footing.size;
        // The jaw takes it along.
        let by = turned(head, by, -turn) - turned(head, Vec3::ZERO, -turn);
        let pull = (self.pull + by).clamp_length_max(Self::MOST * self.reach);
        pull.is_finite().then(|| Self {
            pull,
            ..self.clone()
        })
    }

    /// The same tug on the skin of `now`, as high above the flesh as `old` is in `was`. Both
    /// bodies are at rest. `None` if its bone is gone.
    pub fn settled(&self, now: &Field, old: &Self, was: &Field) -> Option<Self> {
        let height = was.body(old.center(was)?);
        let at = self.center(now)?;
        if (now.body(at) - height).abs() < 1e-3 * self.reach * Footing::of(now, self)?.0.size {
            return Some(self.clone());
        }
        let skin = now.settle(at);
        let (footing, _) = Footing::of(now, self)?;
        let at = footing.inside(skin + now.normal(skin) * height);
        at.is_finite().then(|| Self { at, ..self.clone() })
    }

    /// The same on the other side of `body`. `None` if it is in the middle, or if its bone
    /// has no twin. Name it before use.
    pub fn twin(&self, body: &Armature) -> Option<Self> {
        let home = body.twin(&self.home)?;
        (home != self.home || self.at.x != 0.0).then(|| Self {
            home,
            at: mirrored(self.at),
            pull: mirrored(self.pull),
            ..self.clone()
        })
    }

    /// How far it is on the left, from -1 for the right to 1.
    pub(crate) fn side(&self, on_head: bool) -> f32 {
        match Side::of(&self.home) {
            Some(Side::Left) => 1.0,
            Some(Side::Right) => -1.0,
            // What is near the middle is a little of both.
            None if on_head => (2.0 * self.at.x / self.reach).clamp(-1.0, 1.0),
            None => side_of(&self.name),
        }
    }

    pub(crate) fn problem(&self) -> Option<&'static str> {
        if !(self.at.is_finite() && self.pull.is_finite() && self.along.is_finite()) {
            Some("every number must be finite")
        } else if !(self.reach.is_finite() && self.reach > 0.0) {
            Some("reach must be positive")
        } else {
            None
        }
    }
}

/// The side that a name tells, from -1 for the right to 1 for the left.
fn side_of(name: &str) -> f32 {
    Side::of(name).map_or(0.0, |side| match side {
        Side::Left => 1.0,
        Side::Right => -1.0,
    })
}

/// How much of an expression there is this far on the left.
pub(crate) fn shared([left, right]: [f32; 2], side: f32) -> f32 {
    right + (left - right) * 0.5 * (1.0 + side)
}

/// A place that a [`Tug`] is measured from, at rest and in a pose.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Footing {
    pub at: Vec3,
    pub turn: Quat,
    pub size: f32,
}

impl Footing {
    fn on_bone(flesh: &Field, home: &str, along: f32) -> Option<Self> {
        let part = flesh.part(home)?;
        let seat = Seat::on(&part.posed, along);
        let [from, to] = part.rest.radii();
        Some(Self {
            at: seat.at,
            turn: seat.turn,
            size: from + (to - from) * along,
        })
    }

    pub fn on_head(head: &PosedHead) -> Self {
        Self {
            at: head.posed.origin,
            turn: head.posed.turn,
            size: head.posed.length,
        }
    }

    /// What a tug is measured from, with the head if there is one.
    fn of<'a>(flesh: &'a Field, tug: &Tug) -> Option<(Self, Option<(usize, &'a PosedHead)>)> {
        let mut heads = flesh.heads().iter().enumerate();
        match heads.find(|(_, head)| head.home == tug.home) {
            Some(head) => Some((Self::on_head(head.1), Some(head))),
            None => Some((Self::on_bone(flesh, &tug.home, tug.along)?, None)),
        }
    }

    fn inside(self, p: Vec3) -> Vec3 {
        self.turn.inverse() * (p - self.at) / self.size
    }

    fn outside(self, p: Vec3) -> Vec3 {
        self.at + self.turn * p * self.size
    }
}

/// Which lip of a mouth a [`PosedTug`] is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lip {
    /// Which of the [heads](crate::Field::heads) it is.
    pub head: usize,
    pub is_lower: bool,
}

/// A [`Tug`] in a pose.
#[derive(Clone, Copy, Debug)]
pub struct PosedTug {
    /// Where it has taken the skin that it holds.
    pub center: Vec3,
    pub reach: f32,
    pub pull: Vec3,
    /// `None` if it moves all of the skin around it.
    pub lip: Option<Lip>,
}

impl PosedTug {
    /// Puts a tug on `head`, if there is one there, or on a bone. `share` is how much of the
    /// expression is there.
    pub(crate) fn new(
        tug: &Tug,
        posed: Footing,
        head: Option<(usize, &PosedHead)>,
        share: f32,
    ) -> Self {
        let reach = tug.reach;
        let pull = (tug.pull * share).clamp_length_max(Tug::MOST * reach);
        let (lip, turn) = ride(head, tug.at);
        let at = turned(head, tug.at, turn);
        let pull = turned(head, tug.at + pull, turn) - at;
        let center = posed.outside(at + pull);
        Self {
            center,
            reach: reach * posed.size,
            pull: center - posed.outside(at),
            lip,
        }
    }

    /// How much of it there is at a point, from 0 to 1.
    fn share(&self, p: Vec3) -> f32 {
        let near = 1.0 - p.distance_squared(self.center) / (self.reach * self.reach);
        near.max(0.0) * near.max(0.0)
    }

    /// How much it stretches or squeezes the skin at most.
    pub fn strain(&self) -> f32 {
        FALLOFF * self.pull.length() / self.reach
    }
}

/// Which lip a place on a resting head is on, and how far it turns with the jaw.
fn ride(head: Option<(usize, &PosedHead)>, at: Vec3) -> (Option<Lip>, f32) {
    let Some((index, head)) = head else {
        return (None, 0.0);
    };
    let Some(mouth) = head.mouth else {
        return (None, 0.0);
    };
    let (is_lower, is_lip) = mouth.lip_at(at, head.rest_open);
    let lip = is_lip.then_some(Lip {
        head: index,
        is_lower,
    });
    let resting = Mouth {
        open: head.rest_open,
        ..mouth
    };
    let share = match (lip, is_lower) {
        (Some(_), true) => 1.0,
        (Some(_), false) => 0.0,
        _ => resting.jaw_share(at),
    };
    (lip, share * (head.rest_open - mouth.open))
}

/// Turns a place on a head about the hinge of its jaw.
fn turned(head: Option<(usize, &PosedHead)>, at: Vec3, turn: f32) -> Vec3 {
    let mouth = head.and_then(|(_, head)| head.mouth);
    mouth.map_or(at, |mouth| mouth.turned(at, turn))
}

/// Holds tugs that meet in one place back, so that together they do not fold the skin.
pub(crate) fn eased(mut tugs: Vec<PosedTug>) -> Vec<PosedTug> {
    let strain = |tug: &PosedTug| -> f32 {
        let near = tugs.iter();
        let near = near.filter(|other| other.center.distance(tug.center) < other.reach + tug.reach);
        near.map(PosedTug::strain).sum()
    };
    let most = tugs.iter().map(strain).fold(0.0, f32::max);
    if most > MOST_STRAIN {
        for tug in &mut tugs {
            let held = tug.pull * (1.0 - MOST_STRAIN / most);
            tug.center -= held;
            tug.pull -= held;
        }
    }
    tugs
}

/// Where the skin at a point comes from.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pulled {
    pub at: Vec3,
    /// The same for the upper and the lower lip of one of the heads, if they were pulled apart
    /// here.
    pub lips: Option<(usize, [Vec3; 2])>,
}

impl Pulled {
    /// For a head, where the skin of its lips comes from.
    pub fn lips_of(&self, head: usize) -> [Vec3; 2] {
        match self.lips {
            Some((index, lips)) if index == head => lips,
            _ => [self.at; 2],
        }
    }
}

/// Undoes some tugs at a point.
pub(crate) fn pulled_back(tugs: &[PosedTug], heads: &[PosedHead], p: Vec3) -> Pulled {
    let mut all = Vec3::ZERO;
    let mut lips = [Vec3::ZERO; 2];
    let mut head = None;
    for tug in tugs {
        let share = tug.share(p);
        if share == 0.0 {
            continue;
        }
        match tug.lip {
            // Where two mouths are this close, the first one counts.
            Some(lip) if *head.get_or_insert(lip.head) == lip.head => {
                lips[usize::from(lip.is_lower)] += tug.pull * share;
            }
            _ => all += tug.pull * share,
        }
    }
    let at = p - all;
    let Some(head) = head else {
        return Pulled { at, lips: None };
    };
    // Lips are one at the corner.
    let joined = 1.0 - heads[head].parted(p);
    let [upper, lower] = lips;
    let lips = [at - upper - lower * joined, at - lower - upper * joined];
    let is_lower = heads[head].is_nearer_to_lower(lips);
    Pulled {
        at: lips[usize::from(is_lower)],
        lips: Some((head, lips)),
    }
}

impl Armature {
    pub fn expressions(&self) -> &[Expression] {
        &self.expressions
    }

    pub fn expression(&self, name: &str) -> Option<&Expression> {
        self.expressions.iter().find(|own| *own.name == *name)
    }

    /// Adds an expression, or replaces the one by that name.
    pub fn set_expression(&mut self, expression: Expression) {
        let mut own = self.expressions.iter_mut();
        match own.find(|own| own.name == expression.name) {
            Some(own) => *own = expression,
            None => self.expressions.push(expression),
        }
    }

    pub fn tugs(&self) -> &[Tug] {
        &self.tugs
    }

    pub fn add_tug(&mut self, tug: Tug) {
        self.tugs.push(tug);
    }

    /// Changes the pull that has the same name to `tug`.
    pub fn set_tug(&mut self, tug: Tug) {
        if let Some(own) = self.tugs.iter_mut().find(|own| own.name == tug.name) {
            *own = tug;
        }
    }

    /// How far a jaw, a lid or a look is open at rest, by the name that [`Pose::open`] takes.
    pub fn resting_opening(&self, name: &str) -> Option<f32> {
        let mut heads = self.heads().iter();
        if let Some(head) = heads.find(|head| *head.name == *name) {
            return Some(head.mouth.as_ref()?.open);
        }
        let eye: &Eye = self.eyes().iter().find(|eye| eye.opens(name))?;
        Some(match &name[eye.name.len()..] {
            ".look_front" => eye.look.x,
            ".look_up" => eye.look.y,
            _ => eye.open,
        })
    }

    /// The same pose with its expressions put into its joints and openings.
    pub fn expressed(&self, pose: &Pose) -> Pose {
        let mut all = pose.clone();
        let shaping = all.shaping.take();
        for (name, shares) in std::mem::take(&mut all.expressions) {
            // That one is in the joints and openings already.
            if shaping.as_ref() == Some(&name) {
                continue;
            }
            let Some(expression) = self.expression(&name) else {
                continue;
            };
            for (name, to) in &expression.openings {
                let Some(rest) = self.resting_opening(name) else {
                    continue;
                };
                // Lids go with their eye until one has a place of its own.
                let share = shared(shares, side_of(name));
                let whole = name
                    .split_once(".lid")
                    .and_then(|(eye, _)| all.opening(eye));
                let from = all.opening(name).or(whole).unwrap_or(rest);
                let to = from + share * (to - rest);
                let most = match name.split_once('.') {
                    Some((_, "look_front" | "look_up")) => None,
                    _ if self.heads().iter().any(|head| head.name == *name) => Some(Mouth::WIDEST),
                    _ => Some(1.0),
                };
                all.open(name, Some(most.map_or(to, |most| to.clamp(0.0, most))));
            }
            for (name, bend) in &expression.bends {
                if let Some(joint) = self.find(name) {
                    let share = shared(shares, side_of(name));
                    let more = Quat::IDENTITY.slerp(*bend, share);
                    let to = (all.rotation(joint) * more).normalize();
                    all.bend(joint, to);
                }
            }
        }
        all
    }
}

impl Expression {
    /// The same as seen in a mirror, with `twin` for the names on the other side.
    pub fn mirrored(&self, twin: impl Fn(&str) -> Option<Arc<str>>) -> Self {
        let openings = self.openings.iter();
        let openings = openings.filter_map(|(name, to)| {
            let (part, rest) = name.split_once('.').unwrap_or((name, ""));
            let part = twin(part)?;
            let dot = if rest.is_empty() { "" } else { "." };
            Some((format!("{part}{dot}{rest}").into(), *to))
        });
        let bends = self.bends.iter();
        let bends = bends.filter_map(|(name, turn)| Some((twin(name)?, mirrored_turn(*turn))));
        Self {
            name: self.name.clone(),
            openings: openings.collect(),
            bends: bends.collect(),
        }
    }
}
