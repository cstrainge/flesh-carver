use std::sync::Arc;

use glam::Vec3;

use crate::{Armature, Root};

/// How thick skin is at its free edge, against where it starts.
const EDGE: f32 = 0.45;
/// The deepest that a free edge is hollowed out.
const HOLLOW: f32 = 0.9;
/// How broadly skin melts into the bones it hangs on, relative to how thick they are.
const SOFTNESS: f32 = 0.6;
/// Knuckles closer together than this, along the skin, share a crease.
const APART: f32 = 0.03;
/// How wide skin gets when nothing holds it apart, relative to how wide it was made. Like that
/// of a bat it pulls itself together, and only what is left over falls into pleats.
const SHRUNK: f32 = 0.4;
/// How early it begins to hang loose on the way there.
const LOOSE: f32 = 0.5;
/// How deep a pleat may get, in thicknesses of the bones beside it, before there are more.
const DEEP: f32 = 2.5;
/// The most pleats between two bones.
const PLEATS: f32 = 8.0;
/// How much of a pleat's depth is lost because each bend at its ends is round.
const ROUND: f32 = 0.15;
/// The thinnest that stretching makes skin.
const THINNEST: f32 = 0.4;
/// How far the free edge is drawn in when skin is stretched without end.
const DRAWN: f32 = 0.5;
/// Rounds of closing in on the nearest point of a panel.
const ROUNDS: usize = 5;

/// How much thinner than that the edge of drawn skin gets when it is as thick as a limb.
const TAPER: f32 = 1.0;
/// The most that drawn skin melts into the body, relative to how thick it is.
const FILLET: f32 = 4.0;
/// The furthest that a free edge curves out or in between two places, relative to how far
/// out it is.
const CURVE: f32 = 0.35;
/// The deepest that the edge of a frill is scooped out between two places.
const SCOOP: f32 = 0.6;

/// Thin skin between two limbs, between a limb and the body, or out in the open.
///
/// A side with two places right on the bones follows the limb from the first to the second.
/// Any other side goes straight from each place to the next, such as along a line that was
/// drawn on the skin. The skin stretches when the sides part, and falls into pleats when
/// they close.
///
/// If both sides are on the same places of the same bones, the second is not held by
/// anything: it is the free edge of a frill, which goes where the first side goes.
#[derive(Clone, Debug, PartialEq)]
pub struct Web {
    /// Unique among everything in a creature that has a name.
    pub name: Arc<str>,
    /// Where each side goes, from its start. The ends are at the free edge, unless the
    /// second side is that.
    pub sides: [Vec<Root>; 2],
    /// Half of how thick it is where it starts, in meters.
    pub thickness: f32,
    /// How hollow its free edge is, from 0 to 1.
    pub hollow: f32,
    /// Whether it comes out of the limb on its first side, and its free edge hangs from one
    /// end of the second side to the other, as behind the arm of a bat. Then it folds between
    /// what the two ends hold, and never goes across the arm.
    pub hangs: bool,
}

impl Web {
    /// The thinnest and thickest that one gets, in meters.
    pub const THICKNESS: [f32; 2] = [0.0003, 0.2];
    /// The most places that a side has.
    pub const PLACES: usize = 16;

    /// Whether its second side is a free edge.
    pub fn is_free(&self) -> bool {
        let [a, b] = &self.sides;
        let is_same = |(a, b): (&Root, &Root)| a.home == b.home && a.along == b.along;
        !self.hangs && a.len() == b.len() && a.iter().zip(b).all(is_same)
    }

    /// Whether a side follows its limb by itself.
    pub fn follows(side: &[Root]) -> bool {
        side.len() == 2 && side.iter().all(|spot| spot.offset == Vec3::ZERO)
    }

    fn is_drawn(&self) -> bool {
        !self.sides.iter().all(|side| Self::follows(side))
    }

    pub(crate) fn problem(&self) -> Option<&'static str> {
        let [thin, thick] = Self::THICKNESS;
        let mut spots = self.sides.iter().flatten();
        if !spots.all(|spot| (0.0..=1.0).contains(&spot.along)) {
            Some("sides must be on their bones")
        } else if self
            .sides
            .iter()
            .any(|side| !(2..=Self::PLACES).contains(&side.len()))
        {
            Some("sides need 2 to 16 places")
        } else if !self
            .sides
            .iter()
            .flatten()
            .all(|spot| spot.offset.is_finite())
        {
            Some("sides must be somewhere")
        } else if !(thin..=thick).contains(&self.thickness) {
            Some("thickness is out of range")
        } else if !(0.0..=1.0).contains(&self.hollow) {
            Some("hollow must be within 0 to 1")
        } else if self.hangs && self.is_drawn() {
            Some("skin that hangs needs two places on each side, without offsets")
        } else {
            None
        }
    }

    /// What is left of it after joints of `before` were cut off. Skin that lost its far
    /// end goes to the end of what is left there. `None` if a side is gone.
    pub fn kept(&self, before: &Armature, after: &Armature) -> Option<Self> {
        let is_left = |home: &str| after.find(home).is_some();
        let mut web = self.clone();
        for side in &mut web.sides {
            if !Self::follows(side) {
                side.retain(|spot| is_left(&spot.home));
                if side.len() < 2 {
                    return None;
                }
                continue;
            }
            let [from, to] = &mut side[..] else {
                return None;
            };
            if !is_left(&from.home) {
                return None;
            }
            while !is_left(&to.home) {
                let joint = before.find(&to.home)?;
                *to = Root {
                    home: before.name(before.parent_of(joint)?).into(),
                    along: 1.0,
                    offset: Vec3::ZERO,
                };
            }
            if from == to {
                return None;
            }
        }
        Some(web)
    }

    /// The panels it is made of, given where its sides run.
    pub(crate) fn panels(&self, [a, b]: [&[Stop]; 2], radius: f32) -> Vec<WebPanel> {
        let edge = match self.is_drawn() {
            true => EDGE / (1.0 + TAPER * self.thickness / radius),
            false => EDGE,
        };
        let softness = match self.is_drawn() {
            true => (radius * SOFTNESS).min(FILLET * self.thickness),
            false => radius * SOFTNESS,
        };
        if self.is_free() {
            return self.frill(a, b, edge, softness);
        }
        let (on_a, on_b) = (fractions(a), fractions(b));
        // Two fingers with as many knuckles crease from knuckle to knuckle.
        let cuts: Vec<[f32; 2]> = if a.len() == b.len() {
            on_a.iter().zip(&on_b).map(|(a, b)| [*a, *b]).collect()
        } else {
            merged(&on_a, &on_b)
                .into_iter()
                .map(|cut| [cut; 2])
                .collect()
        };
        let thick = |at: f32| self.thickness * (1.0 + (edge - 1.0) * at);
        let widest = cuts.iter().map(|cut| {
            let [a, b] = [stop_at(a, &on_a, cut[0]), stop_at(b, &on_b, cut[1])];
            a[0].distance(b[0])
        });
        // The same all the way out, so that they run on from panel to panel.
        let pleats = pleats(widest.fold(0.0, f32::max), radius);
        let count = cuts.len() - 1;
        let panels = cuts.windows(2).enumerate().map(|(i, cut)| {
            let [from, to] = [cut[0], cut[1]];
            let ends = [0, 1].map(|end| {
                let at = [from, to][end];
                [stop_at(a, &on_a, at[0]), stop_at(b, &on_b, at[1])]
            });
            let bone = |side: &[Stop], on: &[f32], at: f32| {
                let next = on.iter().position(|end| *end >= at - 1e-6);
                side[next.unwrap_or(on.len() - 1).max(1)].bones
            };
            let on = [0, 1].map(|side| {
                let middle = 0.5 * (from[side] + to[side]);
                match side {
                    0 => bone(a, &on_a, middle),
                    _ => bone(b, &on_b, middle),
                }
            });
            let widths = ends.map(|[a, b]| a[0].distance(b[0]));
            let corners = [ends[0][0][1], ends[1][0][1], ends[0][1][1], ends[1][1][1]];
            let hollow = if i + 1 == count {
                self.hollow * HOLLOW
            } else {
                0.0
            };
            let thick = [from, to].map(|at| thick(0.5 * (at[0] + at[1])));
            WebPanel {
                web: self.name.clone(),
                panel: Panel::new(corners, thick, hollow, widths, pleats),
                strip: 0,
                bones: [on[0][0], on[1][0], on[0][1], on[1][1]],
                softness,
                is_frill: false,
            }
        });
        panels.collect()
    }

    /// The panels of skin that [`hangs`](Self::hangs), strip by strip. It comes out of `limb`,
    /// and what its ends hang on goes from there to either end of the free edge.
    pub(crate) fn hung(&self, limb: &[Stop], ends: [&[Stop]; 2], radius: f32) -> Vec<WebPanel> {
        let cuts = merged(&fractions(ends[0]), &fractions(ends[1]));
        let outer = ends.map(|end| cut_at(end, &cuts));
        let on = fractions(limb);
        let last = cuts.len() - 1;
        let tips = [outer[0][last], outer[1][last]];
        // Each strip starts at a joint of the limb, and all of them end on one smooth edge.
        let line = |i: usize| -> Vec<Stop> {
            if i == 0 {
                return outer[0].clone();
            }
            if i == limb.len() - 1 {
                return outer[1].clone();
            }
            let (from, at) = (limb[i], on[i]);
            let short = 1.0 - self.hollow * HOLLOW * 4.0 * at * (1.0 - at);
            let rest = tips[0].rest.lerp(tips[1].rest, at) - from.rest;
            let posed = tips[0].posed.lerp(tips[1].posed, at) - from.posed;
            let stops = cuts.iter().map(|cut| Stop {
                rest: from.rest + rest * (cut * short),
                posed: from.posed + posed * (cut * short),
                bones: from.bones,
            });
            stops.collect()
        };
        let lines: Vec<Vec<Stop>> = (0..limb.len()).map(line).collect();
        let edge = EDGE;
        let thick = |at: f32| self.thickness * (1.0 + (edge - 1.0) * at);
        let mut panels = Vec::new();
        for (strip, pair) in lines.windows(2).enumerate() {
            let [a, b] = pair else { continue };
            let widths = |k: usize| a[k].rest.distance(b[k].rest);
            let pleats = pleats((0..=last).map(widths).fold(0.0, f32::max), radius);
            // How far in the edge curves between the ends of this strip.
            let middle = 0.5 * (on[strip] + on[strip + 1]);
            let bow = |at: f32| self.hollow * HOLLOW * 4.0 * at * (1.0 - at);
            let bow = bow(middle) - 0.5 * (bow(on[strip]) + bow(on[strip + 1]));
            let part = cuts[last] - cuts[last - 1];
            for k in 0..last {
                let hang = if k + 1 == last { bow / part } else { 0.0 };
                let thick = [cuts[k], cuts[k + 1]].map(thick);
                let corners = [a[k], a[k + 1], b[k], b[k + 1]].map(|stop| stop.posed);
                let bones = [a[k + 1].bones[0], b[k + 1].bones[0]];
                panels.push(WebPanel {
                    web: self.name.clone(),
                    panel: Panel::new(corners, thick, hang, [widths(k), widths(k + 1)], pleats),
                    strip,
                    bones: [bones[0], bones[1], limb[strip + 1].bones[0], bones[1]],
                    softness: radius * SOFTNESS,
                    is_frill: false,
                });
            }
        }
        panels
    }

    /// The pieces of skin that goes out from `a` to a free edge at `b`, side by side.
    fn frill(&self, a: &[Stop], b: &[Stop], edge: f32, softness: f32) -> Vec<WebPanel> {
        let panels = (1..a.len()).map(|i| {
            let ends = [i - 1, i];
            // A smooth edge through all of its places runs past the middle of this piece here.
            let at = |k: isize| {
                let last = b.len() as isize - 1;
                let [near, next] = if k < 0 { [0, 1] } else { [last, last - 1] };
                match b.get(k as usize) {
                    Some(stop) if k >= 0 => stop.rest,
                    _ => 2.0 * b[near as usize].rest - b[next as usize].rest,
                }
            };
            let k = i as isize;
            let middle = 0.5 * (at(k - 1) + at(k));
            let smooth = (9.0 * (at(k - 1) + at(k)) - at(k - 2) - at(k + 1)) / 16.0;
            let out = middle - 0.5 * (a[i - 1].rest + a[i].rest);
            let curve = (smooth - middle).dot(out) / out.length_squared().max(1e-12);
            let curve = curve.clamp(-CURVE, CURVE) * (1.0 - self.hollow);
            let widths = [a, b].map(|side| side[i - 1].rest.distance(side[i].rest));
            let [from, to] = ends;
            let corners = [a[from], b[from], a[to], b[to]].map(|stop| stop.posed);
            let thick = [self.thickness, self.thickness * edge];
            let pleats = pleats(widths[0].max(widths[1]), softness / SOFTNESS);
            let bones = ends.map(|end| a[end].bones[0]);
            WebPanel {
                web: self.name.clone(),
                panel: Panel::new(corners, thick, self.hollow * SCOOP - curve, widths, pleats),
                strip: 0,
                bones: [bones[0], bones[1], bones[0], bones[1]],
                softness,
                is_frill: true,
            }
        });
        panels.collect()
    }
}

/// A path cut at these fractions of its length.
fn cut_at(path: &[Stop], cuts: &[f32]) -> Vec<Stop> {
    let on = fractions(path);
    let cuts = cuts.iter().map(|cut| {
        let [rest, posed] = stop_at(path, &on, *cut);
        let next = on.iter().position(|end| *end >= cut - 1e-6);
        let next = next.unwrap_or(on.len() - 1).max(1);
        Stop {
            rest,
            posed,
            bones: path[next].bones,
        }
    });
    cuts.collect()
}

/// How far along a path each of its stops is, from 0 to 1.
fn fractions(side: &[Stop]) -> Vec<f32> {
    let steps = side.windows(2).map(|s| s[0].rest.distance(s[1].rest));
    let mut far = 0.0;
    let mut along = vec![0.0];
    along.extend(steps.map(|step| {
        far += step;
        far
    }));
    along.iter().map(|at| at / far.max(1e-9)).collect()
}

/// The fractions of two lists without those that are next to each other.
fn merged(a: &[f32], b: &[f32]) -> Vec<f32> {
    let mut cuts: Vec<f32> = vec![0.0, 1.0];
    for at in a.iter().chain(b) {
        if cuts.iter().all(|cut| (cut - at).abs() > APART) {
            cuts.push(*at);
        }
    }
    cuts.sort_by(f32::total_cmp);
    cuts
}

/// How many pleats skin falls into that was made this wide.
fn pleats(width: f32, radius: f32) -> f32 {
    let count = SHRUNK * width / (2.0 * DEEP * radius.max(1e-6));
    count.ceil().clamp(1.0, PLEATS)
}

/// How wide skin is that was made `rest` wide and has to span `now`.
fn cloth(rest: f32, now: f32) -> f32 {
    let (least, soft) = (SHRUNK * rest, (LOOSE * rest).max(1e-9));
    let near = (1.0 - (now - least).abs() / soft).max(0.0);
    now.max(least) + 0.25 * soft * near * near
}

/// The cross section of a strip in pleats: straight walls that lean one way and the other,
/// with round bends in between. It starts and ends halfway up.
#[derive(Clone, Copy)]
struct Zigzag {
    /// Half of how wide a pleat is.
    half: f32,
    deep: f32,
}

impl Zigzag {
    /// Where the bend that ends the wall before the middle of a wall is, and how wide.
    fn bend(self) -> (f32, f32) {
        let wall = self.half.hypot(self.deep);
        let radius = ROUND * self.half * (wall + self.half) / self.deep;
        (radius * wall / self.half - 0.5 * self.deep, radius)
    }

    /// Moves a place to the wall that rises through zero, and before the middle of that.
    fn unfold(self, s: f32, h: f32) -> (f32, f32, f32) {
        let from = s / self.half - 0.5;
        let wall = from.floor();
        let x = (from - wall - 0.5) * self.half;
        let sign = if wall.rem_euclid(2.0) == 0.0 {
            -1.0
        } else {
            1.0
        };
        (x, h * sign, sign)
    }

    fn is_flat(self) -> bool {
        self.deep < 1e-3 * self.half
    }

    /// How far a place `s` along the strip and `h` above it is from its middle.
    fn distance(self, s: f32, h: f32) -> f32 {
        if self.is_flat() {
            return h.abs();
        }
        let (mut x, mut y, _) = self.unfold(s, h);
        let wall = self.half.hypot(self.deep);
        let (cos, sin) = (self.half / wall, self.deep / wall);
        if x * cos + y * sin > 0.0 {
            (x, y) = (-x, -y);
        }
        let (up, radius) = self.bend();
        let (across, over) = (x + 0.5 * self.half, y - up);
        if across * cos + over * sin < 0.0 {
            (across.hypot(over) - radius).abs()
        } else {
            (x * sin - y * cos).abs()
        }
    }

    /// How high it is at `s`.
    fn height(self, s: f32) -> f32 {
        if self.is_flat() {
            return 0.0;
        }
        let (x, _, sign) = self.unfold(s, 0.0);
        let (up, radius) = self.bend();
        let across = 0.5 * self.half - x.abs();
        let is_bent = across < radius * self.deep / self.half.hypot(self.deep);
        let low = match is_bent {
            true => up - (radius * radius - across * across).max(0.0).sqrt(),
            false => -x.abs() * self.deep / self.half,
        };
        if x > 0.0 { -low * sign } else { low * sign }
    }
}

/// A place that a side of a [`Web`] passes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stop {
    pub rest: Vec3,
    pub posed: Vec3,
    /// The part that leads here, and the one before that.
    pub bones: [usize; 2],
}

/// Where a side is at rest and in the pose, `at` from 0 to 1 along it.
fn stop_at(side: &[Stop], on: &[f32], at: f32) -> [Vec3; 2] {
    let next = on.iter().position(|end| *end >= at).unwrap_or(on.len() - 1);
    let next = next.max(1);
    let (from, to) = (on[next - 1], on[next]);
    let t = ((at - from) / (to - from).max(1e-9)).clamp(0.0, 1.0);
    let (a, b) = (side[next - 1], side[next]);
    [a.rest.lerp(b.rest, t), a.posed.lerp(b.posed, t)]
}

/// A piece of a [`Web`] in a pose.
#[derive(Clone, Debug)]
pub struct WebPanel {
    pub web: Arc<str>,
    pub panel: Panel,
    /// Skin that [hangs](Web::hangs) has strips side by side, one for each bone of its limb.
    pub strip: usize,
    /// The flesh that it melts into, as places in [`Field::parts`](crate::Field::parts).
    /// The first two are the bones on either side of it.
    pub bones: [usize; 4],
    pub softness: f32,
    /// Whether its far end is out in the open. Then `v` runs from the body to there and `u`
    /// along the body, and its neighbors are at either end of `u`.
    pub is_frill: bool,
}

/// A stretch of thin skin between four corners.
///
/// `u` runs from one bone to the other and `v` out along them, both from 0 to 1.
#[derive(Clone, Debug)]
pub struct Panel {
    /// At `v` 0 and 1 on the first bone, then the same on the second.
    pub corners: [Vec3; 4],
    /// Half of its thickness at `v` 0 and 1.
    pub thick: [f32; 2],
    /// How far the end at `v` 1 curves in between the bones, or out if it is below 0.
    pub hang: f32,
    /// How deep its pleats are at `v` 0 and 1, from top to bottom.
    pub pleat: [f32; 2],
    /// How many there are from bone to bone.
    pub pleats: f32,
    /// Sphere around it all.
    pub center: Vec3,
    pub radius: f32,
    /// The most that its distance changes per unit travelled, before it is evened out.
    pub steep: f32,
}

impl Panel {
    /// `widths` are how far apart the bones are at rest at `v` 0 and 1.
    pub fn new(
        corners: [Vec3; 4],
        thick: [f32; 2],
        hang: f32,
        widths: [f32; 2],
        pleats: f32,
    ) -> Self {
        let [a0, a1, b0, b1] = corners;
        let now = [a0.distance(b0), a1.distance(b1)];
        let pleat = [0, 1].map(|i| {
            let cloth = cloth(widths[i], now[i]);
            (cloth * cloth - now[i] * now[i]).max(0.0).sqrt() / (2.0 * pleats)
        });
        // Taut skin gets thinner, and its free edge is drawn in.
        let taut = [0, 1].map(|i| (widths[i] / now[i].max(1e-9)).min(1.0));
        let thick = [0, 1].map(|i| thick[i] * taut[i].max(THINNEST));
        let hang = match hang > 0.0 {
            true => (hang + DRAWN * (1.0 - taut[1])).min(HOLLOW.max(hang)),
            false => hang,
        };
        // Pleats that get deeper on the way out lean.
        let long = a0.distance(a1).min(b0.distance(b1)).max(1e-6);
        let lean = 0.5 * (pleat[1] - pleat[0]).abs() / long;
        let steep = lean.min(1.0).hypot(1.0);
        let center = (a0 + a1 + b0 + b1) * 0.25;
        let far = corners.iter().map(|c| c.distance(center));
        let out = (-hang).max(0.0) * a0.distance(a1).max(b0.distance(b1));
        let radius = out
            + far.fold(0.0, f32::max)
            + thick[0].max(thick[1]) * steep
            + 0.5 * pleat[0].max(pleat[1]);
        Self {
            corners,
            thick,
            hang,
            pleat,
            pleats,
            center,
            radius,
            steep,
        }
    }

    /// The pleats across it at `v`, and how wide it is there, given how a place moves.
    fn zigzag(&self, v: f32, du: Vec3, dv: Vec3) -> (Zigzag, f32) {
        let wide = du.cross(dv).length() / dv.length().max(1e-20);
        let zigzag = Zigzag {
            half: (0.5 * wide / self.pleats).max(1e-7),
            deep: self.pleat[0] + (self.pleat[1] - self.pleat[0]) * v,
        };
        (zigzag, wide)
    }

    /// How deep the pleats of skin get that was made this wide, when it is shut.
    pub fn deepest(width: f32, pleats: f32) -> f32 {
        cloth(width, 0.0) / (2.0 * pleats)
    }

    /// How high shut skin is at `u`, and how steep, in depths of its pleats.
    pub fn shut(&self, u: f32) -> (f32, f32) {
        const NARROW: f32 = 0.4;
        const STEP: f32 = 0.02;
        let zigzag = Zigzag {
            half: NARROW,
            deep: 1.0,
        };
        let s = u * 2.0 * NARROW * self.pleats;
        let slope = zigzag.height(s + STEP) - zigzag.height(s - STEP);
        (zigzag.height(s), slope / (2.0 * STEP))
    }

    /// How far out the skin goes at `u`, and how fast that changes.
    fn edge(&self, u: f32) -> (f32, f32) {
        (
            1.0 - self.hang * 4.0 * u * (1.0 - u),
            -self.hang * 4.0 * (1.0 - 2.0 * u),
        )
    }

    /// The distance is never less than this, which is quicker to tell.
    pub fn at_least(&self, p: Vec3) -> f32 {
        (p.distance(self.center) - self.radius) / self.steep
    }

    pub fn distance(&self, p: Vec3) -> f32 {
        // Past a hollow edge there can be a nearest point at either end of it.
        let starts: &[f32] = if self.hang > 0.0 { &[0.2, 0.8] } else { &[0.5] };
        let near = starts.iter().map(|u| self.distance_from(p, *u));
        near.fold(f32::INFINITY, f32::min)
    }

    fn distance_from(&self, p: Vec3, u: f32) -> f32 {
        self.nearest_from(p, u).0
    }

    /// Where on the panel the point nearest to `p` is.
    pub fn coords(&self, p: Vec3) -> [f32; 2] {
        let near = [0.2, 0.8].map(|u| self.nearest_from(p, u));
        let [a, b] = near;
        if a.0 <= b.0 { a.1 } else { b.1 }
    }

    fn nearest_from(&self, p: Vec3, u: f32) -> (f32, [f32; 2]) {
        let [a0, a1, b0, b1] = self.corners;
        let (along, across, twist) = (a1 - a0, b0 - a0, b1 - b0 - a1 + a0);
        let (mut u, mut v) = (u, 0.5);
        let place = |u: f32, v: f32| {
            let (edge, bend) = self.edge(u);
            let w = v * edge;
            let out = along + twist * u;
            let at = a0 + across * u + out * w;
            // How the place moves with u and with v.
            (at, across + twist * w + out * (v * bend), out * edge)
        };
        for _ in 0..ROUNDS {
            let (at, du, dv) = place(u, v);
            let from = p - at;
            let (uu, uv, vv) = (du.dot(du), du.dot(dv), dv.dot(dv));
            let (gu, gv) = (from.dot(du), from.dot(dv));
            let area = (uu * vv - uv * uv).max(1e-6 * uu * vv + 1e-20);
            let mut nu = (u + (gu * vv - gv * uv) / area).clamp(0.0, 1.0);
            let nv = (v + (gv - uv * (nu - u)) / vv.max(1e-20)).clamp(0.0, 1.0);
            nu = (u + (gu - uv * (nv - v)) / uu.max(1e-20)).clamp(0.0, 1.0);
            (u, v) = (nu, nv);
        }
        let (at, du, dv) = place(u, v);
        let (zigzag, wide) = self.zigzag(v, du, dv);
        let out = du.cross(dv).normalize_or_zero();
        let from = p - at;
        let high = from.dot(out);
        let beside = (from - out * high).length();
        let thick = self.thick[0] + (self.thick[1] - self.thick[0]) * v;
        let away = zigzag.distance(u * wide, high).hypot(beside);
        (away / self.steep - thick, [u, v])
    }

    /// A point of the pleated middle of the skin.
    pub fn point(&self, u: f32, v: f32) -> Vec3 {
        let [a0, a1, b0, b1] = self.corners;
        let (edge, bend) = self.edge(u);
        let w = v * edge;
        let out = (a1 - a0).lerp(b1 - b0, u);
        let du = (b0 - a0).lerp(b1 - a1, w) + out * (v * bend);
        let (zigzag, wide) = self.zigzag(v, du, out * edge);
        a0.lerp(b0, u) + out * w + du.cross(out).normalize_or_zero() * zigzag.height(u * wide)
    }
}
