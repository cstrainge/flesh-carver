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

/// Quadratic polynomial smooth minimum.
///
/// Equals the smaller input once they differ by `softness` or more. Where they
/// are equal the result dips `softness / 4` below both, which is the flesh that
/// fills a joint. Its slope is an average of the input slopes, weighted by
/// `share`, so the larger of the two still holds.
pub fn smooth_min(a: Distance, b: Distance, softness: f32) -> Blend {
    let overlap = (softness - (a.value - b.value).abs()).max(0.0);
    let (dip, mix) = if overlap > 0.0 {
        (
            overlap * overlap / (4.0 * softness),
            overlap / (2.0 * softness),
        )
    } else {
        (0.0, 0.0)
    };
    Blend {
        distance: Distance {
            value: a.value.min(b.value) - dip,
            slope: a.slope.max(b.slope),
        },
        share: if b.value < a.value { 1.0 - mix } else { mix },
    }
}
