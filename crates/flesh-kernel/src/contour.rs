use std::{f32::consts::TAU, sync::Arc};

use glam::Vec3;

use crate::head::{cell, weights};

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
            || out.len() % spokes != 0
            || !within(out.len() / spokes, Self::ROWS)
            || !out.iter().all(|out| out.is_finite() && *out > 0.0)
        {
            return None;
        }
        let [least, furthest] = Self::OUT;
        let out: Vec<f32> = out.iter().map(|n| n.clamp(least, furthest)).collect();
        let rows = out.chunks(spokes);
        let means = rows.map(|row| row.iter().sum::<f32>() / spokes as f32);
        Some(Arc::new(Self {
            spokes,
            means: means.collect(),
            most: out.iter().copied().fold(0.0, f32::max),
            out,
        }))
    }

    pub fn spokes(&self) -> usize {
        self.spokes
    }

    /// Row by row.
    pub fn numbers(&self) -> &[f32] {
        &self.out
    }

    pub fn means(&self) -> &[f32] {
        &self.means
    }

    /// No part of it is further out than this.
    pub fn most(&self) -> f32 {
        self.most
    }

    /// How far out the skin is, `along` the limb from 0 to 1, in a direction in the bone's
    /// frame: side, along, front.
    pub fn at(&self, along: f32, n: Vec3) -> f32 {
        let rows = self.means.len();
        let (row, across) = cell(along, rows);
        let around = (n.x.atan2(n.z) / TAU).rem_euclid(1.0) * self.spokes as f32;
        let first = (around as usize).min(self.spokes - 1);
        let down = weights(around - first as f32);
        let level = n.x * n.x + n.z * n.z;
        let mut value = 0.0;
        for (i, share) in weights(across).into_iter().enumerate() {
            let row = (row + i).saturating_sub(1).min(rows - 1);
            let numbers = &self.out[row * self.spokes..][..self.spokes];
            let spoke = |j: usize| numbers[(first + self.spokes + j - 1) % self.spokes];
            let out: f32 = (0..4).map(|j| down[j] * spoke(j)).sum();
            value += share * (self.means[row] + (out - self.means[row]) * level);
        }
        value
    }
}

/// The piece of a [`Contour`] that a bone has, from where to where along the limb.
#[derive(Clone, Debug, PartialEq)]
pub struct Shaped {
    pub contour: Arc<Contour>,
    pub span: [f32; 2],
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
    fn uneven_or_empty_numbers_are_no_form() {
        assert!(Contour::new(vec![1.0; 13], 6).is_none());
        assert!(Contour::new(vec![1.0; 6], 6).is_none());
        assert!(Contour::new(vec![0.0; 12], 6).is_none());
    }
}
