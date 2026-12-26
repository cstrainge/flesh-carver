use glam::Vec3;

/// How much of the bulge is left right in the crease, against its full height.
const CREASE: f32 = 0.3;
/// Brings the highest point of the profile to 1.
const PEAK: f32 = 2.0137;
/// The steepest the profile gets across the crease, for a fold of width 1.
const STEEPEST: f32 = 1.0;
/// The steepest the falloff gets, for a fold of radius 1.
const FALLOFF: f32 = 1.54;

/// Flesh pushed out of the way where a joint folds shut, or where two limbs touch.
///
/// The two sides press against each other in a plane. What they squeeze out rises in a
/// roll on each side of the crease, all the way around.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fold {
    /// The middle of the patch where the sides touch.
    pub center: Vec3,
    /// From there to either end of the patch, if it is long.
    pub along: Vec3,
    /// How far from there flesh still gives way.
    pub radius: f32,
    /// Unit direction square to the plane where the sides touch.
    pub normal: Vec3,
    /// How far out the rolls stand.
    pub height: f32,
    /// How far from the crease they are highest, more or less.
    pub width: f32,
}

impl Fold {
    /// How far the surface is pushed out at `p`.
    pub fn relief(&self, p: Vec3) -> f32 {
        let from = self.away(p);
        let near = 1.0 - from.length_squared() / (self.radius * self.radius);
        if near <= 0.0 {
            return 0.0;
        }
        let across = from.dot(self.normal) / self.width;
        let q = across * across;
        self.height * PEAK * (CREASE + q) * (-q).exp() * near * near
    }

    /// The most that the relief changes per unit travelled.
    pub fn slope(&self) -> f32 {
        self.height * (STEEPEST / self.width + FALLOFF / self.radius)
    }

    /// From the nearest place on the line through the patch to `p`.
    fn away(&self, p: Vec3) -> Vec3 {
        let from = p - self.center;
        let along = self.along;
        let t = from.dot(along) / along.length_squared().max(1e-20);
        from - along * t.clamp(-1.0, 1.0)
    }

    /// How far from the center it can push anything.
    pub fn reach(&self) -> f32 {
        self.radius + self.along.length()
    }

    pub(crate) fn touches(&self, other: &Self) -> bool {
        self.center.distance(other.center) < self.reach() + other.reach()
    }
}
