//! The color of thick fur on the skin under it, so that gaps between strips of it don't show.

use std::collections::HashMap;

use flesh_kernel::Vec3;

/// How much of the skin fur has to cover to color it, and where it does so fully. Thin fur has
/// skin between its hairs that anyone can see.
const COVERS: [f32; 2] = [0.35, 0.9];
/// It is darker down there.
const DEEP: f32 = 0.85;

/// Where fur lies and in what color, in cubes.
#[derive(Clone, Debug, Default)]
pub struct Undercoat {
    size: f32,
    /// The sum of the colors at the corners of all cubes, and how much fur they are from.
    corners: HashMap<[i32; 3], (Vec3, f32)>,
}

impl Undercoat {
    /// `size` is that of the cubes, about as large as a lock is wide.
    pub fn new(size: f32) -> Self {
        Self {
            size: size.max(1e-6),
            corners: HashMap::new(),
        }
    }

    /// Adds a piece of fur with a linear color that covers so much skin.
    pub fn add(&mut self, at: Vec3, color: Vec3, area: f32) {
        let share = area / (self.size * self.size);
        for (corner, part) in corners(at / self.size) {
            let there = self.corners.entry(corner).or_default();
            there.0 += color * (part * share);
            there.1 += part * share;
        }
    }

    pub fn is_blank(&self) -> bool {
        self.corners.is_empty()
    }

    /// The linear color of the fur over a place on the skin, and how much of that it hides.
    pub fn over(&self, at: Vec3) -> Option<(Vec3, f32)> {
        // Without fur there is no size to divide by either.
        if self.corners.is_empty() {
            return None;
        }
        let mut sum = (Vec3::ZERO, 0.0);
        for (corner, part) in corners(at / self.size) {
            if let Some((color, much)) = self.corners.get(&corner) {
                sum.0 += *color * part;
                sum.1 += much * part;
            }
        }
        let (color, much) = sum;
        let t = ((much - COVERS[0]) / (COVERS[1] - COVERS[0])).clamp(0.0, 1.0);
        (t > 0.0).then(|| (color / much * DEEP, t * t * (3.0 - 2.0 * t)))
    }
}

/// The corners of the cube around a place, and how much each counts there.
fn corners(at: Vec3) -> impl Iterator<Item = ([i32; 3], f32)> {
    let low = at.floor();
    let part = at - low;
    (0..8).map(move |i| {
        let is_high = [0, 1, 2].map(|axis| i >> axis & 1 == 1);
        let count = |axis: usize| low[axis] as i32 + i32::from(is_high[axis]);
        let share = |axis: usize| match is_high[axis] {
            true => part[axis],
            false => 1.0 - part[axis],
        };
        (
            [count(0), count(1), count(2)],
            share(0) * share(1) * share(2),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bare_skin_has_none() {
        assert!(Undercoat::default().over(Vec3::ONE).is_none());
    }

    #[test]
    fn only_thick_fur_colors_the_skin_and_only_there() {
        let color = Vec3::new(0.5, 0.2, 0.1);
        let patch = |share: f32| {
            let mut coat = Undercoat::new(0.01);
            for i in 0..400 {
                let at = Vec3::new((i % 20) as f32, 0.0, (i / 20) as f32) * 0.005;
                coat.add(at, color, share * 0.005 * 0.005);
            }
            coat
        };
        let middle = Vec3::new(0.05, 0.0, 0.05);
        let (under, hides) = patch(2.0).over(middle).unwrap();
        assert!(hides > 0.99 && under.distance(DEEP * color) < 1e-4);
        assert!(patch(0.2).over(middle).is_none());
        assert!(patch(2.0).over(middle + 0.1 * Vec3::X).is_none());
        assert!(patch(2.0).over(middle + 0.03 * Vec3::Y).is_none());
    }
}
