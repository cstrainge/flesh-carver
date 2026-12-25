use std::sync::Arc;

use glam::Vec3;

use crate::{Coords, Detail, Field, Part, TaperedCapsule};

/// How far a scar's relief reaches from its center line, in widths.
const REACH: f32 = 2.0;
/// Height of the swollen lips and depth of the wound between them, in widths.
const LIP: f32 = 0.2;
const DEPTH: f32 = 0.42;
/// Points at each end over which a scar thins out.
const TAPER: f32 = 6.0;
/// Links that share one bounding sphere.
const CHUNK: usize = 8;

/// A scar painted on a creature.
///
/// Every point remembers its place on the bones around it, so the scar follows
/// the flesh through any pose and stays in one piece across a joint.
#[derive(Clone, Debug)]
pub struct Scar {
    width: f32,
    points: Vec<Vec<Anchor>>,
}

/// One bone's say in where a point goes.
#[derive(Clone, Debug)]
pub struct Anchor {
    pub bone: Arc<str>,
    /// Where the bone puts the point.
    pub coords: Coords,
    /// How much this bone counts, next to the point's other anchors.
    pub weight: f32,
}

impl Scar {
    /// `width` runs from the center line to the crest of the lips.
    pub fn new(width: f32) -> Self {
        Self {
            width,
            points: Vec::new(),
        }
    }

    /// A scar that was painted before, from what [`points`](Self::points) gave.
    pub fn from_points(width: f32, points: Vec<Vec<Anchor>>) -> Self {
        Self { width, points }
    }

    pub fn width(&self) -> f32 {
        self.width
    }

    /// The bones that hold each point of the scar.
    pub fn points(&self) -> &[Vec<Anchor>] {
        &self.points
    }

    /// The best distance between points: fine enough to look smooth.
    pub fn spacing(width: f32) -> f32 {
        width * 0.5
    }

    /// Continues the scar to a point on or near the surface. `flesh` can be in
    /// any pose, but must not carry the scars themselves.
    pub fn push(&mut self, flesh: &Field, p: Vec3) {
        self.points.push(bind(flesh, settle(flesh, p)));
    }

    /// A scar needs two points before there is anything to see.
    pub fn is_visible(&self) -> bool {
        self.points.len() > 1
    }

    /// Forgets bones that no longer exist, and points that were mostly on those. A
    /// new bone with an old name then does not bring back old scars.
    pub fn prune(&mut self, flesh: &Field) {
        self.points.retain_mut(|anchors| {
            anchors.retain(|anchor| flesh.part(&anchor.bone).is_some());
            anchors.iter().map(|anchor| anchor.weight).sum::<f32>() > 0.5
        });
    }

    /// Where the scar runs in the pose of `flesh`.
    ///
    /// Bones that no longer exist lose their say. A point that has lost all of
    /// them is left out.
    pub fn strand(&self, flesh: &Field) -> Strand {
        let mut points: Vec<ScarPoint> = Vec::with_capacity(self.points.len());
        let last = self.points.len().saturating_sub(1);
        for (i, anchors) in self.points.iter().enumerate() {
            let Some(position) = place(flesh, anchors) else {
                continue;
            };
            // Skin bunches up inside a bent joint. Points pressed together there
            // would make the width change too abruptly to trace.
            if let Some(previous) = points.last()
                && previous.position.distance(position) < 0.4 * self.width
            {
                continue;
            }
            let from_end = (i.min(last - i) as f32 / TAPER).min(1.0);
            let taper = 0.25 + 0.75 * from_end * (2.0 - from_end);
            // Uneven, because nothing that heals like this heals straight. It
            // depends only on the position in the scar, so it never shimmers.
            let i = i as f32;
            let ragged = 1.0 + 0.16 * (i * 1.31).sin() + 0.1 * (i * 0.57 + 1.0).sin();
            let point = ScarPoint {
                position,
                width: self.width * taper * ragged,
            };
            if let Some(previous) = points.last().copied() {
                self.bridge(flesh, previous, point, &mut points);
            }
            points.push(point);
        }
        Strand(points)
    }

    /// Fills in where bulging flesh has pulled two points apart, so that the scar
    /// lies on the skin between them instead of cutting through it.
    fn bridge(&self, flesh: &Field, from: ScarPoint, to: ScarPoint, points: &mut Vec<ScarPoint>) {
        let gaps = (from.position.distance(to.position) / (1.2 * self.width)).ceil();
        let middle = from.position.midpoint(to.position);
        let mut folds = flesh.folds().iter().flatten();
        let bulging = folds.any(|fold| fold.relief(middle) > 0.0);
        // Points further apart have lost what was between them.
        if !bulging || gaps > 6.0 {
            return;
        }
        for i in 1..gaps as usize {
            let t = i as f32 / gaps;
            let position = settle(flesh, from.position.lerp(to.position, t));
            let crowds = |other: Vec3| other.distance(position) < 0.4 * self.width;
            let last = points.last().map_or(from.position, |point| point.position);
            if !crowds(last) && !crowds(to.position) {
                let width = from.width + (to.width - from.width) * t;
                points.push(ScarPoint { position, width });
            }
        }
    }
}

/// Moves `p` onto the surface along the steepest way there.
fn settle(flesh: &Field, mut p: Vec3) -> Vec3 {
    const H: f32 = 5e-4;
    for _ in 0..16 {
        let value = flesh.distance(p).value;
        if value.abs() < 2e-5 {
            break;
        }
        let along = |e: Vec3| flesh.distance(p + e * H).value - flesh.distance(p - e * H).value;
        let slope = Vec3::new(along(Vec3::X), along(Vec3::Y), along(Vec3::Z)) / (2.0 * H);
        // Deep inside, between two bones, the slope can vanish.
        p -= slope * (value / slope.length_squared().max(0.25));
    }
    p
}

fn bind(flesh: &Field, p: Vec3) -> Vec<Anchor> {
    let strongest = |weights: &[(&Part, f32)]| {
        let (part, _) = weights
            .iter()
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .expect("shares add up to 1");
        (*part).clone()
    };
    let owner = strongest(&flesh.weights(p, 0.0));
    // Crisp joints blend over too short a stretch for skin to follow, so the
    // scar spreads the bend over at least the thickness of the limb.
    let bone = &owner.posed;
    let radius = p.distance(bone.start().lerp(bone.end(), bone.coords(p).t));
    let mut weights = flesh.weights(p, 2.0 * radius);
    // Only through a shared joint. A finger that happens to touch another must
    // not drag the other's scars along.
    weights.retain(|(part, _)| touches(&part.rest, &owner.rest));
    let total: f32 = weights.iter().map(|(_, weight)| weight).sum();
    weights
        .into_iter()
        .map(|(part, weight)| Anchor {
            bone: part.name.clone(),
            coords: part.posed.coords(p),
            weight: weight / total,
        })
        .collect()
}

/// Whether two bones share a joint.
fn touches(a: &TaperedCapsule, b: &TaperedCapsule) -> bool {
    [a.start(), a.end()]
        .iter()
        .any(|p| [b.start(), b.end()].iter().any(|q| p.distance(*q) < 1e-5))
}

fn place(flesh: &Field, anchors: &[Anchor]) -> Option<Vec3> {
    let mut sum = Vec3::ZERO;
    let mut total = 0.0;
    for anchor in anchors {
        if let Some(part) = flesh.part(&anchor.bone) {
            sum += part.posed.point(anchor.coords) * anchor.weight;
            total += anchor.weight;
        }
    }
    // The average cuts the corner of a bent joint, so bring it back to the skin.
    (total > 0.0).then(|| settle(flesh, sum / total))
}

/// The path of one scar in one pose.
#[derive(Clone, Debug)]
pub struct Strand(Vec<ScarPoint>);

impl Strand {
    pub fn points(&self) -> &[ScarPoint] {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScarPoint {
    pub position: Vec3,
    pub width: f32,
}

/// A run of links in [`ScarRelief::points`] with a sphere around all they touch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScarChunk {
    pub center: Vec3,
    pub radius: f32,
    /// Index of the first point. The chunk ends at point `first + links`.
    pub first: u32,
    pub links: u32,
}

/// What a set of scars does to the surface in one pose.
///
/// Each scar is a swelling with a wound cut into it. Where links or whole scars
/// overlap, the highest swelling and the deepest wound win. That keeps lips from
/// filling in the wounds they cross, and any number of scars can pile up without
/// the surface becoming too steep to trace.
#[derive(Clone, Debug, Default)]
pub struct ScarRelief {
    points: Vec<ScarPoint>,
    chunks: Vec<ScarChunk>,
    slope: f32,
    max_relief: f32,
}

impl ScarRelief {
    pub fn new<'a>(strands: impl IntoIterator<Item = &'a Strand>) -> Self {
        let mut relief = Self::default();
        let mut widening = 0.0f32;
        for Strand(strand) in strands {
            if strand.len() < 2 {
                continue;
            }
            for link in strand.windows(2) {
                let run = link[0].position.distance(link[1].position);
                widening = widening.max((link[1].width - link[0].width).abs() / run);
            }
            let links = strand.len() - 1;
            for first in (0..links).step_by(CHUNK) {
                let count = CHUNK.min(links - first);
                let points = &strand[first..=first + count];
                let low = points.iter().fold(Vec3::INFINITY, |v, p| v.min(p.position));
                let high = points
                    .iter()
                    .fold(Vec3::NEG_INFINITY, |v, p| v.max(p.position));
                let center = (low + high) * 0.5;
                let radius = points
                    .iter()
                    .map(|p| p.position.distance(center) + p.width * REACH)
                    .fold(0.0, f32::max);
                relief.chunks.push(ScarChunk {
                    center,
                    radius,
                    first: (relief.points.len() + first) as u32,
                    links: count as u32,
                });
            }
            relief.points.extend(strand);
        }
        if !relief.chunks.is_empty() {
            relief.slope = steepest(swelling, widening) + steepest(wound, widening);
            let widest = relief.points.iter().map(|p| p.width).fold(0.0, f32::max);
            relief.max_relief = widest * LIP;
        }
        relief
    }

    pub fn points(&self) -> &[ScarPoint] {
        &self.points
    }

    pub fn chunks(&self) -> &[ScarChunk] {
        &self.chunks
    }
}

impl Detail for ScarRelief {
    fn relief(&self, p: Vec3) -> f32 {
        let (mut raised, mut carved) = (0.0f32, 0.0f32);
        for chunk in &self.chunks {
            if p.distance(chunk.center) >= chunk.radius {
                continue;
            }
            let first = chunk.first as usize;
            for link in self.points[first..=first + chunk.links as usize].windows(2) {
                let [a, b] = [link[0], link[1]];
                let along = b.position - a.position;
                let from = p - a.position;
                let t = (from.dot(along) / along.length_squared()).clamp(0.0, 1.0);
                let width = a.width + (b.width - a.width) * t;
                let away = (from - along * t).length() / width;
                if away < REACH {
                    raised = raised.max(width * swelling(away));
                    carved = carved.max(width * wound(away));
                }
            }
        }
        raised - carved
    }

    fn slope(&self) -> f32 {
        self.slope
    }

    fn max_relief(&self) -> f32 {
        self.max_relief
    }
}

/// Raised flesh of a scar of width 1, by distance from the center line.
fn swelling(away: f32) -> f32 {
    LIP * (-(away / 1.25).powi(6)).exp()
}

/// Cut through the swelling of a scar of width 1, by distance from the center
/// line. What it leaves standing are the lips.
fn wound(away: f32) -> f32 {
    (LIP + DEPTH) * (-(away / 0.5).powi(2)).exp()
}

/// The most that `width * profile(distance / width)` changes per unit travelled,
/// when the width itself changes by up to `widening`.
fn steepest(profile: fn(f32) -> f32, widening: f32) -> f32 {
    const STEPS: usize = 400;
    let h = REACH / STEPS as f32;
    (0..STEPS)
        .map(|i| {
            let away = (i as f32 + 0.5) * h;
            let slope = (profile(away + 0.5 * h) - profile(away - 0.5 * h)) / h;
            slope.abs() + (profile(away) - away * slope).abs() * widening
        })
        .fold(0.0, f32::max)
}
