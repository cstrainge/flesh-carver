/// A signed distance, and how far it can be trusted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Distance {
    /// Negative inside, zero on the surface.
    pub value: f32,
    /// The most that `value` can change per unit travelled outside the surface.
    /// An exact distance has a slope of 1.
    pub slope: f32,
}

impl Distance {
    /// How far a ray can safely move from here.
    pub fn step(self) -> f32 {
        self.value / self.slope
    }
}

/// Two shapes melted together.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blend {
    pub distance: Distance,
    /// How much of the result belongs to the second shape, from 0 to 1. The first
    /// shape has the rest.
    pub share: f32,
}

/// The [`seam`] that leaves all of the softness.
const CROOK_DEPTH: f32 = 0.5;
/// Softness that is left where there is no crook, also as a fraction. Bones whose
/// sections do not quite match at a joint would show a seam without it. It costs
/// a swelling of a twentieth of the softness.
const SEAM: f32 = 0.02;
/// The same between two bones of a limb with one [`Contour`](crate::Contour), which match at
/// their joint. A little is left, or the blend would start with a kink.
const NO_SEAM: f32 = 1e-4;
/// The same where a bone roots on the side of another. As much softness as in any crook,
/// so that the skin has no ring where the joint is right below it.
pub(crate) const FULL_SEAM: f32 = CROOK_DEPTH;
/// Stands in for the distance to the joint where two shapes share none, as with a
/// muscle that lies on a bone. All of what is between them counts as a crook.
pub(crate) const NO_BALL: f32 = 1e6;
/// Upper bound on how much steeper a blend can be than its inputs. The steepest
/// found at 1.5 million random points around random joints was 1.12.
pub(crate) const BLEND_SLOPE: f32 = 1.25;

/// Melts bone `b` into the flesh `a` it grows from.
///
/// This is the quadratic polynomial smooth minimum, except that it mostly fills
/// crooks. `ball` is the distance to the joint that both shapes contain. A plain
/// smooth minimum would count that shared ball twice and swell every joint, even
/// along a straight limb. In the crook of a bend or a fork both bones are nearer
/// than the ball, and there the blend adds flesh, up to a quarter of
/// `softness`. It works by narrowing the softness, not by scaling the result,
/// because a scaled blend would leave a crease where the bones meet.
///
/// `share` ignores the ball, so ownership still passes smoothly from bone to
/// bone along a straight limb.
pub fn smooth_min(a: Distance, b: Distance, softness: f32, ball: f32) -> Blend {
    melt(a, b, softness, ball, SEAM)
}

/// How much softness is left without a crook, between two bones that match or do not.
pub(crate) fn seam(is_match: bool) -> f32 {
    if is_match { NO_SEAM } else { SEAM }
}

/// [`smooth_min`] with another [`seam`].
pub(crate) fn melt(a: Distance, b: Distance, softness: f32, ball: f32, seam: f32) -> Blend {
    let gap = (a.value - b.value).abs();
    let (mut dip, mut mix) = (0.0, 0.0);
    if gap < softness {
        let (past_a, past_b) = ((ball - a.value).max(0.0), (ball - b.value).max(0.0));
        // Softness of a round fillet that just fits between the two sides of the bend, however
        // slight that is. It is the same all across the crook, and ends where that does. More
        // would be cut off there, which shows as a ridge with a groove beside it.
        let fit = past_a + past_b + 2.0 * (past_a * past_b).sqrt();
        let full = fit * fit / (fit * fit + softness * softness);
        let left = seam / CROOK_DEPTH;
        let reach = softness * (left + (1.0 - left) * full).sqrt();
        let overlap = (reach - gap).max(0.0);
        dip = overlap * overlap / (4.0 * reach);
        mix = (softness - gap) / (2.0 * softness);
    }
    let steeper = if softness > 0.0 { BLEND_SLOPE } else { 1.0 };
    Blend {
        distance: Distance {
            value: a.value.min(b.value) - dip,
            slope: a.slope.max(b.slope) * steeper,
        },
        share: if b.value < a.value { 1.0 - mix } else { mix },
    }
}
