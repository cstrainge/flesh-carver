use std::sync::Arc;

use glam::{Mat3, Quat, Vec3};

use crate::{
    CrossSection, PosedPlate, Stuff,
    capsule::square_front,
    plate::{ROUNDING, rounded},
};

/// How a solid bone looks and how it meets the skin. None of it matters for flesh.
///
/// There are no kinds of solid parts. A claw, a horn or a scale is only a mix of these.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Form {
    /// How much thinner the tip is than its joint says, from 0 for a blunt end to 1.
    pub sharp: f32,
    /// How long it stays thick on the way to the tip, from 0 for a cone to 1.
    pub full: f32,
    /// Width over depth. The depth is the way that it hooks. 1 is round.
    pub width: f32,
    /// How much flatter it is on the inside of its hook, from 0 to 1.
    pub hollow: f32,
    /// Which way it hooks at rest, as long as it hooks far, up to 1. Only the part of it
    /// square to the limb gives the direction.
    pub hook: Vec3,
    /// How far the skin climbs over it, from 0 for a clean edge to 1 for all the way.
    pub cover: f32,
    /// How far the flesh swells up in a ring around its root, from 0 to 1.
    pub bulge: f32,
    /// How open a window it gets in whatever hard thing it comes out of, from 0 for none to
    /// 1. Soft skin closes it further in, so that the limb can swing.
    pub seat: f32,
    /// How deep the rings around it are cut, from 0 to 1, and how many there are.
    pub ridges: f32,
    pub rings: f32,
    /// What it is colored with where it is bare: red, green and blue as on a screen.
    pub color: Vec3,
    /// What that color runs into toward its end, and how much of it is there at the end,
    /// from 0 to 1.
    pub tip_color: Vec3,
    pub fade: f32,
    /// The color of the soft skin in the gap that `seat` opens.
    pub seat_color: Vec3,
    /// How uneven the color is, from 0 for flat to 1 for dark and light blotches.
    pub mottle: f32,
    /// How glossy it is there, from 0 to 1.
    pub shine: f32,
}

impl Default for Form {
    fn default() -> Self {
        Self {
            sharp: 0.0,
            full: 0.5,
            width: 1.0,
            hollow: 0.0,
            hook: Vec3::ZERO,
            cover: 0.35,
            bulge: 0.0,
            seat: 0.0,
            ridges: 0.0,
            rings: 12.0,
            color: Stuff::Claw.shown(),
            tip_color: Stuff::ClawTip.shown(),
            seat_color: Stuff::Flesh.shown(),
            fade: 0.0,
            mottle: 0.0,
            shine: 0.3,
        }
    }
}

impl Form {
    /// How narrow and how wide it can be.
    pub const WIDTHS: [f32; 2] = [0.05, 14.0];
    /// How far a `hook` of 1 bends the middle out, compared with the length.
    pub const HOOKED: f32 = 0.925 * HOOK;
    /// The fewest and the most rings.
    pub const RINGS: [f32; 2] = [1.0, 60.0];

    pub(crate) fn problem(&self) -> Option<&'static str> {
        let parts = [
            self.sharp,
            self.full,
            self.hollow,
            self.cover,
            self.shine,
            self.bulge,
            self.seat,
            self.ridges,
            self.fade,
            self.mottle,
        ];
        let [fewest, most] = Self::RINGS;
        let [narrowest, widest] = Self::WIDTHS;
        if !parts.iter().all(|part| (0.0..=1.0).contains(part)) {
            Some(
                "sharp, full, hollow, cover, bulge, seat, ridges, fade, mottle and shine must be within 0 to 1",
            )
        } else if !(fewest..=most).contains(&self.rings) {
            Some("rings must be within 1 to 60")
        } else if !(narrowest..=widest).contains(&self.width) {
            Some("width must be within 0.05 to 14")
        } else if !(self.hook.is_finite()
            && self.color.is_finite()
            && self.tip_color.is_finite()
            && self.seat_color.is_finite())
        {
            Some("hook, color, tip_color and seat_color must be finite")
        } else {
            None
        }
    }
}

/// The fewest pieces a solid limb is drawn with.
const PIECES: usize = 8;
/// How many more it gets for each bone beyond the first few, so that a limb with many
/// joints keeps the outline they give it.
const PIECES_PER_BONE: usize = 4;
const FEW_BONES: usize = 4;
/// The least that leads up to the root of one that sprouts, in radii.
const LEAD: f32 = 0.1;
/// How thin the sharpest tip is, compared with its joint.
const POINT: f32 = 0.04;
/// How far the longest hook bends the middle out, compared with the length.
const HOOK: f32 = 0.45;
/// How deep the inside of the most hollow one is pressed in.
const HOLLOW: f32 = 1.0;
/// How far the skin stays away from it, and how broadly it blends, at no cover and at
/// full, in radii of the root.
const PEEL: [f32; 2] = [1.1, -0.36];
const RIM: [f32; 2] = [0.5, 2.9];

/// How high the fullest ring of flesh around the root is and how far out it goes, in radii
/// of the root.
const BULGE: [f32; 2] = [0.6, 1.1];
/// How deep the deepest rings are cut, in radii.
const RIDGE: f32 = 0.22;

/// One joint of a solid piece.
pub(crate) struct Stop {
    pub rest: Vec3,
    pub radius: f32,
    /// Where it is in the pose, and how what comes after it is turned.
    pub posed: Vec3,
    pub turn: Quat,
}

/// Solid bones in a row, which make one piece.
pub(crate) struct Run {
    pub form: Form,
    /// Its joints from where it leaves the flesh.
    pub stops: Vec<Stop>,
    /// Whether the first bone only leads up to it from inside of the body.
    pub has_stub: bool,
    pub front: Vec3,
    pub section: CrossSection,
}

impl Run {
    fn root(&self) -> usize {
        usize::from(self.has_stub && self.stops.len() > 2)
    }

    /// The piece in the pose.
    pub fn placed(&self, name: Arc<str>) -> PosedPlate {
        let form = &self.form;
        let root = self.root();
        let end = self.stops.len() - 1;
        let start = self.stops[root].rest;
        let axis = (self.stops[end].rest - start).normalize_or(Vec3::Y);
        let hook = form.hook.reject_from_normalized(axis);
        let way = hook.normalize_or_zero();
        // The front of the bone tells how a shaped section lies, and how one that does not
        // hook does.
        let is_shaped = self.section != CrossSection::ROUND || way == Vec3::ZERO;
        let out = if is_shaped {
            square_front(self.front, axis)
        } else {
            -way
        };
        let frame = Quat::from_mat3(&Mat3::from_cols(axis.cross(out), axis, out)).normalize();

        // Its bones as a curve, by how far along they are.
        let places: Vec<Vec3> = self.stops.iter().map(|stop| stop.rest).collect();
        // What leads up to it from inside of the body is straight, so that the root looks the
        // same however it is turned in there.
        // Its round end reaches as far as it is thick, so it does not have to go all the way.
        // Most claws need nearly nothing, and what doubles back there would only fold.
        let radius = self.stops[root].radius;
        let lead = self.stops[0].rest - start;
        let lead = lead.normalize_or_zero() * (lead.length() - radius).max(0.0);
        let lead = match lead.length() < LEAD * radius {
            true => -axis * LEAD * radius,
            false => lead,
        };
        let mut curve: Vec<Vec3> = (0..root * ROUNDING)
            .map(|i| start + lead * (1.0 - i as f32 / (root * ROUNDING) as f32))
            .collect();
        curve.extend(rounded(&places[root..], &[], false));
        let mut gone = vec![0.0];
        for pair in curve.windows(2) {
            gone.push(gone[gone.len() - 1] + pair[0].distance(pair[1]));
        }
        let steps = (curve.len() - 1) / end;
        let joints: Vec<f32> = gone.iter().copied().step_by(steps).collect();
        let whole = joints[end].max(1e-6);
        let long = (whole - joints[root]).max(1e-6);
        let spot = |s: f32| {
            let next = gone.partition_point(|there| *there < s);
            let i = next.clamp(1, gone.len() - 1);
            let span = (gone[i] - gone[i - 1]).max(1e-9);
            curve[i - 1].lerp(curve[i], ((s - gone[i - 1]) / span).clamp(0.0, 1.0))
        };
        // Which bone a place is on, and how far along that.
        let bone = |s: f32| {
            let i = joints.partition_point(|there| *there < s).clamp(1, end);
            let span = (joints[i] - joints[i - 1]).max(1e-9);
            (i, ((s - joints[i - 1]) / span).clamp(0.0, 1.0))
        };
        let radius = |s: f32| {
            let (i, t) = bone(s);
            let [from, to] = [i - 1, i].map(|i| self.stops[i].radius);
            if i < end || form.sharp == 0.0 {
                return from + (to - from) * t;
            }
            let tip = to * (1.0 - form.sharp * (1.0 - POINT));
            // Only as much as it is sharp, so that turning it down leaves the limb as is.
            tip + (from - tip) * (1.0 - t.powf(1.0 + form.full * form.sharp))
        };
        // The bones turn less and less apart the more solid they are, so that all of them
        // together keep the shape or bend a little.
        let carry = |p: Vec3, s: f32| {
            let (i, t) = bone(s);
            let on = |i: usize| {
                let stop = &self.stops[i];
                stop.posed + stop.turn * (p - stop.rest)
            };
            let here = on(i - 1);
            // Halfway between both at the joint.
            if t < 0.5 && i > 1 {
                on(i - 2).lerp(here, 0.5 + t)
            } else if t > 0.5 && i < end {
                here.lerp(on(i), t - 0.5)
            } else {
                here
            }
        };
        // Its tip stays where the artist put it, and the middle bends out.
        let bend = -way * form.hook.length().min(1.0) * HOOK * long;
        let deep = self.section.reach(Vec3::Z);
        let wide = self.section.reach(Vec3::X) * form.width;
        let turn = (self.stops[0].turn * frame).normalize();
        let origin = carry(start, joints[root]);
        let pieces = PIECES + PIECES_PER_BONE * end.saturating_sub(FEW_BONES);
        let points = (0..=pieces).map(|i| {
            // One piece leads up to the root, and the rest are all as long.
            let s = match i {
                0 => 0.0,
                // With many bones each gets its share, so points set close together make a
                // finer curve there.
                _ if root > 0 && end > FEW_BONES => {
                    let bones = end - root;
                    let at = (i - 1) as f32 * bones as f32 / (pieces - 1) as f32;
                    let on = (at as usize).min(bones - 1);
                    let [from, to] = [on, on + 1].map(|n| joints[root + n]);
                    from + (to - from) * (at - on as f32)
                }
                _ if root > 0 => joints[root] + long * (i - 1) as f32 / (pieces - 1) as f32,
                _ => whole * i as f32 / pieces as f32,
            };
            let t = ((s - joints[root]) / long).max(0.0);
            let p = spot(s) + bend * (t * (1.0 - t) * (2.0 + 3.4 * t));
            (turn.inverse() * (carry(p, s) - origin), radius(s) * deep)
        });
        let (path, radii): (Vec<_>, Vec<_>) = points.unzip();
        // The rim belongs to the root, however thick it gets further out.
        let thick = radii[0].max(1e-6);
        let [peel, rim] = [PEEL, RIM].map(|[bare, covered]| {
            let cover = form.cover;
            thick * (bare + (covered - bare) * cover)
        });
        PosedPlate::tapered(name, origin, turn, path, radii)
            .squashed(deep / wide.max(1e-6), 1.0 + HOLLOW * form.hollow)
            .skinned(peel, rim)
            .collared(BULGE[0] * thick * form.bulge, BULGE[1] * thick)
            .ringed(RIDGE * form.ridges, form.rings)
            .painted(form.color, form.shine)
            .shaded(form.tip_color, form.fade, form.mottle)
    }
}
