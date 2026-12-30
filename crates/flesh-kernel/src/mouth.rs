use std::f32::consts::TAU;

use glam::{Vec2, Vec3};

use crate::{
    Stuff,
    head::{cell, weights},
};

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
/// How far a jaw is open once the tongue lies flat, how far below the roof of the lower gums it
/// is then, and how deep a groove goes down its middle, for how thick it is, and how wide.
const LIES: f32 = 0.3;
const SUNK: f32 = 0.004;
const GROOVE: f32 = 0.25;
const GROOVE_WIDE: f32 = 0.02;
/// How far under the skin the middle of the gums is, half their width there, and how round they
/// are.
const GUM_DEEP: f32 = 0.042;
const GUM_WIDE: f32 = 0.013;
const GUM_ROUND: f32 = 0.008;
/// The most that half the width of an arch of gums is, relative to how long that is.
const GUM_WIDEST: f32 = 0.52;
/// As far from the hinge as a snout can reach.
const FURTHEST: f32 = 2.5;
/// As far forward as the corner of a mouth goes when a snout is pulled out.
const FORWARD: f32 = 0.8;
/// How far around the arch it is checked against the snout. In front it may be blunter.
const NARROWS_TO: f32 = 1.0;
/// How much of their width gums keep at least where a snout is pinched above or below the lips.
const LEAST_PINCHED: f32 = 0.6;
/// How far under the skin the sides of teeth in gums stay, and how slim they get for that.
const COVERED: f32 = 0.002;
const SLIMMEST: f32 = 0.25;
/// How much higher than the gums the palate behind them starts. It takes gums this far back
/// for all of it.
const PALATE: f32 = 0.02;
const GUM_SOON: f32 = 0.01;
/// How far under the skin lips in front of gums start to close, and over how far they do.
const SEAL: [f32; 2] = [0.006, 0.012];
/// How far apart the ridges on the roof are, half of how high they get, and how much further back
/// they are at the sides, for the square of how far those are from the middle. They start this
/// far under the skin, and are at their highest that much further in.
const RIDGE_APART: f32 = 0.04;
const RIDGE: f32 = 0.0035;
const RIDGE_BOW: f32 = 3.0;
const RIDGE_FROM: f32 = 0.03;
const RIDGE_FADE: f32 = 0.03;
/// How far the cheeks draw back between the jaws, relative to how far those are apart.
const CHEEK: f32 = 0.9;
/// How far back a gullet goes at most, for how far the corners are from the hinge, how much of
/// the flesh around it is hollow, how flat it is, and how much skin is left around it.
const GULLET: f32 = 1.0;
const GULLET_WIDE: f32 = 0.75;
const GULLET_FLAT: f32 = 0.65;
const GULLET_SKIN: f32 = 0.03;
/// How deep skin that is stretched from jaw to jaw sinks in, how far behind the corner it does,
/// between jaws how far apart, and how high its folds are and how far apart.
const FOLD: f32 = 0.036;
const FOLD_LONG: f32 = 0.17;
const FOLD_OPEN: f32 = 0.05;
const FOLD_RIPPLE: f32 = 0.0055;
const FOLD_APART: f32 = 0.036;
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
/// How far the lips of a flat face stick out at most, and from where on they are like a snout's.
/// See [`Mouth::stick_out`].
const FLAT: [f32; 2] = [0.8, 1.2];
/// The least gums and cheeks of a flat face with teeth.
const FLAT_GUMS: f32 = 0.02;
const FLAT_CHEEKS: f32 = 0.2;
/// The cheeks end at least this far in front of the hinge.
const LEAST_CHEEK: f32 = 0.05;
/// How steep the line of the mouth on a snout is at most, up and down, in radians.
const SNOUT: [f32; 2] = [-0.4, 0.6];
/// Past that, teeth turn to follow it all the way in so many radians.
const SNOUT_TURNS: f32 = 0.5;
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
/// A jaw can always open this far.
const LEAST_STOP: f32 = 0.02;
/// How long a lower tooth is, next to what is usual there, from where it starts to cross the
/// upper lip to where it does so in full.
const CROSSING: [f32; 2] = [0.65, 0.85];
const GUM_STEPS: usize = 48;
/// The flesh around the root of a tooth: how much wider than the tooth, how far along it, and
/// how softly that comes out of the lip.
const SOCKET: f32 = 1.4;
const SOCKET_HIGH: f32 = 0.16;
pub(crate) const SOCKET_ROUND: f32 = 0.012;
/// How much room flesh leaves around a tooth of the other jaw that runs through it, also for
/// scales, from how far along that tooth on, and how round the rim is.
const ROOM: f32 = 0.0045;
const ROOM_FROM: f32 = 0.35;
const ROOM_ROUND: f32 = 0.009;

/// How far a tooth curves back, relative to how long it is.
const HOOK: f32 = 0.1;
/// Keeps the distance to a curved cone from changing faster than one goes.
const TOOTH_STEP: f32 = 0.7;
/// The flesh around a tooth goes along with its jaw this far from it, and fades over as much.
const WITH_TOOTH: f32 = 0.004;
/// Jaws have to be this far open for that, or the other lip would go along as well.
const LIPS_PART: f32 = 0.1;
/// The mouth ends this far in front of the skin. What melts into the head bulges out a little.
/// Between open jaws no place counts as further from the skin than half of this, so clay
/// that is thicker than that would hang between them in strings.
const AHEAD: f32 = 0.09;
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
    /// How far it opens at most, in radians.
    pub stop: f32,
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
    /// How far the lower teeth stand outside the upper lip, between the upper ones, from 0
    /// for not at all to 1.
    pub cross: f32,
    /// How far flesh rises around the roots of the teeth, and makes way for teeth of the other
    /// jaw that run into it, from 0 for not at all to 1.
    pub sockets: f32,
    /// How much longer the fangs are than the rest, from 0 for not at all to 1.
    pub fangs: f32,
    /// How far they lean out of the mouth, in radians. Below zero they lean in.
    pub lean: f32,
    /// How much each differs from the next in place, length and lean, from 0 to 1.
    pub uneven: f32,
    /// How thick the tongue on the floor of the mouth is, from 0 for none to 1.
    pub tongue: f32,
    /// How much the roof of the mouth has ridges across, from 0 to 1.
    pub ridges: f32,
    /// How far from where the lips meet the gums are that the teeth stand in, behind the lips.
    /// At 0 the teeth stand in the lips. As long as the teeth, they meet edge to edge.
    pub gums: f32,
    /// The arch that the gums stand in inside of cheeks: half its width, and where along the
    /// line it has its front and its back. All 0 for gums that follow the skin. It is worked
    /// out for a head that is in place.
    pub arch: [f32; 3],
    /// How far the mouth goes on behind its corners, inside of the cheeks, with teeth there.
    pub cheeks: f32,
    /// How far a dark gullet goes back from the mouth, from 0 for none to 1.
    pub gullet: f32,
    /// How wide that is. It is worked out for a head that is in place, like the arch.
    pub gullet_wide: f32,
    /// How far from the hinge it begins, found with it.
    pub gullet_front: f32,
    /// How much the skin behind the corners sinks in and folds when it is stretched from jaw to
    /// jaw, from 0 to 1.
    pub folds: f32,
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
            stop: Self::WIDEST,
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
            cross: 0.0,
            sockets: 0.0,
            fangs: 0.5,
            lean: 0.0,
            uneven: 0.0,
            tongue: 0.0,
            ridges: 0.0,
            gums: 0.0,
            arch: [0.0; 3],
            gullet: 0.0,
            gullet_wide: 0.0,
            gullet_front: 0.0,
            folds: 0.0,
            cheeks: 0.0,
            throat: THROAT,
            round_corners: ROUND,
            full: 1.0,
            color: Self::GUM,
            ivory: Self::IVORY,
        }
    }
}

/// How far something is true, if it is at first and then not.
fn furthest([mut low, mut high]: [f32; 2], is_so: impl Fn(f32) -> bool) -> f32 {
    for _ in 0..16 {
        let middle = 0.5 * (low + high);
        if is_so(middle) {
            low = middle;
        } else {
            high = middle;
        }
    }
    low
}

impl Mouth {
    /// The color inside of a mouth that does not say so.
    pub const GUM: Vec3 = Stuff::Mouth.standard();
    /// The color of teeth that do not say so.
    pub const IVORY: Vec3 = Stuff::Tooth.standard();
    /// The furthest that a jaw opens.
    pub const WIDEST: f32 = 1.1;
    /// With its corners this far ahead there is no mouth left.
    pub const NONE: f32 = 0.95;
    /// The furthest that the line of the mouth goes down or up. That is a little past straight
    /// down, for a mouth on the underside of a head, or on the flat face of one that stands
    /// upright.
    pub const STEEPEST: f32 = 1.9;
    pub const HIGHEST_GUMS: f32 = 0.1;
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
            arch: self.arch,
            gullet: self.gullet.clamp(0.0, 1.0),
            gullet_wide: self.gullet_wide,
            gullet_front: self.gullet_front,
            folds: self.folds.clamp(0.0, 1.0),
            ridges: self.ridges.clamp(0.0, 1.0),
            gums: self.gums.clamp(0.0, Self::HIGHEST_GUMS),
            cheeks: self.cheeks.clamp(0.0, corner - hinge - LEAST_CHEEK),
            stop: self.stop.clamp(LEAST_STOP, Self::WIDEST),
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
            cross: self.cross.clamp(0.0, 1.0),
            sockets: self.sockets.clamp(0.0, 1.0),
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
        let over = self.line - self.line.clamp(up, down);
        let (rise, back) = (self.line * smooth(over.abs() / SNOUT_TURNS)).sin_cos();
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
        let stop = self.stop.clamp(LEAST_STOP, Self::WIDEST);
        stop.min(GAPE * self.throat.clamp(0.5, THROAT))
    }

    /// The most that its cheeks can cover, with its corner and hinge where they are.
    pub fn most_cheeks(&self) -> f32 {
        let hinge = self.hinge.x.clamp(-0.2, 0.6);
        self.corner - hinge - LEAST_CHEEK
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
            self.cross,
            self.sockets,
            self.line,
            self.corner,
            self.open,
            self.stop,
            self.smile,
            self.long,
            self.fangs,
            self.lean,
            self.uneven,
            self.tongue,
            self.ridges,
            self.gullet,
            self.folds,
            self.gums,
            self.cheeks,
            self.throat,
            self.round_corners,
        ];
        let lists = self.lips.iter().chain(self.longer.iter().flatten());
        numbers.iter().chain(lists).all(|number| number.is_finite())
    }

    /// How much faster distances change than in the same head with its mouth shut.
    pub(crate) fn stretch(&self) -> f32 {
        let folds = 0.45 * self.folds * (self.open / 0.3).min(1.0);
        1.0 + self.open / NECK + 0.3 * self.open + folds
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
        let corner = self.corner - self.hinge.x;
        let front = furthest([corner, FURTHEST], |along| skin(place(along, 0.0)) < 0.0);
        let places = (0..=PLACES).map(|i| {
            // Closer together in front, where they go around.
            let t = (0.5 * std::f32::consts::PI * i as f32 / PLACES as f32).sin();
            let along = corner + (front - corner) * t;
            place(
                along,
                furthest([0.0, 1.0], |side| skin(place(along, side)) < 0.0),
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

    /// The same with its lips where `target` says, at each distance from the hinge.
    fn with_lips(mut self, target: impl Fn(f32) -> f32) -> Self {
        self.bends = Self::MOST_BENDS;
        self.lips = [0.0; Self::MOST_BENDS];
        let from = self.corner - self.hinge.x;
        // The lips are a smooth curve near their numbers, so it takes a few rounds.
        for _ in 0..6 {
            let last = self;
            for (i, lip) in self.lips.iter_mut().enumerate() {
                let part = i as f32 / (Self::MOST_BENDS - 1) as f32;
                let along = from + (1.0 - last.corner) * part;
                *lip += target(along) - last.bend(along);
            }
        }
        self.limited()
    }

    /// The same mouth cut further back or less far, to this corner. The lips in front of it
    /// stay where they are.
    pub fn with_corner(self, corner: f32) -> Self {
        let to = Self { corner, ..self }.limited();
        // A plain smile goes along with its corner. Written into the lips, it would leave a bit
        // of itself there each time.
        if self.bends < 4 {
            return to;
        }
        to.with_lips(|along| self.bend(along))
    }

    /// How far it is from the corner to the front, in a shut head whose skin is `skin` away
    /// from a point.
    pub(crate) fn length(&self, skin: impl Fn(Vec3) -> f32) -> f32 {
        const STEP: f32 = 0.01;
        let line = Vec2::from_angle(-self.line);
        let is_in = |along: f32| {
            let at = self.hinge + line * along + line.perp() * self.bend(along);
            skin(Vec3::new(0.0, at.y, at.x)) <= 0.0
        };
        let corner = self.corner - self.hinge.x;
        let mut front = 1.0 - self.hinge.x;
        while front < FURTHEST && is_in(front + STEP) {
            front += STEP;
        }
        while front > corner + STEP && !is_in(front) {
            front -= STEP;
        }
        front - corner
    }

    /// The same mouth after the skin of its shut head changed its shape. `skin` is how far a
    /// point is from the old skin, and `to` is where a point of the old skin is now. The lips
    /// stay where they were on the skin.
    pub(crate) fn followed(&self, skin: impl Fn(Vec3) -> f32, to: impl Fn(Vec3) -> Vec3) -> Self {
        const PLACES: usize = 48;
        if self.corner >= Self::NONE {
            return *self;
        }
        let ahead = Vec2::from_angle(-self.line);
        let on_skin = |along: f32| {
            let at = self.hinge + ahead * along + ahead.perp() * self.bend(along);
            let place = |side: f32| Vec3::new(side, at.y, at.x);
            let [mut low, mut high] = [0.0, 0.6];
            if skin(place(low)) > 0.0 {
                return None;
            }
            for _ in 0..16 {
                let middle = 0.5 * (low + high);
                if skin(place(middle)) < 0.0 {
                    low = middle;
                } else {
                    high = middle;
                }
            }
            Some(place(low))
        };
        let corner = self.corner - self.hinge.x;
        // On a flat face the lips go almost straight across at the front, so most of them are in
        // the last bit of the way there.
        let is_inside = |along: f32| {
            let at = self.hinge + ahead * along + ahead.perp() * self.bend(along);
            skin(Vec3::new(0.0, at.y, at.x)) < 0.0
        };
        let mut front = corner + self.length(&skin);
        let mut step = 0.1;
        while step > 1e-4 {
            if is_inside(front + step) {
                front += step;
            }
            step *= 0.5;
        }
        let places = (0..=PLACES).map(|i| {
            let left = 1.0 - i as f32 / PLACES as f32;
            front - (front - corner) * left * left
        });
        let was: Vec<Vec3> = places.filter_map(on_skin).collect();
        let now: Vec<Vec3> = was.iter().map(|q| to(*q)).collect();
        let moved = was.iter().zip(&now).map(|(a, b)| a.distance(*b));
        if now.len() < 4 || moved.fold(0.0, f32::max) < 1e-3 {
            return *self;
        }
        let mut followed = *self;
        // The front stays on the line as it was.
        let front = [was[was.len() - 1], now[now.len() - 1]].map(|q| self.on_line(q));
        followed.line -= front[1].to_angle() - front[0].to_angle();
        let mut lips: Vec<Vec2> = now.iter().map(|q| followed.on_line(*q)).collect();
        // A snout that gets long gets a wider mouth, because there is little room for the lips
        // to bend past the head's own length.
        followed.corner = (lips[0].x + self.hinge.x).min(self.corner.max(FORWARD));
        followed = followed.limited();
        // Cheeks that were pulled ahead of the front would bend the lips there twice.
        let front = lips[lips.len() - 1];
        lips.retain(|at| at.x <= front.x);
        if lips.len() < 2 {
            return *self;
        }
        lips.sort_by(|a, b| a.x.total_cmp(&b.x));
        let last = lips[lips.len() - 1].y;
        // Past the head's own length the lips cannot bend.
        let is_past = lips[0].x > 1.0 - self.hinge.x;
        let target = |along: f32| {
            if is_past {
                return last;
            }
            let next = lips
                .partition_point(|at| at.x < along)
                .clamp(1, lips.len() - 1);
            let [a, b] = [lips[next - 1], lips[next]];
            let t = (along - a.x) / (b.x - a.x).max(1e-6);
            a.y + (b.y - a.y) * t.clamp(0.0, 1.0)
        };
        followed.with_lips(target)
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
        let skin = skin + self.sunk(lips);
        let upper = self.on_line(lips[0]);
        let lower = Vec2::from_angle(self.open).rotate(self.on_line(lips[1]));
        let above = upper.y - self.bend(upper.x) + self.ridge(lips[0].x, upper.x, -skin);
        let below = self.bend(lower.x) - lower.y;
        let deep = (-skin - THICK).max(0.0);
        let rise = level(RISE * deep, HOLLOW);
        // A tongue lies along the middle of the floor, with a furrow around it.
        let tongue = self.tongue * level(SWELL * (deep - FURROW).max(0.0), TONGUE);
        let floor = rise + self.tongue * (level(RISE * FURROW, HOLLOW).min(rise) - rise) - tongue;
        let steep = self.steepness();
        let gap = (above / steep - rise).max(below / steep - floor);
        // With gums behind them, shut lips are sealed a little way in, or teeth shine through.
        let seal = self.has_gums() * ((-skin - SEAL[0]) / SEAL[1]).clamp(0.0, 1.0);
        let gap = gap - LINE * self.round() / LIP * (1.0 - seal);
        let gums = [(lips[0].x, upper.x), (lips[1].x, lower.x)];
        let gums = gums.map(|(side, along)| self.gum_depth(side, along, -skin));
        let gap = self.with_gums(gap, lips[1].x, [above / steep, below / steep], -skin, gums);
        // The cheeks draw back between the jaws, and inside it goes on to the throat.
        let between = round_max(above, below, self.round_corners).min(0.0);
        let drawn = self.drawn();
        let corner = self.corner - self.hinge.x - upper.x.max(lower.x) + drawn * between;
        let inward = INWARD * (self.cheeks / SHALLOW).min(1.0);
        let inside = level(inward * deep, self.cheeks.max(1e-6));
        let slower = (1.0 + drawn) / (1.0 + drawn + inward);
        let corner = (corner - 2.0 * rise - inside) / (1.0 + drawn) * slower;
        let hollow = round_max(gap, corner, 0.3 * self.round_corners * slower).max(skin - AHEAD);
        if self.gullet_wide <= 0.0 {
            return hollow;
        }
        let (away, _) = self.along_gullet(lips[0].x, upper);
        let gullet = (away - self.gullet_wide).max(skin + GULLET_SKIN);
        let both = -round_max(-hollow, -gullet, 0.5 * self.gullet_wide);
        // Where they run into each other it gets wider, but never through a thin cheek.
        hollow.min(both.max(skin + GULLET_SKIN))
    }

    /// Where the gullet begins, between the jaws, and where it ends, along the line of
    /// the mouth from the hinge and up from it.
    pub fn gullet_ends(&self) -> [Vec2; 2] {
        let corner = self.corner - self.hinge.x;
        let front = Vec2::from_angle(-0.6 * self.open) * self.gullet_front;
        [
            front,
            Vec2::X * (1.0 - GULLET * self.gullet) * corner.min(self.gullet_front),
        ]
    }

    /// How far a place is from the middle of the gullet, and how far along that it is, from 0 at
    /// the mouth to 1.
    fn along_gullet(&self, side: f32, at: Vec2) -> (f32, f32) {
        let [front, back] = self.gullet_ends();
        let way = back - front;
        let along = (at - front).dot(way) / way.length_squared().max(1e-8);
        let off = at - front - way * along.clamp(0.0, 1.0);
        (off.extend(GULLET_FLAT * side).length(), along)
    }

    /// How dark it is inside of the mouth, from 0 to 1 far down the gullet.
    pub(crate) fn gloom(&self, q: Vec3) -> f32 {
        if self.gullet_wide <= 0.0 {
            return 0.0;
        }
        let (away, along) = self.along_gullet(q.x, self.on_line(q));
        let near = 1.0 - smooth((away / self.gullet_wide - 1.0) / 1.5);
        near * smooth((along + 0.1) / 0.6)
    }

    /// Finds how wide a gullet has room for, and where it begins, in a shut head whose skin is
    /// `skin` away from a point.
    pub(crate) fn hollowed(self, skin: impl Fn(Vec3) -> f32) -> Self {
        if self.gullet <= 0.0 {
            return self;
        }
        let deep = |at: Vec2| {
            let at = self.hinge + Vec2::from_angle(-self.line).rotate(at);
            -skin(Vec3::new(0.0, at.y, at.x))
        };
        let corner = self.corner - self.hinge.x;
        let shut = Self {
            open: 0.0,
            gullet_front: corner,
            ..self
        };
        let room = shut.gullet_ends().map(|at| deep(at) - GULLET_SKIN);
        let mut wide = GULLET_WIDE * room[0].max(room[1]).max(0.0);
        if self.arch[0] > 0.0 {
            // It goes down between the gums.
            wide = wide.min(GULLET_FLAT * (self.arch[0] - 2.0 * GUM_WIDE).max(0.0));
        }
        // Its round end stays behind the lips, and behind the teeth in gums.
        let behind = GULLET_SKIN + self.has_gums() * (GUM_DEEP + GUM_WIDE);
        let on_line = |along| deep(Vec2::new(along, self.bend(along)));
        let front = furthest([0.0, FURTHEST], |along| on_line(along) > 0.0);
        Self {
            gullet_wide: wide,
            gullet_front: corner.min(front - behind - wide).max(0.0),
            ..self
        }
    }

    /// How far from the hinge the edge of the skin is halfway between the jaws.
    pub fn fold_edge(&self) -> f32 {
        let (side, along) = (0.5 * self.open).sin_cos();
        (self.corner - self.hinge.x) / (along + self.drawn() * side)
    }

    /// How far the skin sinks in at a place because it is stretched from jaw to jaw.
    pub(crate) fn sunk(&self, lips: [Vec3; 2]) -> f32 {
        if self.folds <= 0.0 || self.open <= 0.0 {
            return 0.0;
        }
        let upper = self.on_line(lips[0]);
        let lower = Vec2::from_angle(self.open).rotate(self.on_line(lips[1]));
        let above = upper.y - self.bend(upper.x);
        let below = self.bend(lower.x) - lower.y;
        let between = smooth(-above / FOLD_OPEN) * smooth(-below / FOLD_OPEN);
        // Folds run around the hinge from jaw to jaw.
        let behind = self.fold_edge() - upper.length();
        let near = 1.0 - smooth(behind.abs() / FOLD_LONG);
        let ripple = FOLD_RIPPLE * (TAU * behind / FOLD_APART).cos();
        self.folds * between * near * (FOLD + ripple)
    }

    /// How far a ridge on the roof hangs down, `deep` under the skin.
    fn ridge(&self, side: f32, along: f32, deep: f32) -> f32 {
        let inside = ((deep - RIDGE_FROM) / RIDGE_FADE).clamp(0.0, 1.0);
        let turn = TAU * (along + RIDGE_BOW * side * side) / RIDGE_APART;
        self.ridges * inside * RIDGE * (1.0 + turn.cos())
    }

    /// How much there is of what comes with gums, from 0 to 1.
    fn has_gums(&self) -> f32 {
        (self.gums / GUM_SOON).min(1.0)
    }

    /// How far the lips stick out in front of the corners, relative to how far those are from
    /// the middle, in a shut head whose skin is `skin` away from a point.
    fn stick_out(&self, skin: impl Fn(Vec3) -> f32) -> f32 {
        let line = Vec2::from_angle(-self.line);
        let is_in = |along: f32, side: f32| {
            let at = self.hinge + line * along + line.perp() * self.bend(along);
            skin(Vec3::new(side, at.y, at.x)) < 0.0
        };
        let corner = self.corner - self.hinge.x;
        let front = furthest([corner, FURTHEST], |along| is_in(along, 0.0)) - corner;
        front / furthest([0.0, 0.5], |side| is_in(corner, side)).max(1e-3)
    }

    /// Finds the arch for gums inside of cheeks, in a shut head whose skin is `skin` away from
    /// a point.
    pub(crate) fn arched(self, skin: impl Fn(Vec3) -> f32) -> Self {
        // Along the lips of a flat face, teeth would stand in a V. There they always have gums.
        let flat = if self.teeth > 0 {
            ((FLAT[1] - self.stick_out(&skin)) / (FLAT[1] - FLAT[0])).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let mut arched = Self {
            arch: [0.0; 3],
            gums: self.gums.max(FLAT_GUMS * flat),
            cheeks: self.cheeks.max(self.most_cheeks().min(FLAT_CHEEKS) * flat),
            ..self
        };
        arched.arch = arched.arch(skin);
        arched
    }

    /// See [`arched`](Self::arched).
    fn arch(&self, skin: impl Fn(Vec3) -> f32) -> [f32; 3] {
        if self.gums <= 0.0 || self.cheeks <= 0.0 {
            return [0.0; 3];
        }
        let line = Vec2::from_angle(-self.line);
        let deep_at = |along: f32, off: f32, side: f32| {
            let at = self.hinge + line * along + line.perp() * (self.bend(along) + off);
            skin(Vec3::new(side, at.y, at.x)) < -GUM_DEEP
        };
        let is_deep = |along: f32, side: f32| deep_at(along, 0.0, side);
        let corner = self.corner - self.hinge.x;
        let back = corner - self.cheeks;
        let front = furthest([back, FURTHEST], |along| is_deep(along, 0.0));
        let at = corner.min(0.5 * (front + back));
        let wide = furthest([0.0, 0.5], |side| is_deep(at, side));
        let mut wide = wide.min(GUM_WIDEST * (front - back));
        let mut pinched = wide;
        // It stays inside of a snout that is much narrower than the cheeks behind it, and that
        // may be pinched above or below the lips, as far as the teeth reach.
        for i in 1..=8 {
            let turn = i as f32 / 8.0 * NARROWS_TO;
            let along = back + (front - back) * turn.sin();
            if along > at {
                let side = |off: f32| {
                    let side = furthest([0.0, 0.5], |side| deep_at(along, off, side));
                    side / turn.cos()
                };
                wide = wide.min(side(0.0));
                let reach = 0.6 * self.long;
                pinched = pinched.min(side(-reach)).min(side(reach));
            }
        }
        let wide = wide.min(pinched.max(LEAST_PINCHED * wide));
        if front > back + GUM_DEEP && wide > GUM_WIDE {
            [wide, front, back]
        } else {
            [0.0; 3]
        }
    }

    /// How deep a place is as gums see it, which are at [`GUM_DEEP`]. `deep` is how far under
    /// the skin it is.
    fn gum_depth(&self, side: f32, along: f32, deep: f32) -> f32 {
        let [wide, front, back] = self.arch;
        if wide <= 0.0 {
            return deep;
        }
        // An ellipse in front, and straight on behind that.
        let size = Vec2::new(wide, front - back);
        let at = Vec2::new(side, (along - back).max(0.0)) / size;
        let far = at.length();
        let steep = (at / size).length();
        let per = if steep > 1e-4 { far / steep } else { wide };
        GUM_DEEP - (far - 1.0) * per
    }

    /// Makes room behind the lips for gums and what they hold. `gap` is the distance to the
    /// hollow without them, `lips` how far it is above the upper lip and below the lower one,
    /// `side` how far from the middle, `deep` how far under the skin, and `gums` how far that is for the gums of both jaws.
    fn with_gums(&self, gap: f32, side: f32, lips: [f32; 2], deep: f32, gums: [f32; 2]) -> f32 {
        if self.gums <= 0.0 {
            return gap;
        }
        let share = self.has_gums();
        let roof = self.gums + PALATE * share;
        let behind = (gums[1] - GUM_DEEP - GUM_WIDE - FURROW).max(0.0);
        // It fills a shut mouth. In an open one it lies between the lower teeth, with a groove.
        let lies = (self.open / LIES).min(1.0);
        let high = roof + TONGUE - lies * (TONGUE + SUNK);
        let across = side / GROOVE_WIDE;
        let groove = lies * GROOVE * (-across * across).exp();
        let tongue = self.tongue * level(SWELL * behind, high) * (1.0 - groove);
        let [above, below] = lips;
        let room = (above - roof).max(below - roof + tongue);
        let room = round_max(THICK - deep, room, GUM_ROUND);
        let mut open = -round_max(-gap, -room, GUM_ROUND);
        for (lip, deep) in lips.into_iter().zip(gums) {
            let ridge = (deep - GUM_DEEP).abs() - GUM_WIDE * share;
            let ridge = round_max(ridge, self.gums - lip, GUM_ROUND);
            open = round_max(open, -ridge, GUM_ROUND);
        }
        open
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

    /// Flesh that is `flesh` away with sockets around the `teeth`, before the hollow is taken
    /// out of it, and how far the room for those teeth is.
    pub(crate) fn socketed(&self, flesh: f32, q: Vec3, teeth: &[Tooth]) -> (f32, f32) {
        if self.sockets <= 0.0 {
            return (flesh, f32::INFINITY);
        }
        let on_jaw = self.on_jaw(q);
        let nearest = teeth.iter().fold([f32::INFINITY; 2], |[gum, room], tooth| {
            let q = if tooth.is_lower { on_jaw } else { q };
            let q = Vec3::new(q.x.abs(), q.y, q.z);
            [
                gum.min(tooth.socket(q, self.sockets)),
                room.min(tooth.room(q)),
            ]
        });
        let gum = -round_max(-flesh, -nearest[0], SOCKET_ROUND);
        (gum, nearest[1])
    }

    /// Takes the room for teeth out of flesh.
    pub(crate) fn dented(&self, flesh: f32, room: f32) -> f32 {
        if self.sockets <= 0.0 {
            return flesh;
        }
        round_max(flesh, ROOM * self.sockets - room, ROOM_ROUND)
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

    /// How much of the way a point goes along with the jaw, if skin there goes `share` of it.
    /// What stands up around a tooth goes along with that tooth, however far it reaches.
    pub(crate) fn along_with_teeth(&self, q: Vec3, share: f32, teeth: &[Tooth]) -> f32 {
        if self.sockets <= 0.0 || self.open <= 0.0 {
            return share;
        }
        let on_jaw = self.on_jaw(q);
        let away = teeth.iter().map(|tooth| {
            let q = if tooth.is_lower { on_jaw } else { q };
            let q = Vec3::new(q.x.abs(), q.y, q.z);
            (tooth.socket(q, self.sockets), tooth.is_lower)
        });
        let Some((away, is_lower)) = away.min_by(|a, b| a.0.total_cmp(&b.0)) else {
            return share;
        };
        let with = 1.0 - smooth((away / WITH_TOOTH - 1.0).clamp(0.0, 1.0));
        let with = with * smooth((self.open / LIPS_PART).clamp(0.0, 1.0));
        share + with * (f32::from(u8::from(is_lower)) - share)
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
            let back = if is_lower { -self.gums } else { self.gums } * up;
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
            // A snout that was pulled out across the head is longer than the head's own line.
            let mut end = 1.0 - self.hinge.x;
            if skin(place(end + 0.05, 0.0)) < 0.0 {
                while end < FURTHEST && skin(place(end, 0.0)) < 0.0 {
                    end += 0.02;
                }
            }
            for i in 0..=GUM_STEPS {
                // Short lower teeth stay behind the lip, where they do not run into the others.
                let part = i as f32 / GUM_STEPS as f32 * (count as f32 - 1.0).max(0.0);
                let after = (part as usize + 1).min(longer.len() - 1);
                let here =
                    longer[part as usize] + (longer[after] - longer[part as usize]) * part.fract();
                let cross = self.cross
                    * ((here - CROSSING[0]) / (CROSSING[1] - CROSSING[0])).clamp(0.0, 1.0);
                let along = start + (end - start) * i as f32 / GUM_STEPS as f32;
                let wide = |lip: Vec3, inset: f32| wide_at(along, lip, inset);
                // Where the upper lip is pinched, the lower teeth stand outside instead.
                let [upper, lower] = [LIP, -LIP].map(|off| wide(off * up, 0.0).unwrap_or(0.0));
                // Across a flat face, a bit further out is much further to the side.
                let past = skin(place(along, lower) + LIP * up);
                // Unless none are to hang out.
                let past = past.min(lower - upper);
                let mut pinch = self.overbite * (past / PINCH).clamp(0.0, 1.0);
                if is_lower {
                    pinch = pinch.max(cross);
                }
                let mut bite = OVERBITE[jaw];
                if !is_lower {
                    // Without a gap between the lips they hang in front of the lower one.
                    bite -= (bite - FLUSH) * (1.0 - self.full.min(1.0));
                }
                let bite = bite + pinch * (PINCHED[jaw] - bite);
                let inset = INSET + self.overbite.max(pinch) * (bite - INSET);
                // Those outside stand on the slope of the lip, however thin that is.
                let deeper = pinch * (LIP / self.round() - 1.0).max(0.0);
                // Gums of their own are further in, and hold the teeth back from the lips.
                let inset = inset + self.has_gums() * (GUM_DEEP - inset);
                // Behind the corner they make room for skin that sinks in when it is stretched.
                let behind = smooth((front + 0.02 - along) / 0.08);
                let inset = inset + self.folds * behind * (FOLD + FOLD_RIPPLE);
                let lip = lip * (1.0 + deeper) * (1.0 - self.has_gums()) + back;
                let Some(mut side) = wide(lip, inset) else {
                    break;
                };
                if along < front {
                    // Teeth behind the corner stay clear of the cheeks.
                    let apart =
                        *apart.get_or_insert_with(|| wide_at(front, lip, inset).unwrap_or(0.0));
                    side = side.min(apart + SPREAD * (front - along));
                }
                if is_lower {
                    side += cross * (upper - PINCHED[1] - side).max(0.0);
                }
                // Between cheeks the palate is higher than the lips and the floor lower. The
                // teeth reach from there to where they meet.
                let deep = if self.cheeks > 0.0 {
                    (-skin(place(along, side)) - THICK).max(0.0)
                } else {
                    0.0
                };
                gum.push(place(along, side) + back);
                gum_away.push(level(RISE * deep, HOLLOW) * (1.0 - self.has_gums()));
            }
            let [arch_wide, arch_front, arch_back] = self.arch;
            if arch_wide > 0.0 {
                let around = (0..=GUM_STEPS).map(|i| {
                    let turn = i as f32 / GUM_STEPS as f32 * std::f32::consts::FRAC_PI_2;
                    let along = arch_back + (arch_front - arch_back) * turn.sin();
                    place(along, arch_wide * turn.cos()) + back
                });
                gum = around.collect();
                gum_away = vec![0.0; gum.len()];
            } else if let Some(front) = gum.last().copied() {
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
            // In an arch of their own they stand on each other.
            let is_between = is_lower && arch_wide == 0.0;
            let shift = if is_between { 0.95 } else { 0.5 };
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
                    * (if arch_wide > 0.0 {
                        1.0
                    } else {
                        0.55 + 0.45 * far
                    })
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
                let may_hang = self.overbite > 0.0 || (is_lower && self.cross > 0.0);
                let is_outside = may_hang && skin(root + LIP * ahead) > OUTSIDE;
                let front = ((far - 0.2) / 0.5).clamp(0.0, 1.0);
                let flat = self.flat * (0.25 + 0.75 * front * front * (3.0 - 2.0 * front));
                // What is blunt is as thick at its end, so it needs more room behind the lip.
                let thin = 1.0 - 0.5 * FLATTEST * flat;
                let thick = self.blunt * (1.0 - self.overbite) * wide * thin;
                let hidden = HIDDEN + thick;
                let mut root = root;
                // How far under the skin a point is, also where that runs along a snout.
                let depth = |q: Vec3| {
                    if thick == 0.0 {
                        return -skin(q);
                    }
                    let step = |e: Vec3| skin(q + e * 2e-3) - skin(q - e * 2e-3);
                    let slope = Vec3::new(step(Vec3::X), step(Vec3::Y), step(Vec3::Z)) / 4e-3;
                    -skin(q) / slope.length().max(1.0)
                };
                if !is_outside && thick > 0.0 {
                    for _ in 0..4 {
                        root -= out * (hidden - depth(root)).clamp(0.0, THICKEST);
                    }
                }
                // As close to the lips as it can.
                let mut outside = [0.3, 0.5].into_iter().filter(|_| is_outside);
                let free = |from: f32| leans(0.06, 12).find(|way| is_out(way, from));
                if let Some(free) = outside.find_map(free) {
                    way = free;
                } else {
                    // It is behind that lip, and must not come out through the jaw further on.
                    let is_in = |way: Vec3, part: f32| {
                        part * long < LIP || depth(root + way * (part * long)) > hidden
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
                // Its root goes on into the jaw as far as that is thick enough, or it would come
                // out of the skin on the other side.
                let rooted = 0.35 * long.min(0.05) + away;
                let holds = |part: &f32| is_outside || depth(root - way * (part * rooted)) > hidden;
                let rooted = rooted
                    * (1..=8)
                        .map(|i| i as f32 / 8.0)
                        .take_while(holds)
                        .last()
                        .unwrap_or(0.0);
                // The end is as round as it is wide.
                let end = (BLUNT * self.blunt * wide).min(0.6 * long);
                teeth.push(Tooth {
                    root: root - way * rooted,
                    tip: root + way * (long - end),
                    back: self.throatward(),
                    radius: wide,
                    thin: out.reject_from_normalized(way).normalize_or(Vec3::X),
                    flat: 1.0 / (1.0 - FLATTEST * flat),
                    blunt: self.blunt,
                    is_lower,
                    is_outside,
                    index: i,
                });
            }
        }
        if self.arch[0] > 0.0 || self.blunt > 0.0 {
            // Those that hang over the lower lip only have to hide their roots.
            let has_arch = self.arch[0] > 0.0;
            let rows = if has_arch || self.overbite == 0.0 {
                5
            } else {
                2
            };
            // Lips without gums behind them are thicker.
            let cover = if has_arch { COVERED } else { HIDDEN };
            // Behind shut lips there is no more room than the snout has. Where one is out of
            // room it steps inward first, and gets slimmer if that is not enough.
            let slope = |q: Vec3| {
                let step = |e: Vec3| (skin(q + e * 2e-3) - skin(q - e * 2e-3)) / 4e-3;
                Vec3::new(step(Vec3::X), step(Vec3::Y), step(Vec3::Z))
            };
            // How deep under the skin the outside of one is where that is least, and the way out.
            let shallowest = |tooth: &Tooth| {
                let depths = tooth.outline(rows).map(|q| {
                    let out = slope(q);
                    (-skin(q) / out.length().max(1.0) - cover, out)
                });
                depths.min_by(|a, b| a.0.total_cmp(&b.0)).unwrap()
            };
            for tooth in teeth.iter_mut().filter(|tooth| !tooth.is_outside) {
                for _ in 0..8 {
                    let (deep, out) = shallowest(tooth);
                    let way = (tooth.tip - tooth.root).normalize_or(up);
                    let inward = -out.reject_from_normalized(way).normalize_or(Vec3::ZERO);
                    let side = tooth.root.x.min(tooth.tip.x);
                    if deep >= 0.0 || side - deep * inward.x < 0.5 * tooth.radius / tooth.flat {
                        break;
                    }
                    tooth.root -= inward * deep;
                    tooth.tip -= inward * deep;
                }
                let widest = tooth.radius;
                while shallowest(tooth).0 < 0.0 && tooth.radius > SLIMMEST * widest {
                    tooth.radius *= 0.9;
                }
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
    /// Whether it hangs outside of the other lip.
    pub is_outside: bool,
    /// Which one it is in its jaw, from the corner.
    pub index: usize,
}

impl Tooth {
    /// Distance to it, and to the same tooth on the other side.
    pub(crate) fn distance(&self, q: Vec3) -> f32 {
        self.away(Vec3::new(q.x.abs(), q.y, q.z)) * TOOTH_STEP
    }

    /// Distance to the flesh around its root.
    fn socket(&self, q: Vec3, sockets: f32) -> f32 {
        let long = self.tip - self.root;
        let t = (q - self.root).dot(long) / long.length_squared();
        let on = self.root + long * t.clamp(0.0, SOCKET_HIGH);
        q.distance(on) - SOCKET * self.radius * sockets
    }

    /// Distance to its outer part, which other flesh makes way for.
    fn room(&self, q: Vec3) -> f32 {
        if !self.is_outside {
            return f32::INFINITY;
        }
        let long = self.tip - self.root;
        let t = ((q - self.root).dot(long) / long.length_squared()).clamp(0.0, 1.0);
        self.away(q) * TOOTH_STEP + (ROOM_FROM - t).max(0.0) * long.length()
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

    /// Places on its outside, those that stand out most, in up to 5 rows from the root on.
    fn outline(&self, rows: usize) -> impl Iterator<Item = Vec3> {
        let axis = (self.tip - self.root).normalize_or(Vec3::Y);
        let [thin, side] = [self.thin, axis.cross(self.thin)];
        let corners = [thin + side, thin - side, side - thin, -thin - side];
        let around = [[thin, -thin, side, -side], corners];
        let around: Vec<_> = around.into_iter().flatten().collect();
        (0..rows).flat_map(move |i| {
            let t = i as f32 / 4.0;
            // Its ends go on past the root and the tip.
            let past = if i == 0 { -axis } else { axis };
            let is_end = i == 0 || i == 4;
            let over = around.iter().map(|way| way + past);
            let ends = over.chain([past]).filter(|_| is_end);
            let ways: Vec<_> = around.iter().copied().chain(ends).collect();
            ways.into_iter()
                .map(move |way| self.surface(self.at(t).0, way.normalize()))
        })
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

/// From 0 to 1, slowly at both ends.
pub(crate) fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The roots of teeth stay under an upper lip that slants away from them, as on a wedge.
    #[test]
    fn blunt_teeth_do_not_come_through_a_slanted_lip() {
        let mouth = Mouth {
            teeth: 8,
            long: 0.037,
            fangs: 0.0,
            blunt: 1.0,
            flat: 1.0,
            thick: 2.2,
            overbite: 0.0,
            ..Mouth::default()
        };
        for steep in [1.0, 2.0, 4.0] {
            let lip = mouth.hinge.y;
            let sides = |q: Vec3| {
                let front = q.z - 0.95 + steep * (q.y - lip).max(0.0);
                [front, (q.x.abs() - 0.2).max(-q.y - 0.3)]
            };
            let skin = |q: Vec3| f32::max(sides(q)[0], sides(q)[1]);
            let away = |q: Vec3| (sides(q)[0] / 1f32.hypot(steep)).max(sides(q)[1]);
            let teeth = mouth.grow_teeth(skin);
            assert_eq!(teeth.len(), 16);
            for tooth in teeth.iter().filter(|tooth| !tooth.is_lower) {
                let least = tooth.outline(5).map(|q| -away(q));
                let least = least.fold(f32::INFINITY, f32::min);
                assert!(least > 0.003, "{steep}: {least} {tooth:?}");
            }
        }
    }
}
