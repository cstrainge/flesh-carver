use glam::{Vec2, Vec3};

use crate::head::{cell, weights};

/// Shut lips still show a line this wide.
const LINE: f32 = 0.005;
/// How round the lips are.
pub(crate) const LIP: f32 = 0.014;
/// What is left of that in a mouth without lips.
const THIN: f32 = 0.2;
/// How thick the lips are before the mouth gets higher than its opening, how fast it does,
/// and by how much at most.
const THICK: f32 = 0.026;
pub(crate) const RISE: f32 = 0.5;
const HOLLOW: f32 = 0.04;
/// How wide the furrow is between the gums and a tongue, how steeply that rises beyond, and by
/// how much at most.
const FURROW: f32 = 0.006;
pub(crate) const SWELL: f32 = 0.7;
const TONGUE: f32 = 0.03;
/// How far the cheeks draw back between the jaws, relative to how far those are apart.
const CHEEK: f32 = 0.9;
/// The same for tight corners. In all, they go back this many times how round they are.
const SNUG: f32 = 1.8;
/// Along how much of such a corner the lips bend to it, relative to how round it is.
const SOFT_CORNER: f32 = 1.2;
/// How far such a mouth opens for [`Mouth::ajar`], in radians.
const TIGHT_AJAR: f32 = 0.14;
/// How fast a mouth with cheeks goes back behind its corners under the skin, how far it does
/// when it is at its fastest, and how much closer to the cheeks the teeth there get.
const INWARD: f32 = 3.0;
const SHALLOW: f32 = 0.1;
const SPREAD: f32 = 0.35;
/// The cheeks end at least this far in front of the hinge.
const LEAST_CHEEK: f32 = 0.05;
/// How steep the line of the mouth on a snout is at most, up and down, in radians.
const SNOUT: [f32; 2] = [-0.4, 0.6];
/// How round the corners are, unless a mouth says so.
const ROUND: f32 = 0.09;
/// How far under the skin the middle of a tooth is, and how far the first is from the corner.
const INSET: f32 = 0.022;
/// How wide a blunt tooth still is at its end, and how much narrower than wide a flat one is.
const BLUNT: f32 = 0.88;
const FLATTEST: f32 = 0.6;
/// How far under the skin of the other jaw the teeth behind its lip stay at least.
const HIDDEN: f32 = 0.004;
/// How much narrower than the lower lip the upper one is where the lower teeth stand outside.
const PINCH: f32 = 0.012;
/// The inset of upper teeth that hang over a lower jaw without lips.
const FLUSH: f32 = 0.001;
/// A tooth no deeper than this under the other lip stands outside of that.
const OUTSIDE: f32 = -0.009;
/// The inset of the upper and the lower jaw there.
const PINCHED: [f32; 2] = [0.018, 0.006];
/// The inset of the upper and the lower jaw where the upper teeth hang over the lower lip.
const OVERBITE: [f32; 2] = [0.011, 0.018];
/// The most that a tooth is longer or shorter than the rest say it should be.
const LONGER: [f32; 2] = [0.05, 8.0];
/// The furthest that the lips bend off the straight line, relative to the length.
const DEEPEST: f32 = 0.2;
/// The thickest that a tooth is, so that it stays inside the gum.
const THICKEST: f32 = 0.018;
const BEHIND: f32 = 0.03;
/// The corners are at least this far in front of the hinge.
const LEAST_JAW: f32 = 0.13;
const GUM_STEPS: usize = 48;
/// How far a tooth curves back, relative to how long it is.
const HOOK: f32 = 0.1;
/// Keeps the distance to a curved cone from changing faster than one goes.
const TOOTH_STEP: f32 = 0.7;
/// The mouth ends this far in front of the skin. What melts into the head bulges out a little.
const AHEAD: f32 = 0.055;
/// The jaw turns as a whole down to here, in radians below the line of the mouth, unless a
/// mouth says so. From there on back to the neck, the throat stretches.
const THROAT: f32 = 1.9;
/// How much further it stretches from there until nothing moves.
const NECK: f32 = std::f32::consts::PI - THROAT;
/// The jaw opens at most this much of the way down to the throat, so that the cheeks end first.
const GAPE: f32 = 0.7;
/// How far past the jaws the cheek behind the corner stretches, relative to how far those are
/// open, and how far behind the corner it does so in full, relative to how round that is.
const DRAPE: f32 = 0.4;
const BEHIND_CORNER: f32 = 4.0 / 3.0;
/// How much uneven teeth differ: how far they are off their places, relative to the space for
/// each, how much longer they are, and how they lean, in radians.
const UNEVEN: [f32; 3] = [0.35, 0.3, 0.3];

/// A mouth that opens on a hinge, in a head.
///
/// The skin of the head stays one piece. What is below the line of the mouth turns about
/// the hinge, the cheeks stretch behind the corners, and the mouth is hollowed out between.
/// All of it is relative to the length of the head.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mouth {
    /// Where the jaw hangs: along from the back, and up.
    pub hinge: Vec2,
    /// How far the line of the mouth goes down from the hinge to the nose, in radians.
    pub line: f32,
    /// Where the corners are, along the head from 0 at the back to 1 at the nose.
    pub corner: f32,
    /// How far the jaw is open, in radians.
    pub open: f32,
    /// How far the corners are pulled up from the front, or down below zero.
    pub smile: f32,
    /// How far the line of the lips goes up in places evenly from the corner to the front,
    /// on a smooth curve. `bends` says how many count.
    pub lips: [f32; Self::MOST_BENDS],
    pub bends: usize,
    /// How many teeth there are on each side of each jaw.
    pub teeth: usize,
    /// How long they are.
    pub long: f32,
    /// How much longer each tooth of the upper and the lower jaw is than the rest says, from
    /// the corner to the front. Only as many as there are teeth count, or as many as were
    /// `shaped`. See [`lengths`](Self::lengths).
    pub longer: [[f32; Self::MOST_TEETH]; 2],
    /// How many teeth there were when they got those lengths, or 0 if there are still as many.
    /// So they come back when there are as many again.
    pub shaped: usize,
    /// How thick they are for their length. 1 is as usual.
    pub thick: f32,
    /// How blunt they are, from 0 for a point to 1 for a peg with a rounded end.
    pub blunt: f32,
    /// How flat they are from front to back, from 0 for round to 1 for a chisel. Toward the
    /// corners of the mouth they get rounder.
    pub flat: f32,
    /// How far the upper teeth hang outside the lower lip, from 0 for not at all to 1.
    pub overbite: f32,
    /// How much longer the fangs are than the rest, from 0 for not at all to 1.
    pub fangs: f32,
    /// How far they lean out of the mouth, in radians. Below zero they lean in.
    pub lean: f32,
    /// How much each differs from the next in place, length and lean, from 0 to 1.
    pub uneven: f32,
    /// How thick the tongue on the floor of the mouth is, from 0 for none to 1.
    pub tongue: f32,
    /// How far the mouth goes on behind its corners, inside of the cheeks, with teeth there.
    pub cheeks: f32,
    /// How far down around the hinge the jaw goes, in radians below the line of the mouth. From
    /// there the skin stretches to the neck.
    pub throat: f32,
    /// How round the corners are. Short mouths need small numbers, or the round corners meet.
    pub round_corners: f32,
    /// How full and round the lips are, from 0 for skin on skin to 2. 1 is as usual.
    pub full: f32,
    /// The color of the gums and of all that is behind them, as light.
    pub color: Vec3,
    /// The color of the teeth at their tips, as light. Toward the gums they are darker.
    pub ivory: Vec3,
}

impl Default for Mouth {
    fn default() -> Self {
        Self {
            hinge: Vec2::new(0.27, -0.05),
            line: 0.03,
            corner: 0.58,
            open: 0.0,
            smile: 0.0,
            lips: [0.0; Self::MOST_BENDS],
            bends: 0,
            teeth: 9,
            long: 0.035,
            longer: [[1.0; Self::MOST_TEETH]; 2],
            shaped: 0,
            thick: 1.0,
            blunt: 0.0,
            flat: 0.0,
            overbite: 0.0,
            fangs: 0.5,
            lean: 0.0,
            uneven: 0.0,
            tongue: 0.0,
            cheeks: 0.0,
            throat: THROAT,
            round_corners: ROUND,
            full: 1.0,
            color: Self::GUM,
            ivory: Self::IVORY,
        }
    }
}

impl Mouth {
    /// The color inside of a mouth that does not say so.
    pub const GUM: Vec3 = Vec3::new(0.115, 0.010, 0.017);
    /// The color of teeth that do not say so.
    pub const IVORY: Vec3 = Vec3::new(0.27, 0.21, 0.135);
    /// The furthest that a jaw opens.
    pub const WIDEST: f32 = 1.1;
    /// With its corners this far ahead there is no mouth left.
    pub const NONE: f32 = 0.95;
    /// The furthest that the line of the mouth goes down or up. That is a little past straight
    /// down, for a mouth on the underside of a head, or on the flat face of one that stands
    /// upright.
    pub const STEEPEST: f32 = 1.9;
    pub const MOST_TEETH: usize = 20;
    pub const MOST_BENDS: usize = 20;
    /// As many bends as a mouth gets when its lips are first bent.
    const NEW_BENDS: usize = 16;

    /// The nearest to this that a head can have.
    pub fn limited(self) -> Self {
        let hinge = self.hinge.x.clamp(-0.2, 0.6);
        let corner = self.corner.clamp(hinge + LEAST_JAW, Self::NONE);
        let throat = self.throat.clamp(0.5, THROAT);
        Self {
            throat,
            round_corners: self.round_corners.clamp(0.005, 0.2),
            line: self.line.clamp(-Self::STEEPEST, Self::STEEPEST),
            hinge: self.hinge.clamp(Vec2::new(-0.2, -0.5), Vec2::new(0.6, 0.5)),
            corner,
            cheeks: self.cheeks.clamp(0.0, corner - hinge - LEAST_CHEEK),
            open: self.open.clamp(0.0, self.widest()),
            smile: self.smile.clamp(-1.0, 1.0),
            lips: self.lips.map(|lip| lip.clamp(-DEEPEST, DEEPEST)),
            bends: self.bends.min(Self::MOST_BENDS),
            longer: self
                .longer
                .map(|jaw| jaw.map(|by| by.clamp(LONGER[0], LONGER[1]))),
            thick: self.thick.clamp(0.2, 3.0),
            blunt: self.blunt.clamp(0.0, 1.0),
            flat: self.flat.clamp(0.0, 1.0),
            overbite: self.overbite.clamp(0.0, 1.0),
            teeth: self.teeth.min(Self::MOST_TEETH),
            shaped: match self.shaped.min(Self::MOST_TEETH) {
                shaped if shaped == self.teeth => 0,
                shaped => shaped,
            },
            long: self.long.clamp(0.005, 0.15),
            fangs: self.fangs.clamp(0.0, 1.0),
            lean: self.lean.clamp(-1.0, 1.2),
            uneven: self.uneven.clamp(0.0, 1.0),
            tongue: self.tongue.clamp(0.0, 1.0),
            full: self.full.clamp(0.0, 2.0),
            color: self.color.clamp(Vec3::ZERO, Vec3::ONE),
            ivory: self.ivory.clamp(Vec3::ZERO, Vec3::ONE),
        }
    }

    /// The way that teeth curve. On a snout that is straight back, however its lips slope, and
    /// on a mouth that is steeper than those it turns with the mouth.
    fn throatward(&self) -> Vec3 {
        let [up, down] = SNOUT;
        let (rise, back) = (self.line - self.line.clamp(up, down)).sin_cos();
        Vec3::new(0.0, rise, -back)
    }

    /// The same mouth open this far, with a throat that lets it.
    pub fn opened(self, to: f32) -> Self {
        let throat = self.throat.max(to.min(Self::WIDEST) / GAPE);
        Self {
            open: to,
            throat,
            ..self
        }
        .limited()
    }

    /// The furthest that this one opens.
    pub fn widest(&self) -> f32 {
        Self::WIDEST.min(GAPE * self.throat.clamp(0.5, THROAT))
    }

    /// The same mouth with its line through a point of the skin.
    pub fn through(self, q: Vec3) -> Self {
        let from = self.on_line(q);
        Self {
            line: self.line - from.y.atan2(from.x.max(1e-3)),
            ..self
        }
        .limited()
    }

    /// Whether a point of the skin is on the lower jaw.
    pub fn is_on_jaw(&self, q: Vec3) -> bool {
        let at = self.on_line(q);
        self.below(at) > 0.5 * self.open
    }

    /// Where a point of the lower jaw goes for each radian that the jaw opens.
    pub fn turning(&self, q: Vec3) -> Vec3 {
        let from = Vec2::new(q.z, q.y) - self.hinge;
        let way = -from.perp();
        Vec3::new(0.0, way.y, way.x)
    }

    pub(crate) fn is_fine(&self) -> bool {
        let numbers = [
            self.hinge.x,
            self.hinge.y,
            self.thick,
            self.blunt,
            self.flat,
            self.overbite,
            self.line,
            self.corner,
            self.open,
            self.smile,
            self.long,
            self.fangs,
            self.lean,
            self.uneven,
            self.tongue,
            self.cheeks,
            self.throat,
            self.round_corners,
        ];
        let lists = self.lips.iter().chain(self.longer.iter().flatten());
        numbers.iter().chain(lists).all(|number| number.is_finite())
    }

    /// How much faster distances change than in the same head with its mouth shut.
    pub(crate) fn stretch(&self) -> f32 {
        1.0 + self.open / NECK + 0.3 * self.open
    }

    /// How much opening it adds to how far the head reaches.
    pub(crate) fn swing(&self) -> f32 {
        // A mouth on the underside has much of its jaw beside the hinge, not in front of it.
        let far = (1.0 - self.hinge.x).max(0.8 * self.line.sin().abs());
        2.0 * (0.5 * self.open).sin() * far
    }

    /// Along the line of the mouth from the hinge, and up from it.
    fn on_line(&self, q: Vec3) -> Vec2 {
        let from = Vec2::new(q.z, q.y) - self.hinge;
        Vec2::from_angle(self.line).rotate(from)
    }

    /// How far a place [along the line](Self::on_line) is below the upper lip, as an angle at
    /// the hinge. Well behind the corners it is how far below the straight line.
    fn below(&self, at: Vec2) -> f32 {
        let away = at.length();
        let bent = (1.0 - self.drapes(away)) * self.bend(away) / away.max(1e-3);
        bent - at.y.atan2(at.x)
    }

    /// Where the skin at `q` is while the mouth is shut.
    pub(crate) fn shut(&self, q: Vec3) -> Vec3 {
        if self.open == 0.0 {
            return q;
        }
        let at = self.on_line(q);
        let below = self.below(at);
        if below <= -DRAPE * self.open {
            return q;
        }
        let back = ((below - self.throat) / NECK).min(1.0);
        // Between the lips all of it comes from the line.
        let turn = (self.open * (1.0 - back.max(0.0))).min(below.max(0.0));
        // Down the throat and around the back there are no cheeks.
        let drape = if below < self.throat {
            self.drapes(at.length())
        } else {
            0.0
        };
        self.turned(q, turn + drape * (below - draped(below, self.open) - turn))
    }

    /// How much the skin at this distance from the hinge stretches as a cheek, from 0 in front
    /// of the corner to 1 well behind it.
    fn drapes(&self, away: f32) -> f32 {
        let t = (self.corner - self.hinge.x - away) / (BEHIND_CORNER * self.round_corners);
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    /// How far to turn the skin at `q` back about the hinge to where it is with the jaw as
    /// far open as `rest`.
    pub(crate) fn relaxing(&self, q: Vec3, rest: f32) -> f32 {
        let at = self.on_line(q);
        let below = self.below(at);
        let drape = self.drapes(at.length());
        let stiff = self.stiffly_relaxing(below, rest);
        // Down the throat it is as stiff as elsewhere.
        if drape == 0.0 || below >= self.throat {
            return stiff;
        }
        let shut = draped(below, self.open);
        if shut >= self.throat - rest {
            return stiff;
        }
        // Where the same skin is at rest.
        let [mut low, mut high] = [shut, shut + rest];
        for _ in 0..DRAPE_STEPS {
            let middle = 0.5 * (low + high);
            if draped(middle, rest) < shut {
                low = middle;
            } else {
                high = middle;
            }
        }
        stiff + drape * (below - 0.5 * (low + high) - stiff)
    }

    /// The same where there is no cheek.
    fn stiffly_relaxing(&self, below: f32, rest: f32) -> f32 {
        if below <= 0.0 {
            return 0.0;
        }
        if below < self.open {
            // Between the jaws.
            return (self.open - rest) * below / self.open;
        }
        let end = self.throat + NECK;
        if below >= end {
            return 0.0;
        }
        let shut = below - self.open * (1.0 - ((below - self.throat) / NECK).max(0.0));
        let relaxed = if shut <= self.throat - rest {
            shut + rest
        } else {
            (shut + rest * end / NECK) / (1.0 + rest / NECK)
        };
        below - relaxed
    }

    /// Turns a point about the hinge, up from below for `angle` above zero.
    pub(crate) fn turned(&self, q: Vec3, angle: f32) -> Vec3 {
        let to = Vec2::from_angle(angle).rotate(Vec2::new(q.z, q.y) - self.hinge) + self.hinge;
        Vec3::new(q.x, to.y, to.x)
    }

    /// Where the lips go through at a place from the corner, at 0, to the front, at 1.
    fn lip(&self, ahead: f32) -> f32 {
        if self.bends < 4 {
            return 0.0;
        }
        let (first, t) = cell(ahead, self.bends);
        let four = weights(t).into_iter().enumerate();
        let near = |i: usize| self.lips[(first + i).saturating_sub(1).min(self.bends - 1)];
        four.map(|(i, weight)| weight * near(i)).sum()
    }

    /// How much slower distances to the lips must grow because of how they bend.
    pub fn steepness(&self) -> f32 {
        let step = (1.0 - self.corner) / (self.bends.max(4) - 1) as f32;
        let bends = self.lips[..self.bends].windows(2);
        let steep = bends.map(|two| (two[1] - two[0]).abs() / step);
        steep.fold(0.0, f32::max).hypot(1.0)
    }

    /// The left side of the shut lips, on skin that is `skin` away from a point, from the
    /// corner to the front.
    pub(crate) fn lips_on(&self, skin: impl Fn(Vec3) -> f32) -> Vec<Vec3> {
        const PLACES: usize = 16;
        const FURTHEST: f32 = 2.5;
        let line = Vec2::from_angle(-self.line);
        let place = |along: f32, side: f32| {
            let at = self.hinge + line * along + line.perp() * self.bend(along);
            Vec3::new(side, at.y, at.x)
        };
        // As far as something goes that is true from `low` on.
        let furthest = |[mut low, mut high]: [f32; 2], is_in: &dyn Fn(f32) -> bool| {
            for _ in 0..16 {
                let middle = 0.5 * (low + high);
                if is_in(middle) {
                    low = middle;
                } else {
                    high = middle;
                }
            }
            low
        };
        let corner = self.corner - self.hinge.x;
        let front = furthest([corner, FURTHEST], &|along| skin(place(along, 0.0)) < 0.0);
        let places = (0..=PLACES).map(|i| {
            // Closer together in front, where they go around.
            let t = (0.5 * std::f32::consts::PI * i as f32 / PLACES as f32).sin();
            let along = corner + (front - corner) * t;
            place(
                along,
                furthest([0.0, 1.0], &|side| skin(place(along, side)) < 0.0),
            )
        });
        places.collect()
    }

    /// Where a point of the shut head is from the corner, at 0, to the front, at 1, and how
    /// far above the lips.
    pub fn from_lips(&self, q: Vec3) -> [f32; 2] {
        let at = self.on_line(q);
        let ahead = (at.x + self.hinge.x - self.corner) / (1.0 - self.corner);
        [ahead, at.y - self.bend(at.x)]
    }

    /// Bends the lips by this much at a place from the corner, at 0, to the front, at 1.
    /// The lips around come along, up to about `size` away.
    pub fn bent(mut self, ahead: f32, by: f32, size: f32) -> Self {
        if self.bends < 4 {
            self.bends = Self::NEW_BENDS;
            self.lips = [0.0; Self::MOST_BENDS];
        }
        let step = 1.0 / (self.bends - 1) as f32;
        let wide = (size / (1.0 - self.corner)).max(0.8 * step);
        let mut bumps = self;
        for (i, lip) in bumps.lips.iter_mut().enumerate() {
            let away = (i as f32 * step - ahead) / wide;
            *lip = (-0.5 * away * away).exp();
        }
        let peak = bumps.lip(ahead);
        for (lip, bump) in self.lips.iter_mut().zip(bumps.lips) {
            *lip += by * bump / peak;
        }
        self.limited()
    }

    /// The same with another number of teeth, whose lengths go on the way the old ones did.
    /// Those that were shaped come back with their number.
    pub fn with_teeth(mut self, count: usize) -> Self {
        let shaped = match self.shaped {
            0 => self.teeth,
            shaped => shaped,
        };
        self.teeth = count.min(Self::MOST_TEETH);
        let mut lengths = self.longer.iter().flat_map(|jaw| &jaw[..shaped]);
        // Teeth that are all alike are nothing to remember.
        let is_plain = lengths.all(|by| *by == self.longer[0][0]);
        if is_plain && shaped > 0 {
            self.longer = [[self.longer[0][0]; Self::MOST_TEETH]; 2];
        }
        self.shaped = match is_plain || shaped == self.teeth {
            true => 0,
            false => shaped,
        };
        self
    }

    /// How much longer each tooth is than the rest says, for as many as there are now.
    pub fn lengths(&self) -> [[f32; Self::MOST_TEETH]; 2] {
        let old = self.shaped.min(Self::MOST_TEETH);
        let count = self.teeth.min(Self::MOST_TEETH);
        if old == 0 || count == 0 {
            return self.longer;
        }
        self.longer.map(|jaw| {
            std::array::from_fn(|i| {
                let at = i.min(count - 1) as f32 * (old - 1) as f32;
                let at = at / (count.max(2) - 1) as f32;
                let first = (at as usize).min(old - 1);
                let next = (first + 1).min(old - 1);
                jaw[first] + (jaw[next] - jaw[first]) * (at - first as f32)
            })
        })
    }

    /// The same with this tooth of the upper or the lower jaw longer by so much. From then on
    /// the teeth that there are now are the ones that were shaped.
    pub fn with_longer(mut self, jaw: usize, index: usize, by: f32) -> Self {
        self.longer = self.lengths();
        self.shaped = 0;
        self.longer[jaw][index] += by;
        self
    }

    /// Whether a point is nearer to the lower lip, where the skin of both lips comes from two
    /// places.
    pub(crate) fn is_nearer_to_lower(&self, lips: [Vec3; 2]) -> bool {
        let upper = self.on_line(lips[0]);
        let lower = Vec2::from_angle(self.open).rotate(self.on_line(lips[1]));
        self.bend(lower.x) - lower.y > upper.y - self.bend(upper.x)
    }

    /// How freely one lip moves without the other, from 0 at the corner to 1.
    pub(crate) fn parted(&self, q: Vec3) -> f32 {
        let upper = self.on_line(q);
        let lower = Vec2::from_angle(self.open).rotate(upper);
        let ahead = (upper.x.max(lower.x) + self.hinge.x - self.corner) / (1.0 - self.corner);
        let t = (ahead / PARTED).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    /// Whether a place on a head whose jaw is this far open is on the lower jaw, and whether
    /// it is on a lip there. Close to the corner both lips move together.
    pub(crate) fn lip_at(&self, q: Vec3, open: f32) -> (bool, bool) {
        let resting = Self { open, ..*self };
        let is_lower = resting.is_nearer_to_lower([q; 2]);
        (is_lower, resting.parted(q) > 0.5)
    }

    /// How far the lips bend off the straight line.
    fn bend(&self, along: f32) -> f32 {
        let corner = self.corner - self.hinge.x;
        let ahead = ((along - corner) / (1.0 - self.corner)).clamp(0.0, 1.2);
        self.lip(ahead) - 0.05 * self.smile * ahead * ahead
    }

    /// Distance to the hollow of the mouth, where the skin of the head is `skin` away.
    pub(crate) fn hollow(&self, q: Vec3, skin: f32) -> f32 {
        self.hollow_between([q; 2], skin)
    }

    /// The same where the skin of the upper and of the lower lip come from two places.
    pub(crate) fn hollow_between(&self, lips: [Vec3; 2], skin: f32) -> f32 {
        let upper = self.on_line(lips[0]);
        let lower = Vec2::from_angle(self.open).rotate(self.on_line(lips[1]));
        let above = upper.y - self.bend(upper.x);
        let below = self.bend(lower.x) - lower.y;
        let deep = (-skin - THICK).max(0.0);
        let rise = level(RISE * deep, HOLLOW);
        // A tongue lies along the middle of the floor, with a furrow around it.
        let tongue = self.tongue * level(SWELL * (deep - FURROW).max(0.0), TONGUE);
        let floor = rise + self.tongue * (level(RISE * FURROW, HOLLOW).min(rise) - rise) - tongue;
        let steep = self.steepness();
        let gap = (above / steep - rise).max(below / steep - floor) - LINE * self.round() / LIP;
        // The cheeks draw back between the jaws, and inside it goes on to the throat.
        let between = round_max(above, below, self.round_corners).min(0.0);
        let drawn = self.drawn();
        let corner = self.corner - self.hinge.x - upper.x.max(lower.x) + drawn * between;
        let inward = INWARD * (self.cheeks / SHALLOW).min(1.0);
        let inside = level(inward * deep, self.cheeks.max(1e-6));
        let slower = (1.0 + drawn) / (1.0 + drawn + inward);
        let corner = (corner - 2.0 * rise - inside) / (1.0 + drawn) * slower;
        round_max(gap, corner, 0.3 * self.round_corners * slower).max(skin - AHEAD)
    }

    /// How far the corner goes back between the jaws, relative to how far it is from them.
    ///
    /// The cheeks of a snout are along its sides, so that is a lot. On a flat face, where
    /// corners are tight, it would tear the mouth open to the ears. There it stops.
    fn drawn(&self) -> f32 {
        let half = (0.5 * self.open * (self.corner - self.hinge.x)).max(1e-4);
        let snug = SNUG * (self.round_corners / half).min(1.0);
        CHEEK + self.tightness() * (snug - CHEEK)
    }

    /// How round the lips are, relative to the length of the head.
    pub(crate) fn round(&self) -> f32 {
        LIP * (THIN + (1.0 - THIN) * self.full)
    }

    /// Takes the hollow out of flesh that is `flesh` away.
    pub(crate) fn carve(&self, flesh: f32, hollow: f32) -> f32 {
        round_max(flesh, -hollow, self.round())
    }

    /// `q` as it is seen from the lower jaw when that is shut.
    pub(crate) fn on_jaw(&self, q: Vec3) -> Vec3 {
        self.turned(q, self.open)
    }

    /// Where the jaw hangs.
    pub fn hinge(&self) -> Vec3 {
        Vec3::new(0.0, self.hinge.y, self.hinge.x)
    }

    /// The way the shut jaw points from there.
    pub fn jaw_way(&self) -> Vec3 {
        let way = Vec2::from_angle(-self.line - self.open);
        Vec3::new(0.0, way.y, way.x)
    }

    /// How much of the way a point of the skin goes along with the jaw, from 0 to 1.
    pub(crate) fn jaw_share(&self, q: Vec3) -> f32 {
        // Shut lips part right at the line. Behind the corner the cheek stretches.
        let at = self.on_line(q);
        let ahead = at.x + self.hinge.x - self.corner;
        // On a flat face the lips are short, and all of them bend to the corner.
        let soft = self.tightness() * self.round_corners;
        let cheek = if soft > 0.0 {
            let t = (1.0 - ahead / (SOFT_CORNER * soft)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        } else {
            f32::from(ahead <= 0.0)
        };
        let [lip, behind] = [1e-3, 0.3].map(|least| self.share_within(at, least));
        lip + cheek * (behind - lip)
    }

    /// The place on the line of the shut lips above or below one behind their corner. Those in
    /// front of it stay where they are.
    pub(crate) fn on_lips(&self, q: Vec3) -> Vec3 {
        let mut at = self.on_line(q);
        at.y += (self.bend(at.x) - at.y) * self.behind(at);
        let to = Vec2::from_angle(-self.line).rotate(at) + self.hinge;
        Vec3::new(q.x, to.y, to.x)
    }

    /// Whether a place on the line is behind the corner, from 0 in front of it to 1.
    fn behind(&self, at: Vec2) -> f32 {
        let behind = (self.corner - self.hinge.x - at.x) / (0.25 * self.round_corners);
        (1.0 + behind).clamp(0.0, 1.0)
    }

    /// The same for a point.
    pub(crate) fn is_behind(&self, q: Vec3) -> f32 {
        self.behind(self.on_line(q))
    }

    /// The same for what is inside of the mouth, where nothing stretches.
    pub(crate) fn floor_share(&self, q: Vec3) -> f32 {
        self.share_within(self.on_line(q), 1e-3)
    }

    fn share_within(&self, at: Vec2, least: f32) -> f32 {
        let below = self.below(at);
        let throat = (below - self.throat) / NECK;
        (below / self.open.max(least)).clamp(0.0, 1.0) * (1.0 - throat.clamp(0.0, 1.0))
    }

    /// How far it opens at most for making a mesh of it that is shut again afterwards. On a
    /// flat face a lot of cheek would have to go back into a line.
    pub(crate) fn ajar(&self, least: f32, most: f32) -> f32 {
        most + self.tightness() * (least.max(TIGHT_AJAR).min(most) - most)
    }

    /// How much this is the mouth of a flat face, whose corners do not go back when it opens.
    pub(crate) fn tightness(&self) -> f32 {
        (2.0 - 2.0 * self.round_corners / ROUND).clamp(0.0, 1.0)
    }

    /// The place in the open mouth of what is at `q` when it is shut, on the lower jaw.
    pub fn dropped(&self, q: Vec3) -> Vec3 {
        let from = Vec2::new(q.z, q.y) - self.hinge;
        let open = Vec2::from_angle(-self.open).rotate(from) + self.hinge;
        Vec3::new(q.x, open.y, open.x)
    }

    /// The teeth on the left of both jaws of a shut head whose skin is `skin` away from a
    /// point. The right is the same.
    pub(crate) fn grow_teeth(&self, skin: impl Fn(Vec3) -> f32) -> Vec<Tooth> {
        let count = self.teeth.min(Self::MOST_TEETH);
        let line = Vec2::from_angle(-self.line);
        let place = |along: f32, side: f32| {
            let at = self.hinge + line * along + line.perp() * self.bend(along);
            Vec3::new(side, at.y, at.x)
        };
        let up = Vec3::new(0.0, line.perp().y, line.perp().x);
        let mut teeth = Vec::new();
        for (jaw, longer) in self.lengths().iter().enumerate() {
            let is_lower = jaw == 1;
            // A lip of its own width holds the teeth of each jaw.
            let lip = if is_lower {
                -self.round()
            } else {
                self.round()
            } * up;
            let wide_at = |along: f32, lip: Vec3, inset: f32| {
                if skin(place(along, 0.0) + lip) > -inset {
                    return None;
                }
                let [mut low, mut high] = [0.0, 0.5];
                for _ in 0..16 {
                    let middle = 0.5 * (low + high);
                    if skin(place(along, middle) + lip) < -inset {
                        low = middle;
                    } else {
                        high = middle;
                    }
                }
                Some(low)
            };
            // The gum, from the corner around to the middle in front.
            let mut gum: Vec<Vec3> = Vec::new();
            let mut gum_away: Vec<f32> = Vec::new();
            let front = self.corner - self.hinge.x + BEHIND;
            let start = front - self.cheeks;
            // How far apart the first teeth in front of the cheeks are.
            let mut apart = None;
            for i in 0..=GUM_STEPS {
                let along = start + (1.0 - self.hinge.x - start) * i as f32 / GUM_STEPS as f32;
                let wide = |lip: Vec3, inset: f32| wide_at(along, lip, inset);
                // Where the upper lip is pinched, the lower teeth stand outside instead.
                let [upper, lower] = [LIP, -LIP].map(|off| wide(off * up, 0.0).unwrap_or(0.0));
                let pinch = ((lower - upper) / PINCH).clamp(0.0, 1.0);
                let mut bite = OVERBITE[jaw];
                if !is_lower {
                    // Without a gap between the lips they hang in front of the lower one.
                    bite -= (bite - FLUSH) * (1.0 - self.full.min(1.0));
                }
                let bite = bite + pinch * (PINCHED[jaw] - bite);
                let inset = INSET + self.overbite.max(pinch) * (bite - INSET);
                // Those outside stand on the slope of the lip, however thin that is.
                let deeper = pinch * (LIP / self.round() - 1.0).max(0.0);
                let Some(mut side) = wide(lip * (1.0 + deeper), inset) else {
                    break;
                };
                if along < front {
                    // Teeth behind the corner stay clear of the cheeks.
                    let apart =
                        *apart.get_or_insert_with(|| wide_at(front, lip, inset).unwrap_or(0.0));
                    side = side.min(apart + SPREAD * (front - along));
                }
                // Between cheeks the palate is higher than the lips and the floor lower. The
                // teeth reach from there to where they meet.
                let deep = if self.cheeks > 0.0 {
                    (-skin(place(along, side)) - THICK).max(0.0)
                } else {
                    0.0
                };
                gum.push(place(along, side));
                gum_away.push(level(RISE * deep, HOLLOW));
            }
            if let Some(front) = gum.last().copied() {
                gum.push(front * Vec3::new(0.0, 1.0, 1.0));
                gum_away.push(gum_away[gum_away.len() - 1]);
            }
            let length: f32 = gum.windows(2).map(|ends| ends[0].distance(ends[1])).sum();
            if count == 0 || length < 1e-3 {
                return Vec::new();
            }
            let step = length / count as f32;
            let at = |mut far: f32| {
                for (i, ends) in gum.windows(2).enumerate() {
                    let long = ends[0].distance(ends[1]);
                    if far <= long && long > 0.0 {
                        let t = far / long;
                        let away = gum_away[i] + (gum_away[i + 1] - gum_away[i]) * t;
                        return (ends[0].lerp(ends[1], t), away);
                    }
                    far -= long;
                }
                (gum[gum.len() - 1], gum_away[gum_away.len() - 1])
            };
            // The teeth of one jaw go between those of the other.
            let shift = if is_lower { 0.95 } else { 0.5 };
            let fang = if is_lower { 0.8 } else { 0.72 };
            for (i, longer) in longer.iter().enumerate().take(count) {
                let odd = [0, 1, 2, 3].map(|kind| self.uneven * chance([jaw, i, kind]));
                let far = (i as f32 + shift + UNEVEN[0] * odd[0]) / count as f32;
                let far = far.clamp(0.0, 1.0);
                let (root, away) = at(far * length);
                let along = at(far * length + 0.3 * step).0 - at(far * length - 0.3 * step).0;
                let along = along.normalize_or(Vec3::Z);
                let out = up.cross(along).normalize_or(Vec3::X);
                let longer = longer * (1.0 + UNEVEN[1] * odd[1]);
                let near = ((far - fang) * (count as f32).min(8.0)).powi(2);
                let mut long = self.long
                    * longer
                    * (0.55 + 0.45 * far)
                    * (1.0 + 2.5 * self.fangs * (-near).exp());
                let wide = (0.46 * step).min(0.32 * self.thick * long)
                    * (1.0 + 0.5 * self.fangs * (-near).exp());
                let wide = wide.min(THICKEST);
                let lean = (self.lean + UNEVEN[2] * odd[2]).tan() * out;
                let lean = lean + (UNEVEN[2] * odd[3]).tan() * along;
                let ahead = if is_lower { up } else { -up };
                let mut way = (ahead + lean).normalize();
                let leans = |to: f32, most: usize| {
                    let from = ahead + lean;
                    (0..most).map(move |i| (from + to * i as f32 * out).normalize())
                };
                // One that stands outside leans out past the other lip.
                let is_out = |way: &Vec3, from: f32| {
                    let mut parts = [from, 0.5, 1.0].into_iter();
                    parts.all(|part| skin(root + *way * (part * long)) > 0.4 * wide)
                };
                let is_outside = skin(root + LIP * ahead) > OUTSIDE;
                // As close to the lips as it can.
                let mut outside = [0.3, 0.5].into_iter().filter(|_| is_outside);
                let free = |from: f32| leans(0.06, 12).find(|way| is_out(way, from));
                if let Some(free) = outside.find_map(free) {
                    way = free;
                } else {
                    // It is behind that lip, and must not come out through the jaw further on.
                    let is_in = |way: Vec3, part: f32| {
                        part * long < LIP || skin(root + way * (part * long)) < -HIDDEN
                    };
                    let parts = (1..=16).map(|i| i as f32 / 16.0);
                    let mut ways = leans(-0.06, 8);
                    if let Some(free) = ways.find(|way| parts.clone().all(|p| is_in(*way, p))) {
                        way = free;
                    } else {
                        let fits = parts.take_while(|part| is_in(way, *part)).last();
                        long *= fits.unwrap_or(1.0 / 16.0);
                    }
                }
                // The end is as round as it is wide.
                let end = (BLUNT * self.blunt * wide).min(0.6 * long);
                let front = ((far - 0.2) / 0.5).clamp(0.0, 1.0);
                let flat = self.flat * (0.25 + 0.75 * front * front * (3.0 - 2.0 * front));
                teeth.push(Tooth {
                    root: root - way * (0.35 * long.min(0.05) + away),
                    tip: root + way * (long - end),
                    back: self.throatward(),
                    radius: wide,
                    thin: out.reject_from_normalized(way).normalize_or(Vec3::X),
                    flat: 1.0 / (1.0 - FLATTEST * flat),
                    blunt: self.blunt,
                    is_lower,
                    index: i,
                });
            }
        }
        teeth
    }
}

/// A tooth in a shut mouth, relative to the length of the head.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tooth {
    pub root: Vec3,
    pub tip: Vec3,
    pub radius: f32,
    /// The way to the throat.
    pub back: Vec3,
    /// The way from its back to its front, and how many times narrower it is that way.
    pub thin: Vec3,
    pub flat: f32,
    /// See [`Mouth::blunt`].
    pub blunt: f32,
    pub is_lower: bool,
    /// Which one it is in its jaw, from the corner.
    pub index: usize,
}

impl Tooth {
    /// Distance to it, and to the same tooth on the other side.
    pub(crate) fn distance(&self, q: Vec3) -> f32 {
        self.away(Vec3::new(q.x.abs(), q.y, q.z)) * TOOTH_STEP
    }

    /// About how far it is from its surface.
    fn away(&self, q: Vec3) -> f32 {
        let long = self.tip - self.root;
        let t = ((q - self.root).dot(long) / long.length_squared()).clamp(0.0, 1.0);
        let (on, wide) = self.at(t);
        // As if it were round.
        let off = q - on;
        let across = off.dot(self.thin);
        let off = off + self.thin * (across * (self.flat - 1.0));
        let round = off.length();
        if round < 1e-9 {
            return -wide;
        }
        // What is blunt has corners too, but soft ones.
        let axis = long.normalize();
        let corners = Vec3::new(off.dot(axis), off.dot(self.thin), 0.0);
        let side = off.dot(axis.cross(self.thin));
        let corners = corners.with_z(side);
        let square = (corners * corners).length().sqrt();
        let far = round + (square - round) * self.blunt;
        // It changes faster the way that it is thin.
        let steep = (off + self.thin * (across * self.flat * (self.flat - 1.0))).length();
        (far - wide) * (round / steep).min(1.0)
    }

    /// Where its surface is from a place inside of it.
    pub fn surface(&self, from: Vec3, way: Vec3) -> Vec3 {
        let [mut low, mut high] = [0.0, 2.0 * self.radius];
        for _ in 0..20 {
            let middle = 0.5 * (low + high);
            if self.away(from + way * middle) < 0.0 {
                low = middle;
            } else {
                high = middle;
            }
        }
        from + way * low
    }

    /// The middle of it at a part of the way from the root to the tip, and its radius there.
    pub fn at(&self, t: f32) -> (Vec3, f32) {
        let long = self.tip - self.root;
        // It curves back toward the throat.
        let hook = HOOK * (1.0 - self.blunt);
        let on = self.root + long * t + self.back * (hook * long.length() * t * t);
        // The root is narrower, to stay inside the gum.
        let wide =
            (1.0 - (0.94 - (0.94 - (1.0 - BLUNT)) * self.blunt) * t) * (0.4 + 3.0 * t).min(1.0);
        (on, self.radius * wide)
    }
}

/// How far from the corner lips can move without each other, relative to how long they are.
pub(crate) const PARTED: f32 = 0.4;
const DRAPE_STEPS: usize = 16;

/// How far below the line of a shut mouth the skin of a cheek is that is this far below it in
/// a mouth that is `open`. It stretches evenly out of the skin above and below.
fn draped(below: f32, open: f32) -> f32 {
    let over = DRAPE * open;
    let wide = open + 2.0 * over;
    if below <= -over || open == 0.0 {
        return below;
    }
    if below >= open + over {
        return below - open;
    }
    let t = (below + over) / wide;
    // A cubic that goes on at both ends the way the skin beyond does.
    let rise = 2.0 * over;
    let bend = 3.0 * rise - 3.0 * wide;
    -over + t * (wide + t * (bend + t * (2.0 * wide - 2.0 * rise)))
}

/// A number from -1 to 1 that is always the same for the same three.
fn chance(from: [usize; 3]) -> f32 {
    let [a, b, c] = from.map(|n| n as u32 + 1);
    let mut mixed = a.wrapping_mul(0x9e37_79b1) ^ b.wrapping_mul(0x85eb_ca77);
    mixed ^= c.wrapping_mul(0xc2b2_ae3d);
    mixed = (mixed ^ (mixed >> 15)).wrapping_mul(0x2c1b_3c6d);
    mixed = (mixed ^ (mixed >> 12)).wrapping_mul(0x297a_2d39);
    (mixed ^ (mixed >> 15)) as f32 / u32::MAX as f32 * 2.0 - 1.0
}

/// A number above zero that comes closer and closer to `most`.
fn level(x: f32, most: f32) -> f32 {
    most * (1.0 - (-x / most).exp())
}

/// The larger of two numbers, with a round edge where they are about the same.
fn round_max(a: f32, b: f32, round: f32) -> f32 {
    let near = (round - (a - b).abs()).max(0.0);
    a.max(b) + near * near / (4.0 * round)
}
