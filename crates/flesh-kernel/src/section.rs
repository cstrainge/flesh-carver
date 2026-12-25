use glam::Vec3;

/// Cross-section of a bone at one end. The two ends blend along the bone.
///
/// Directions are in the bone's own frame: x is its side, y runs along it, and
/// z is its front.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CrossSection {
    /// Width over depth. The section keeps its area, so a radius still means
    /// roughly the same amount of flesh. 1 is round.
    pub aspect: f32,
    /// 0 is round, 1 is a rounded triangle with its ridge on the front. 1 is
    /// also the most triangular a round section gets before its sides cave in.
    pub pinch: f32,
    /// 0 leaves the section alone, 1 presses front and back flat, to about a
    /// fifth of the original depth.
    pub flatten: f32,
}

/// Strongest `cos(3 * angle)` ripple that leaves a circle convex: `1 / (3^2 - 1)`.
const PINCH_DEPTH: f32 = 0.125;
/// Inverse of the depth that is left when `flatten` is 1.
const FLATTEN_PRESS: f32 = 5.0;

impl CrossSection {
    pub const ROUND: Self = Self {
        aspect: 1.0,
        pinch: 0.0,
        flatten: 0.0,
    };

    pub const fn new(aspect: f32, pinch: f32, flatten: f32) -> Self {
        Self {
            aspect,
            pinch,
            flatten,
        }
    }

    /// The section at `t`. Eased, so the shape stops changing at each end and
    /// the surface has no crease where a bone's body meets its cap.
    pub(crate) fn between(start: Self, end: Self, t: f32) -> Self {
        let s = t * t * (3.0 - 2.0 * t);
        let mix = |a: f32, b: f32| a + (b - a) * s;
        Self {
            aspect: mix(start.aspect, end.aspect),
            pinch: mix(start.pinch, end.pinch),
            flatten: mix(start.flatten, end.flatten),
        }
    }

    /// Surface radius in the direction `n` (unit length), relative to a sphere.
    ///
    /// Taking a 3D direction instead of an angle keeps this smooth over the
    /// end caps, where an angle around the bone has no meaning.
    pub(crate) fn reach(&self, n: Vec3) -> f32 {
        let w = self.aspect.sqrt();
        let (x, z) = (n.x / w, n.z * w);
        let ellipse = x * x + n.y * n.y + z * z;
        let press = FLATTEN_PRESS * self.flatten * z;
        let press2 = press * press;
        let ridge = n.z * (n.z * n.z - 3.0 * n.x * n.x);
        (1.0 + PINCH_DEPTH * self.pinch * ridge)
            / (ellipse * ellipse + press2 * press2).sqrt().sqrt()
    }

    /// Upper bound of [`reach`](Self::reach) over every direction.
    pub(crate) fn max_reach(&self) -> f32 {
        let w = self.aspect.sqrt();
        w.max(1.0 / w) * (1.0 + PINCH_DEPTH * self.pinch)
    }

    pub(crate) fn is_valid(&self) -> bool {
        self.aspect.is_finite()
            && self.aspect > 0.0
            && (0.0..=1.0).contains(&self.pinch)
            && (0.0..=1.0).contains(&self.flatten)
    }
}

impl Default for CrossSection {
    fn default() -> Self {
        Self::ROUND
    }
}
