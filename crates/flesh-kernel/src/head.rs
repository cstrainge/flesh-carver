use std::sync::{Arc, LazyLock};

use glam::{Quat, Vec3};

use crate::Distance;

/// Headroom on the slope, which is measured on the surface and not proven.
const SLOPE_MARGIN: f32 = 1.05;
/// How blunt the ends of a head are. 2 is an ellipse, and more is boxier.
const BLUNT: f32 = 2.4;

/// The shape of a head as one skin, without seams between brow, cheek and jaw.
///
/// A line runs through the head from the back to the nose. The map holds how far the
/// skin is from that line, in every direction and all the way along, and is smooth both
/// ways. Everything is relative to the length of the head. Both sides are the same.
#[derive(Clone, Debug, PartialEq)]
pub struct HeadMap {
    /// Row by row from the back to the front. Each goes from the top to the bottom.
    radii: Vec<f32>,
    /// How much of the length rounds off at the back and at the nose.
    ends: [f32; 2],
    slope: f32,
    reach: f32,
}

impl HeadMap {
    pub const ROWS: usize = 64;
    pub const SPOKES: usize = 33;

    /// The head of a deer, measured on a real skull.
    pub fn deer() -> Arc<Self> {
        static DEER: LazyLock<Arc<HeadMap>> = LazyLock::new(|| {
            let bytes = include_bytes!("heads/deer.bin");
            let whole = bytes.as_chunks().0.iter().map(|b| u16::from_le_bytes(*b));
            let radii = whole.map(|whole| f32::from(whole) / f32::from(u16::MAX));
            Arc::new(HeadMap::new(radii.collect(), [0.164, 0.116]))
        });
        DEER.clone()
    }

    /// # Panics
    ///
    /// If there are not [`ROWS`](Self::ROWS) times [`SPOKES`](Self::SPOKES) radii, or
    /// not all of them and of the ends are above zero.
    pub fn new(radii: Vec<f32>, ends: [f32; 2]) -> Self {
        assert_eq!(radii.len(), Self::ROWS * Self::SPOKES);
        assert!(radii.iter().chain(&ends).all(|r| *r > 0.0));
        let widest = radii.iter().copied().fold(0.0, f32::max);
        let mut map = Self {
            radii,
            ends,
            slope: 1.0,
            reach: 0.5f32.hypot(widest),
        };
        map.slope = map.sample_slope() * SLOPE_MARGIN;
        map
    }

    pub fn radii(&self) -> &[f32] {
        &self.radii
    }

    pub fn ends(&self) -> [f32; 2] {
        self.ends
    }

    /// How far the skin is from the line, `along` it from 0 to 1 and `around` it from 0
    /// at the top to 1 at the bottom, before the ends round off.
    pub fn radius(&self, along: f32, around: f32) -> f32 {
        let (row, across) = cell(along, Self::ROWS);
        let (spoke, down) = cell(around, Self::SPOKES);
        let mut radius = 0.0;
        for (i, a) in weights(across).into_iter().enumerate() {
            let row = (row + i).saturating_sub(1).min(Self::ROWS - 1);
            for (j, b) in weights(down).into_iter().enumerate() {
                // What goes over the top or under the bottom comes back on the other side.
                let last = Self::SPOKES as isize - 1;
                let spoke = (spoke as isize + j as isize - 1).abs();
                let spoke = last - (last - spoke).abs();
                radius += a * b * self.radii[row * Self::SPOKES + spoke as usize];
            }
        }
        radius
    }

    /// Distance to the skin of a head of length 1. It runs along z from the origin, with
    /// y up.
    fn height(&self, q: Vec3) -> f32 {
        let away = q.x.hypot(q.y);
        let around = q.x.abs().atan2(q.y) / std::f32::consts::PI;
        let radius = self.radius(q.z, around);
        let [back, front] = self.ends;
        let end = if q.z < 0.5 { back } else { front };
        let past = (end - q.z.min(1.0 - q.z)) / end;
        if past <= 0.0 {
            return away - radius;
        }
        let share = away / radius;
        let deep = (share.powf(BLUNT) + past.powf(BLUNT)).powf(1.0 / BLUNT) - 1.0;
        // Straight ahead of the nose, the radius to the side says nothing.
        let [sideways, ahead] = [share * share, past * past];
        deep * (sideways * radius + ahead * end) / (sideways + ahead)
    }

    /// The point of the skin in a direction from the line, `along` it.
    fn point(&self, along: f32, around: f32) -> Vec3 {
        let [back, front] = self.ends;
        let past = ((back - along) / back)
            .max((along - 1.0 + front) / front)
            .clamp(0.0, 1.0);
        let radius = self.radius(along, around) * (1.0 - past.powf(BLUNT)).powf(1.0 / BLUNT);
        let (sin, cos) = (around * std::f32::consts::PI).sin_cos();
        Vec3::new(radius * sin, radius * cos, along)
    }

    fn sample_slope(&self) -> f32 {
        const ALONG: usize = 256;
        const AROUND: usize = 96;
        const H: f32 = 1e-3;
        // On the surface, and then further and further out.
        const OUT: [f32; 5] = [1.0, 1.1, 1.3, 1.8, 3.0];
        let middle = Vec3::Z * 0.5;
        let mut steepest = 1.0f32;
        for i in 0..=ALONG {
            for (j, out) in (0..=AROUND).flat_map(|j| OUT.map(|out| (j, out))) {
                let p = self.point(i as f32 / ALONG as f32, j as f32 / AROUND as f32);
                let p = middle + (p - middle) * out;
                let along = |e: Vec3| self.height(p + e * H) - self.height(p - e * H);
                let slope = Vec3::new(along(Vec3::X), along(Vec3::Y), along(Vec3::Z));
                steepest = steepest.max(slope.length() / (2.0 * H));
            }
        }
        steepest
    }
}

/// Which cell of a row of `count` numbers a place from 0 to 1 is in, and where in it.
fn cell(at: f32, count: usize) -> (usize, f32) {
    let at = at.clamp(0.0, 1.0) * (count - 1) as f32;
    let first = (at as usize).min(count - 2);
    (first, at - first as f32)
}

/// How much each of four numbers in a row counts between the middle two, for a curve
/// without kinks.
fn weights(t: f32) -> [f32; 4] {
    let s = 1.0 - t;
    [
        s * s * s,
        3.0 * t * t * t - 6.0 * t * t + 4.0,
        3.0 * s * s * s - 6.0 * s * s + 4.0,
        t * t * t,
    ]
    .map(|w| w / 6.0)
}

/// A head where it is now.
#[derive(Clone, Debug)]
pub struct PosedHead {
    pub map: Arc<HeadMap>,
    /// The back of the head.
    pub origin: Vec3,
    /// From the head's frame to the world. There, z points to the nose and y up.
    pub turn: Quat,
    pub length: f32,
}

impl PosedHead {
    pub fn distance(&self, p: Vec3) -> Distance {
        let q = self.turn.inverse() * (p - self.origin) / self.length;
        Distance {
            value: self.map.height(q) * self.length,
            slope: self.map.slope,
        }
    }

    /// Center and radius of a sphere around the whole head.
    pub fn bounding_sphere(&self) -> (Vec3, f32) {
        let middle = self.origin + self.turn * Vec3::Z * (0.5 * self.length);
        (middle, self.map.reach * self.length)
    }
}
