use std::f32::consts::{PI, TAU};

use glam::Vec3;

use crate::CrossSection;

/// Headroom on the sampled slope bound. See [`TaperedCapsule::slope_bound`].
const SLOPE_MARGIN: f32 = 1.05;

/// A capsule whose radius runs from `r0` to `r1` and whose cross-section can
/// change along its length.
///
/// With round sections this is the exact distance to the convex hull of the two
/// end spheres. Shaped sections push the surface in and out along rays from the
/// bone, which still has the exact surface but only approximates distance away
/// from it. Dividing by [`slope_bound`](Self::slope_bound) gives a value that is
/// safe to step by from outside.
#[derive(Clone, Copy, Debug)]
pub struct TaperedCapsule {
    start: Vec3,
    side: Vec3,
    axis: Vec3,
    front: Vec3,
    /// Zero when the capsule is a single sphere.
    inv_length: f32,
    /// How far the closest sphere slides along the bone per unit of distance
    /// from it. Zero without taper.
    lean: f32,
    r0: f32,
    r1: f32,
    sections: [CrossSection; 2],
    slope_bound: f32,
}

impl TaperedCapsule {
    /// `front` picks which way the section's front faces. Only the part of it
    /// perpendicular to the bone counts.
    ///
    /// If one end sphere swallows the other, the result is the larger sphere.
    pub fn new(
        start: Vec3,
        end: Vec3,
        r0: f32,
        r1: f32,
        front: Vec3,
        sections: [CrossSection; 2],
    ) -> Self {
        let bone = end - start;
        let length = bone.length();
        let axis = bone.try_normalize().unwrap_or(Vec3::Y);
        let front = front
            .reject_from_normalized(axis)
            .try_normalize()
            .unwrap_or_else(|| axis.any_orthonormal_vector());
        let side = axis.cross(front);

        let taper = (r1 - r0) / length;
        let mut capsule = if length > 0.0 && taper.abs() < 0.999 {
            Self {
                start,
                side,
                axis,
                front,
                inv_length: 1.0 / length,
                lean: taper / (1.0 - taper * taper).sqrt(),
                r0,
                r1,
                sections,
                slope_bound: 1.0,
            }
        } else {
            let (center, radius, section) = if r0 > r1 {
                (start, r0, sections[0])
            } else {
                (end, r1, sections[1])
            };
            Self {
                start: center,
                side,
                axis,
                front,
                inv_length: 0.0,
                lean: 0.0,
                r0: radius,
                r1: radius,
                sections: [section; 2],
                slope_bound: 1.0,
            }
        };
        if sections != [CrossSection::ROUND; 2] {
            capsule.slope_bound = capsule.sample_slope() * SLOPE_MARGIN;
        }
        capsule
    }

    pub fn sphere(center: Vec3, radius: f32) -> Self {
        let round = [CrossSection::ROUND; 2];
        Self::new(center, center, radius, radius, Vec3::Z, round)
    }

    /// Signed distance estimate: negative inside, zero on the surface.
    pub fn distance(&self, p: Vec3) -> f32 {
        let (t, q) = self.project(p);
        let away = q.length();
        let n = if away > 0.0 { q / away } else { Vec3::Z };
        away - self.radius(t)
            * CrossSection::between(self.sections[0], self.sections[1], t).reach(n)
    }

    /// Steepest slope of [`distance`](Self::distance) outside the surface.
    ///
    /// Exactly 1 for round sections. For shaped ones it is measured on the
    /// surface, where the slope peaks, and padded by 5%, so it is a well-tested
    /// estimate and not a proof.
    pub fn slope_bound(&self) -> f32 {
        self.slope_bound
    }

    pub fn start(&self) -> Vec3 {
        self.start
    }

    /// Unit vectors for the section's side, the bone's direction, and the
    /// section's front.
    pub fn frame(&self) -> [Vec3; 3] {
        [self.side, self.axis, self.front]
    }

    pub fn inv_length(&self) -> f32 {
        self.inv_length
    }

    pub fn lean(&self) -> f32 {
        self.lean
    }

    pub fn radii(&self) -> [f32; 2] {
        [self.r0, self.r1]
    }

    pub fn sections(&self) -> [CrossSection; 2] {
        self.sections
    }

    pub fn end(&self) -> Vec3 {
        self.start + self.axis * self.length()
    }

    /// Radius of a sphere at each end that is sure to contain the flesh there.
    pub(crate) fn outer_radius(&self) -> f32 {
        // The section between two ends never reaches further than the wider of
        // the extreme aspects with the strongest pinch.
        let [a, b] = self.sections;
        let pinch = a.pinch.max(b.pinch);
        let widest = |s: CrossSection| CrossSection { pinch, ..s }.max_reach();
        self.r0.max(self.r1) * widest(a).max(widest(b))
    }

    fn length(&self) -> f32 {
        if self.inv_length > 0.0 {
            1.0 / self.inv_length
        } else {
            0.0
        }
    }

    fn radius(&self, t: f32) -> f32 {
        self.r0 + (self.r1 - self.r0) * t
    }

    /// Position along the bone of the sphere closest to `p`, and `p` relative to
    /// that sphere's center in the bone's frame.
    fn project(&self, p: Vec3) -> (f32, Vec3) {
        let d = p - self.start;
        let (x, y, z) = (d.dot(self.side), d.dot(self.axis), d.dot(self.front));
        let off_axis = (x * x + z * z).sqrt();
        let t = ((y + off_axis * self.lean) * self.inv_length).clamp(0.0, 1.0);
        (t, Vec3::new(x, y - t * self.length(), z))
    }

    fn sample_slope(&self) -> f32 {
        const RINGS: usize = 24;
        const SPOKES: usize = 96;
        const CAP_RINGS: usize = 12;

        let mut steepest = 1.0f32;
        let mut visit = |t: f32, tilt: f32| {
            let section = CrossSection::between(self.sections[0], self.sections[1], t);
            for spoke in 0..SPOKES {
                let angle = TAU * spoke as f32 / SPOKES as f32;
                let n = Vec3::new(
                    angle.sin() * tilt.cos(),
                    tilt.sin(),
                    angle.cos() * tilt.cos(),
                );
                let q = n * self.radius(t) * section.reach(n);
                let p = self.start
                    + self.axis * (t * self.length() + q.y)
                    + self.side * q.x
                    + self.front * q.z;
                steepest = steepest.max(self.slope_at(p));
            }
        };
        // On the body the closest sphere is seen at a fixed tilt set by the taper.
        let body_tilt = -self.lean.atan();
        for ring in 0..=RINGS {
            visit(ring as f32 / RINGS as f32, body_tilt);
        }
        for ring in 0..=CAP_RINGS {
            let tilt = PI * (ring as f32 / CAP_RINGS as f32 - 0.5);
            visit(if tilt < body_tilt { 0.0 } else { 1.0 }, tilt);
        }
        steepest
    }

    fn slope_at(&self, p: Vec3) -> f32 {
        let h = self.r0.max(self.r1) * 2e-3;
        let along = |e: Vec3| self.distance(p + e * h) - self.distance(p - e * h);
        Vec3::new(along(Vec3::X), along(Vec3::Y), along(Vec3::Z)).length() / (2.0 * h)
    }
}
