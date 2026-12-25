use glam::Vec3;

use crate::{TaperedCapsule, smooth_min};

/// One capsule, and how softly it melts into everything before it.
#[derive(Clone, Copy, Debug)]
pub struct Part {
    pub capsule: TaperedCapsule,
    pub softness: f32,
}

/// A whole creature as one distance function.
#[derive(Clone, Debug)]
pub struct Field {
    parts: Vec<Part>,
    slope_bound: f32,
    center: Vec3,
    radius: f32,
}

impl Field {
    /// Parts blend in order, so the order affects the surface wherever three or
    /// more of them meet.
    ///
    /// # Panics
    ///
    /// If `parts` is empty.
    pub fn new(parts: Vec<Part>) -> Self {
        assert!(!parts.is_empty(), "a field needs at least one part");
        let ends = || {
            parts
                .iter()
                .flat_map(|part| [part.capsule.start(), part.capsule.end()])
        };
        let low = ends().fold(Vec3::INFINITY, Vec3::min);
        let high = ends().fold(Vec3::NEG_INFINITY, Vec3::max);
        let center = (low + high) * 0.5;
        // Each blend can push the surface out by at most a quarter of its softness.
        let swell: f32 = parts.iter().map(|part| part.softness * 0.25).sum();
        let radius = parts
            .iter()
            .map(|part| {
                let c = &part.capsule;
                let far = c.start().distance(center).max(c.end().distance(center));
                far + c.outer_radius()
            })
            .fold(0.0, f32::max)
            + swell;
        let slope_bound = parts
            .iter()
            .map(|part| part.capsule.slope_bound())
            .fold(1.0, f32::max);
        Self {
            parts,
            slope_bound,
            center,
            radius,
        }
    }

    /// Signed distance estimate: negative inside, zero on the surface.
    ///
    /// Divide by [`slope_bound`](Self::slope_bound) for a safe marching step.
    pub fn distance(&self, p: Vec3) -> f32 {
        let (first, rest) = self.parts.split_first().expect("checked in new");
        rest.iter().fold(first.capsule.distance(p), |d, part| {
            smooth_min(d, part.capsule.distance(p), part.softness)
        })
    }

    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    pub fn slope_bound(&self) -> f32 {
        self.slope_bound
    }

    /// Center and radius of a sphere that contains the whole surface.
    pub fn bounding_sphere(&self) -> (Vec3, f32) {
        (self.center, self.radius)
    }
}
