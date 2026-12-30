use std::{f32::consts::TAU, sync::Arc};

use glam::{Vec2, Vec3};

use crate::{
    head::{cell, weights},
    memo::{Digest, Key},
};

/// The shape of a limb's flesh, all the way around it and all the way along.
///
/// It is a smooth sheet of numbers that say how far out the skin is, relative to the
/// radius that the limb has there. The rows go along the whole limb, across its joints, so
/// that the flesh runs from bone to bone without a seam. Each row goes around: from the
/// front over the side and the back, and around to the front again.
#[derive(Clone, Debug, PartialEq)]
pub struct Contour {
    spokes: usize,
    out: Vec<f32>,
    /// The mean of each row. The tip of a limb has no angle around it, and is that far out.
    means: Vec<f32>,
    most: f32,
    /// Stands for all of the above.
    stamp: Key,
}

impl Contour {
    /// The fewest and the most rows, and the same for the numbers in each.
    pub const ROWS: [usize; 2] = [2, 64];
    pub const SPOKES: [usize; 2] = [4, 48];
    /// The least and the furthest out.
    pub const OUT: [f32; 2] = [0.05, 8.0];

    /// Returns `None` if the rows are uneven, if there are too few or too many numbers, or
    /// if any of them is not above zero.
    pub fn new(out: Vec<f32>, spokes: usize) -> Option<Arc<Self>> {
        let within = |n: usize, [least, most]: [usize; 2]| (least..=most).contains(&n);
        if !within(spokes, Self::SPOKES)
            || !out.len().is_multiple_of(spokes)
            || !within(out.len() / spokes, Self::ROWS)
            || !out.iter().all(|out| out.is_finite() && *out > 0.0)
        {
            return None;
        }
        let [least, furthest] = Self::OUT;
        let out: Vec<f32> = out.iter().map(|n| n.clamp(least, furthest)).collect();
        let rows = out.chunks(spokes);
        let means = rows.map(|row| row.iter().sum::<f32>() / spokes as f32);
        let mut digest = Digest::new();
        digest.put(spokes);
        for n in &out {
            digest.number(*n);
        }
        Some(Arc::new(Self {
            stamp: digest.key(),
            spokes,
            means: means.collect(),
            most: out.iter().copied().fold(0.0, f32::max),
            out,
        }))
    }

    /// This with something added to each number, as far as it can be drawn.
    pub fn with(&self, more: impl Fn(usize) -> f32) -> Option<Arc<Self>> {
        let numbers = self.out.iter().enumerate();
        let numbers = numbers.map(|(i, out)| (out + more(i)).max(Self::OUT[0]));
        Self::new(numbers.collect(), self.spokes)
    }

    /// The same on the other side of the body: it goes around the other way.
    pub fn mirrored(&self) -> Option<Arc<Self>> {
        let spoke = |i: usize| {
            let (row, spoke) = (i / self.spokes, i % self.spokes);
            self.out[row * self.spokes + (self.spokes - spoke) % self.spokes]
        };
        Self::new((0..self.out.len()).map(spoke).collect(), self.spokes)
    }

    pub fn spokes(&self) -> usize {
        self.spokes
    }

    pub(crate) fn stamp(&self) -> Key {
        self.stamp
    }

    /// Row by row.
    pub fn numbers(&self) -> &[f32] {
        &self.out
    }

    pub fn means(&self) -> &[f32] {
        &self.means
    }

    /// How far out the skin is in the thinnest place of the first row.
    pub(crate) fn thinnest_start(&self) -> f32 {
        let first = &self.out[..self.spokes];
        first.iter().copied().fold(f32::INFINITY, f32::min)
    }

    /// No part of it is further out than this.
    pub fn most(&self) -> f32 {
        self.most
    }

    /// No part of the piece from here to there along the limb is further out than this.
    pub fn most_in(&self, span: [f32; 2]) -> f32 {
        let rows = self.means.len();
        let first = cell(span[0], rows).0.saturating_sub(1);
        let end = (cell(span[1], rows).0 + 3).min(rows);
        let out = &self.out[first * self.spokes..end * self.spokes];
        out.iter().copied().fold(0.0, f32::max)
    }

    /// How far out the skin is, `along` the limb from 0 to 1, in a direction in the bone's
    /// frame: side, along, front.
    pub fn at(&self, along: f32, n: Vec3) -> f32 {
        self.within(along, n, None)
    }

    /// The same where the cap is inside the next bone of the limb, unless `from` is `None`.
    /// That is how far from the bone the point is that this is for, on the same scale.
    pub(crate) fn within(&self, along: f32, n: Vec3, from: Option<f32>) -> f32 {
        let rows = self.means.len();
        let (row, across) = cell(along, rows);
        let around = (n.x.atan2(n.z) / TAU).rem_euclid(1.0) * self.spokes as f32;
        let first = (around as usize).min(self.spokes - 1);
        let down = weights(around - first as f32);
        // Nearly 1 for the first part of a cap, so that a cap within the next bone of the
        // limb stays below its skin.
        let off_axis = n.x * n.x + n.z * n.z;
        let level = off_axis * (2.0 - off_axis);
        let (mut value, mut beside) = (0.0, 0.0);
        for (i, share) in weights(across).into_iter().enumerate() {
            let row = (row + i).saturating_sub(1).min(rows - 1);
            let numbers = &self.out[row * self.spokes..][..self.spokes];
            let spoke = |j: usize| numbers[(first + self.spokes + j - 1) % self.spokes];
            let out: f32 = (0..4).map(|j| down[j] * spoke(j)).sum();
            value += share * (self.means[row] + (out - self.means[row]) * level);
            beside += share * out;
        }
        let Some(from) = from else {
            return value;
        };
        // Where the bone lies close to the skin, the mean is much further out than that. The
        // cap must not stand out of the skin that goes on straight from here. So the point also
        // is as far away as it is from that wall. Seen from the bone the wall would be far too
        // steep where it is close.
        value.min(beside + from * (1.0 - off_axis.sqrt()))
    }
}

/// How a bone with a [`Contour`] follows the smooth line through its limb at rest.
///
/// Its sections lean, so that the last one of a bone and the first one of the next lie on
/// each other. All of it is in the frame of the bone, so it stays when that turns.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Miter {
    /// How far the line goes to the side and to the front per unit along the bone, at its
    /// start and at its end.
    pub slopes: [Vec2; 2],
    /// How far the front of the limb leans along the bone.
    pub tip: f32,
    /// How long the bone is, relative to the one before it and the one after it. The rows
    /// of the contour lie that much closer together there, or further apart.
    pub paces: [f32; 2],
}

impl Default for Miter {
    fn default() -> Self {
        Self {
            slopes: [Vec2::ZERO; 2],
            tip: 0.0,
            paces: [1.0; 2],
        }
    }
}

impl Miter {
    /// The steepest slope. That is a limb with a right angle at the joint.
    const STEEPEST: f32 = 1.0;
    const ROUNDS: usize = 3;
    /// How much closer together two sections may get on the inside of a bend, relative to
    /// how far apart they are on the bone. They would cross at 1.
    const TIGHTEST: f32 = 0.75;

    /// For a bone along the unit vector `axis`, with the ways that the limb goes at its two
    /// ends and the front of the limb.
    pub fn new(axis: Vec3, ways: [Vec3; 2], front: Vec3) -> Self {
        let square = front.reject_from_normalized(axis);
        if square.length() <= 1e-3 * front.length() {
            return Self::default();
        }
        let tip = front.dot(axis) / square.length();
        let front = square.normalize();
        let side = axis.cross(front);
        let slopes = ways.map(|way| {
            let ahead = way.dot(axis).max(1e-3);
            Vec2::new(way.dot(side), way.dot(front)) / ahead
        });
        Self {
            slopes: slopes.map(|slope| slope.clamp_length_max(Self::STEEPEST)),
            tip,
            ..Self::default()
        }
    }

    /// Leans less where the limb is so wide that its sections would run into each other on
    /// the inside of a bend. `width` is how far out the skin goes, relative to the length of
    /// the bone.
    pub fn eased(self, width: f32) -> Self {
        let [a, b] = self.slopes;
        let tight = width * a.distance(b);
        let share = (Self::TIGHTEST / tight.max(1e-6)).min(1.0);
        Self {
            slopes: self.slopes.map(|slope| slope * share),
            ..self
        }
    }

    /// For flesh that is turned about the bone by these angles at its ends. Its sections turn
    /// along, or the last one of a bone and the first one of the next would no longer lie on
    /// each other. `width` is as in [`eased`](Self::eased).
    pub(crate) fn wrung(self, wring: [f32; 2], width: f32) -> Self {
        let [a, b] = self.slopes;
        let slopes = turned_ends(self.slopes, wring);
        let is_tighter = slopes[0].distance(slopes[1]) > a.distance(b);
        let wrung = Self { slopes, ..self };
        if is_tighter {
            wrung.eased(width)
        } else {
            wrung
        }
    }

    /// See [`paces`](Self::paces).
    pub fn paced(self, paces: [f32; 2]) -> Self {
        Self { paces, ..self }
    }

    /// Where a place past an end of the bone is along the limb, in lengths of the bone's
    /// own piece of it.
    pub(crate) fn along(&self, t: f32) -> f32 {
        let [before, after] = self.paces;
        if t < 0.0 {
            t * before
        } else if t > 1.0 {
            1.0 + (t - 1.0) * after
        } else {
            t
        }
    }

    pub(crate) fn is_straight(&self) -> bool {
        self.slopes == [Vec2::ZERO; 2]
    }

    /// How far the line is from the bone, for a bone of length 1.
    fn offset(&self, t: f32) -> Vec2 {
        let [a, b] = self.slopes;
        let s = 1.0 - t;
        a * (t * s * s) - b * (t * t * s)
    }

    /// No part of the line is further from the bone than this.
    pub(crate) fn most(&self) -> f32 {
        4.0 / 27.0 * self.slopes.iter().map(|slope| slope.length()).sum::<f32>()
    }

    /// The section that a point is on, from 0 to 1. The point is in the frame of the bone,
    /// relative to its length.
    pub(crate) fn section(&self, q: Vec3) -> f32 {
        let [a, b] = self.slopes;
        let off = Vec2::new(q.x, q.z);
        let mut t = q.y.clamp(0.0, 1.0);
        for _ in 0..Self::ROUNDS {
            let s = 1.0 - t;
            let lean = a.lerp(b, t);
            let away = off - self.offset(t);
            let gap = q.y - t + away.dot(lean);
            let rise = a * (s * (1.0 - 3.0 * t)) - b * (t * (2.0 - 3.0 * t));
            let slope = away.dot(b - a) - rise.dot(lean) - 1.0;
            t = (t - gap / slope.min(-0.25)).clamp(0.0, 1.0);
        }
        t
    }

    /// The side, the way along and the front of a section whose flesh is turned about the
    /// bone by this angle.
    pub(crate) fn frame(&self, t: f32, turned: f32) -> [Vec3; 3] {
        let [a, b] = self.slopes;
        let lean = a.lerp(b, t);
        let along = Vec3::new(lean.x, 1.0, lean.y).normalize();
        let (sin, cos) = turned.sin_cos();
        let front = Vec3::new(sin, self.tip, cos);
        let front = front
            .reject_from_normalized(along)
            .normalize_or(Vec3::new(sin, 0.0, cos));
        [along.cross(front), along, front]
    }

    /// The middle of a section, relative to the length of the bone.
    pub(crate) fn middle(&self, t: f32) -> Vec3 {
        let off = self.offset(t);
        Vec3::new(off.x, t, off.y)
    }
}

/// How a line leaves a bone at its two ends, once the flesh there is turned about the bone by
/// these angles.
pub(crate) fn turned_ends([a, b]: [Vec2; 2], [from, to]: [f32; 2]) -> [Vec2; 2] {
    let turned = |slope: Vec2, angle: f32| {
        let (sin, cos) = angle.sin_cos();
        Vec2::new(slope.x * cos + slope.y * sin, slope.y * cos - slope.x * sin)
    };
    [turned(a, from), turned(b, to)]
}

/// The piece of a [`Contour`] that a bone has, from where to where along the limb.
#[derive(Clone, Debug, PartialEq)]
pub struct Shaped {
    pub contour: Arc<Contour>,
    pub span: [f32; 2],
}

impl Shaped {
    /// Whether the bone before it has the piece right before this one.
    pub(crate) fn goes_on(&self) -> bool {
        self.span[0] > 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CrossSection, TaperedCapsule};

    #[test]
    fn a_level_form_is_that_far_out_everywhere() {
        let contour = Contour::new(vec![1.5; 5 * 8], 8).unwrap();
        for n in [Vec3::X, Vec3::Y, Vec3::NEG_Z, Vec3::ONE.normalize()] {
            assert!((contour.at(0.3, n) - 1.5).abs() < 1e-5);
        }
    }

    #[test]
    fn rows_go_from_the_front_over_the_side() {
        let row = [1.0, 1.0, 3.0, 1.0, 1.0, 1.0, 1.0, 1.0];
        let contour = Contour::new(row.repeat(3), 8).unwrap();
        assert!(contour.at(0.5, Vec3::X) > 2.0);
        for n in [Vec3::Z, Vec3::NEG_X, Vec3::NEG_Z] {
            assert!(contour.at(0.5, n) < 1.1);
        }
    }

    #[test]
    fn two_bones_of_a_limb_meet_without_a_step() {
        let numbers = (0..6 * 7).map(|i| 1.0 + 0.4 * (i as f32 * 1.7).sin());
        let contour = Contour::new(numbers.collect(), 7).unwrap();
        let bone = |a: f32, b: f32, span| {
            let round = [CrossSection::ROUND; 2];
            let contour = contour.clone();
            let (a, b) = (Vec3::Y * a, Vec3::Y * b);
            TaperedCapsule::curved(a, b, [0.2; 2], [0.0; 2], Vec3::Z, round)
                .shaped(Some(Shaped { contour, span }))
        };
        let bones = [bone(0.0, 1.0, [0.0, 0.5]), bone(1.0, 2.0, [0.5, 1.0])];
        for i in 0..20 {
            let n = Vec3::new((i as f32).sin(), 0.0, (i as f32).cos());
            let [a, b] = bones
                .each_ref()
                .map(|bone| bone.distance(Vec3::Y + n * 0.3));
            assert!((a.value - b.value).abs() < 1e-4, "{a:?} {b:?}");
        }
    }

    #[test]
    fn a_wide_bone_stays_inside_the_narrow_one_after_it() {
        let widths = [2.0, 2.0, 2.0, 1.6, 0.8, 0.4, 0.4];
        let contour = Contour::new(widths.iter().flat_map(|w| [*w; 6]).collect(), 6).unwrap();
        let bone = |a: f32, span| {
            let round = [CrossSection::ROUND; 2];
            let (a, b) = (Vec3::Y * a, Vec3::Y * (a + 1.0));
            let contour = contour.clone();
            TaperedCapsule::curved(a, b, [0.2; 2], [0.0; 2], Vec3::Z, round)
                .shaped(Some(Shaped { contour, span }))
        };
        let [wide, narrow] = [bone(0.0, [0.0, 0.5]), bone(1.0, [0.5, 1.0])];
        for i in 1..20 {
            // Out to the skin of the narrow one.
            let at = Vec3::Y * (1.0 + 0.02 * i as f32);
            let out = 0.2 * contour.at(0.5 * at.y, Vec3::X);
            let skin = at + Vec3::X * out;
            assert!(narrow.distance(skin).value.abs() < 1e-4);
            assert!(wide.distance(skin).value > -1e-4, "{at}");
        }
    }

    #[test]
    fn a_bone_close_to_the_skin_stays_inside_the_next_one() {
        // A back: flat behind the bone, and all of the belly in front of it.
        let row = [2.4, 2.0, 0.9, 0.3, 0.25, 0.3, 0.9, 2.0];
        let contour = Contour::new(row.repeat(5), 8).unwrap();
        let bone = |a: f32, span| {
            let round = [CrossSection::ROUND; 2];
            let (a, b) = (Vec3::Y * a, Vec3::Y * (a + 1.0));
            let contour = contour.clone();
            TaperedCapsule::curved(a, b, [0.2; 2], [0.0; 2], Vec3::Z, round)
                .shaped(Some(Shaped { contour, span }))
        };
        let [one, next] = [bone(0.0, [0.0, 0.5]), bone(1.0, [0.5, 1.0])];
        // Steps toward steep flesh are short, and then rays run out of them.
        let open = bone(0.0, [0.0, 1.0]);
        let [steep, before] = [&one, &open].map(|bone| bone.distance(Vec3::X).slope);
        assert!(steep < 1.05 * before, "{steep} instead of {before}");
        for i in 1..60 {
            for j in 0..32 {
                let around = j as f32 / 32.0 * TAU;
                let n = Vec3::new(around.sin(), 0.0, around.cos());
                let skin = Vec3::Y * (1.0 + 0.01 * i as f32) + n * 0.2 * contour.at(0.5, n);
                assert!(next.distance(skin).value.abs() < 1e-4);
                let above = one.distance(skin).value;
                assert!(above > -1e-4, "{above} at {skin}");
            }
        }
    }

    #[test]
    fn a_wide_limb_does_not_fold_over_itself_in_a_tight_bend() {
        let contour = Contour::new([1.8, 1.0, 1.7, 1.1, 1.6, 1.0].repeat(4), 6).unwrap();
        let ways = [Vec3::new(-0.6, 0.8, 0.0), Vec3::new(0.6, 0.8, 0.0)];
        let bone = |width| {
            let round = [CrossSection::ROUND; 2];
            let shape = Shaped {
                contour: contour.clone(),
                span: [0.3, 0.6],
            };
            TaperedCapsule::curved(
                Vec3::ZERO,
                Vec3::Y * 0.1,
                [0.1; 2],
                [0.0; 2],
                Vec3::Z,
                round,
            )
            .mitred(Miter::new(Vec3::Y, ways, Vec3::Z).eased(width))
            .shaped(Some(shape))
        };
        let folded = bone(0.0).slope_bound();
        let eased = bone(1.8).slope_bound();
        assert!(folded > 3.0 * eased, "{folded} {eased}");
        // One that is narrow leans all the way.
        let miter = Miter::new(Vec3::Y, ways, Vec3::Z);
        assert_eq!(miter.eased(0.3), miter);
    }

    #[test]
    fn a_bent_limb_is_smooth_across_its_joint() {
        let numbers = (0..6 * 7).map(|i| 1.0 + 0.3 * (i as f32 * 1.7).sin());
        let contour = Contour::new(numbers.collect(), 7).unwrap();
        let points = [
            Vec3::ZERO,
            Vec3::new(0.1, 0.5, 0.0),
            Vec3::new(0.0, 1.0, 0.2),
        ];
        let axes = [0, 1].map(|i| (points[i + 1] - points[i]).normalize());
        let way = (axes[0] + axes[1]).normalize();
        let front = Vec3::new(0.1, 0.2, 1.0);
        let bone = |i: usize, ways, span| {
            let round = [CrossSection::ROUND; 2];
            let contour = contour.clone();
            TaperedCapsule::curved(points[i], points[i + 1], [0.2; 2], [0.0; 2], front, round)
                .mitred(Miter::new(axes[i], ways, front))
                .shaped(Some(Shaped { contour, span }))
        };
        let bones = [
            bone(0, [axes[0], way], [0.0, 0.5]),
            bone(1, [way, axes[1]], [0.5, 1.0]),
        ];
        for i in 0..40 {
            let i = i as f32;
            let out = Vec3::new(i.sin(), (0.3 * i).sin(), i.cos());
            // On the section that both have at the joint.
            let p = points[1] + out.reject_from_normalized(way) * 0.3;
            let [a, b] = bones.each_ref().map(|bone| bone.distance(p).value);
            assert!((a - b).abs() < 1e-4, "{a} {b}");
            for bone in &bones {
                let p = points[1] + out * 0.35;
                let back = bone.point(bone.coords(p));
                assert!(back.distance(p) < 2e-3, "{back} {p}");
            }
        }
    }

    #[test]
    fn uneven_or_empty_numbers_are_no_form() {
        assert!(Contour::new(vec![1.0; 13], 6).is_none());
        assert!(Contour::new(vec![1.0; 6], 6).is_none());
        assert!(Contour::new(vec![0.0; 12], 6).is_none());
    }
}
