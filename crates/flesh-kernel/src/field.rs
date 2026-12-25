use std::{fmt::Debug, sync::Arc};

use glam::Vec3;

use crate::{Blend, Distance, Fold, TaperedCapsule, distance::BLEND_SLOPE, smooth_min};

/// Sculpted relief that sits on top of the smooth flesh.
pub trait Detail: Debug + Send + Sync {
    /// How far the surface is raised at `p`. Negative values carve.
    fn relief(&self, p: Vec3) -> f32;
    /// The most that relief changes per unit travelled.
    fn slope(&self) -> f32;
    /// The highest that relief gets, or zero if it only carves.
    fn max_relief(&self) -> f32;
}

/// One bone's flesh.
#[derive(Clone, Debug)]
pub struct Part {
    /// Survives reordering and edits, so saved work should refer to this and
    /// never to a position in a list.
    pub name: Arc<str>,
    /// The bone as it was modeled.
    pub rest: TaperedCapsule,
    /// The bone where it is now.
    pub posed: TaperedCapsule,
    /// How broadly it melts into the bones before it, in the crook where it
    /// leaves its joint.
    pub softness: f32,
    /// Sculpting that belongs to this bone alone, in the space of `rest`. It
    /// stays valid however the bone moves or stretches.
    pub detail: Option<Arc<dyn Detail>>,
    /// Whether this is a muscle that lies on a bone. Skin slides over it, so it
    /// has no share in [`Field::weights`].
    pub is_muscle: bool,
}

impl Part {
    /// Where a point near the posed bone was when the bone was at rest.
    pub fn to_rest(&self, p: Vec3) -> Vec3 {
        self.rest.point(self.posed.coords(p))
    }

    /// Where a point near the resting bone is now.
    pub fn to_posed(&self, p: Vec3) -> Vec3 {
        self.posed.point(self.rest.coords(p))
    }

    /// Distance to this bone alone, with its detail.
    pub fn distance(&self, p: Vec3) -> Distance {
        let mut value = self.posed.distance(p).value;
        if let Some(detail) = &self.detail {
            value -= detail.relief(self.to_rest(p));
        }
        Distance {
            value,
            slope: self.slope(),
        }
    }

    /// Adds this bone to the flesh it grows from.
    fn melt_into(&self, flesh: Distance, p: Vec3, softness: f32) -> Blend {
        let ball = self.posed.start_ball(p);
        smooth_min(flesh, self.distance(p), softness, ball)
    }

    fn slope(&self) -> f32 {
        let base = self.posed.slope_bound();
        match &self.detail {
            Some(detail) => base + detail.slope() * self.rest_slope(),
            None => base,
        }
    }

    /// The most that [`to_rest`](Self::to_rest) spreads nearby points apart:
    /// along the bone where it is squashed, around it where it is thinned, over
    /// the caps where the taper shifts, and more where the section is not round.
    fn rest_slope(&self) -> f32 {
        let ratio = |rest: f32, posed: f32| if posed > 0.0 { rest / posed } else { 1.0 };
        let [r0, r1] = self.rest.radii();
        let [p0, p1] = self.posed.radii();
        let spread = ratio(self.rest.length(), self.posed.length())
            .max(ratio(r0, p0))
            .max(ratio(r1, p1))
            .max(1.0);
        let [rest_caps, posed_caps] = [self.rest, self.posed].map(|c| c.cap_spans());
        let fan = ratio(rest_caps[0], posed_caps[0]).max(ratio(rest_caps[1], posed_caps[1]));
        spread * fan.max(1.0) * self.rest.slope_bound() * self.posed.slope_bound()
    }

    fn max_relief(&self) -> f32 {
        max_relief(self.detail.as_ref())
    }
}

/// A whole creature as one distance function.
#[derive(Clone, Debug)]
pub struct Field {
    parts: Vec<Part>,
    /// One for each part, of the bones that fold against the one before them.
    folds: Vec<Option<Fold>>,
    joint_detail: Option<Arc<dyn Detail>>,
    flesh_slope: f32,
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
        let mut field = Self {
            folds: vec![None; parts.len()],
            parts,
            joint_detail: None,
            flesh_slope: 1.0,
            slope_bound: 1.0,
            center: Vec3::ZERO,
            radius: 0.0,
        };
        field.measure();
        field
    }

    /// Replaces the places where bones squeeze flesh against the one before them, in
    /// posed space. There is one for each part.
    pub(crate) fn set_folds(&mut self, folds: Vec<Option<Fold>>) {
        debug_assert_eq!(folds.len(), self.parts.len());
        self.folds = folds;
        self.measure();
    }

    /// Where flesh is squeezed out, for each of the [`parts`](Self::parts).
    pub fn folds(&self) -> &[Option<Fold>] {
        &self.folds
    }

    /// Replaces the sculpting that spans joints. It works in posed space, after
    /// the bones have blended, so it must be rebuilt whenever its joints move.
    pub fn set_joint_detail(&mut self, detail: Option<Arc<dyn Detail>>) {
        self.joint_detail = detail;
        self.measure();
    }

    fn measure(&mut self) {
        let spheres = || self.parts.iter().map(|part| part.posed.bounding_sphere());
        let low = spheres().fold(Vec3::INFINITY, |low, (c, r)| low.min(c - r));
        let high = spheres().fold(Vec3::NEG_INFINITY, |high, (c, r)| high.max(c + r));
        let center = (low + high) * 0.5;
        // Each blend can push the surface out by at most a quarter of its softness.
        let swell: f32 = self.parts.iter().map(|part| part.softness * 0.25).sum();
        let reach = self
            .parts
            .iter()
            .map(|part| {
                let c = &part.posed;
                let (_, sphere) = c.bounding_sphere();
                let flesh = sphere - 0.5 * c.length();
                c.start().distance(center).max(c.end().distance(center)) + flesh + part.max_relief()
            })
            .fold(0.0, f32::max);
        let mut steepest = self.parts.iter().map(Part::slope).fold(1.0, f32::max);
        if self.parts[1..].iter().any(|part| part.softness > 0.0) {
            steepest *= BLEND_SLOPE;
        }

        let joint_detail = self.joint_detail.as_ref();
        self.center = center;
        let rolls = self.fold_height();
        self.radius = reach + swell + rolls + max_relief(joint_detail);
        self.flesh_slope = steepest;
        self.slope_bound = steepest
            + self.most_from_folds(Fold::slope)
            + joint_detail.map_or(0.0, |detail| detail.slope());
    }

    /// The largest sum of `value` that folds can add up to in one place.
    fn most_from_folds(&self, value: impl Fn(&Fold) -> f32) -> f32 {
        let around = |fold: &Fold| {
            let near = self
                .folds
                .iter()
                .flatten()
                .filter(|other| fold.touches(other));
            near.map(&value).sum()
        };
        self.folds.iter().flatten().map(around).fold(0.0, f32::max)
    }

    pub fn distance(&self, p: Vec3) -> Distance {
        let mut total = self.blend(self.parts.iter(), p, 0.0, |_, _| {});
        total.value -= self
            .folds
            .iter()
            .flatten()
            .map(|fold| fold.relief(p))
            .sum::<f32>();
        if let Some(detail) = &self.joint_detail {
            total.value -= detail.relief(p);
        }
        // Skipped bones count too: a step from here may end up next to one.
        total.slope = self.slope_bound;
        total
    }

    /// Each bone's share of the flesh at `p`, in blend order. Bones without a
    /// share are left out, and the shares add up to 1. Muscles are passed over, as
    /// if there were only bones.
    ///
    /// `width` widens joints that are crisper than it. Zero gives the shares of
    /// the surface itself. Anything that must stretch smoothly over a joint, such
    /// as a stroke, needs at least twice the bone's radius.
    pub fn weights(&self, p: Vec3, width: f32) -> Vec<(&Part, f32)> {
        let mut weights = Vec::new();
        let mut bones = self.parts.iter().filter(|part| !part.is_muscle).peekable();
        if bones.peek().is_none() {
            return weights;
        }
        self.blend(bones, p, width, |part, share| {
            for (_, weight) in &mut weights {
                *weight *= 1.0 - share;
            }
            weights.push((part, share));
        });
        weights.retain(|(_, weight)| *weight > 0.0);
        weights
    }

    /// Blends the bones around `p`, reporting each one's share as it joins.
    fn blend<'a>(
        &self,
        mut parts: impl Iterator<Item = &'a Part>,
        p: Vec3,
        width: f32,
        mut joined: impl FnMut(&'a Part, f32),
    ) -> Distance {
        let first = parts.next().expect("checked by the caller");
        let mut total = first.distance(p);
        joined(first, 1.0);
        for part in parts {
            let softness = part.softness.max(width);
            // A bone this far beyond the flesh so far cannot change the blend.
            // Comparing with the running result keeps skipping exact. Comparing
            // with the nearest bone overall would drop bones that still matter
            // to a blend further down the chain.
            let (center, radius) = part.posed.bounding_sphere();
            let nearest = p.distance(center) - radius - part.max_relief();
            if nearest >= total.value + softness {
                continue;
            }
            let blend = part.melt_into(total, p, softness);
            total = blend.distance;
            joined(part, blend.share);
        }
        total
    }

    /// Where a ray first meets the surface. `ray` must have unit length.
    pub fn raycast(&self, origin: Vec3, ray: Vec3) -> Option<Vec3> {
        let from_center = origin - self.center;
        let middle = -from_center.dot(ray);
        let half = middle * middle - from_center.length_squared() + self.radius * self.radius;
        if half <= 0.0 {
            return None;
        }
        let end = middle + half.sqrt();
        let mut t = (middle - half.sqrt()).max(0.0);
        for _ in 0..512 {
            if t >= end {
                return None;
            }
            let p = origin + ray * t;
            let distance = self.distance(p);
            if distance.value < 5e-5 {
                return Some(p);
            }
            t += distance.step();
        }
        None
    }

    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    pub fn part(&self, name: &str) -> Option<&Part> {
        self.parts.iter().find(|part| &*part.name == name)
    }

    /// Replaces one bone's own sculpting. Returns false if there is no such bone.
    pub fn set_detail(&mut self, name: &str, detail: Option<Arc<dyn Detail>>) -> bool {
        let Some(part) = self.parts.iter_mut().find(|part| &*part.name == name) else {
            return false;
        };
        part.detail = detail;
        self.measure();
        true
    }

    /// The most that folds push the flesh out in one place.
    pub fn fold_height(&self) -> f32 {
        self.most_from_folds(|fold| fold.height)
    }

    /// The slope away from any [`Fold`], without detail that spans joints.
    pub fn flesh_slope(&self) -> f32 {
        self.flesh_slope
    }

    /// The slope that [`distance`](Self::distance) reports everywhere.
    pub fn slope_bound(&self) -> f32 {
        self.slope_bound
    }

    /// Center and radius of a sphere that contains the whole surface.
    pub fn bounding_sphere(&self) -> (Vec3, f32) {
        (self.center, self.radius)
    }
}

fn max_relief(detail: Option<&Arc<dyn Detail>>) -> f32 {
    detail.map_or(0.0, |detail| detail.max_relief().max(0.0))
}
