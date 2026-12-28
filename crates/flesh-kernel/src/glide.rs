//! Limbs that glide over the body they grow from, like a shoulder blade over the ribs.

use glam::{Quat, Vec2, Vec3};

use crate::{Armature, JointId, Pose, TaperedCapsule, Turning};

/// A limb that starts closer to the middle of its bone than this has no side to be on, in
/// meters.
const CENTERED: f32 = 1e-4;
/// The least that is left of how deep a limb starts, where the body gets thin.
const LEAST: f32 = 0.1;
/// How broadly the bones beneath melt into each other, relative to how thick they are.
const MELT: f32 = 0.4;

/// The body beneath a limb, as it is at rest.
pub(crate) struct Ground {
    /// The bones, and how broadly each melts into the last.
    bones: Vec<(TaperedCapsule, f32)>,
    /// Where the limb is fixed to its bone, and which way that goes.
    pub anchor: Vec3,
    pub axis: Vec3,
    /// From there to where the limb starts: along the bone, and out from it.
    along: f32,
    depth: f32,
    out: Vec3,
    /// How far out the skin is, and which way it faces.
    pub radius: f32,
    normal: Vec3,
}

/// Where a limb is that has glided somewhere, in the frame of the bone it grows from.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Glided {
    /// How far the place that it is fixed to went along the bone.
    pub along: Vec3,
    /// From there to where the limb starts.
    pub bone: Vec3,
    /// How the limb leans with the skin.
    pub tilt: Quat,
}

impl Ground {
    /// The middle of the bone beneath the limb once it has glided somewhere. Gliding goes
    /// around this.
    pub fn middle(&self, by: Vec2) -> Vec3 {
        self.anchor + self.axis * (self.along + by.x)
    }

    /// Below zero in the flesh.
    fn height(&self, p: Vec3) -> f32 {
        let bones = self.bones.iter();
        bones.fold(f32::INFINITY, |a, (bone, melt)| {
            let b = bone.distance(p).value;
            if a == f32::INFINITY {
                return b;
            }
            let near = (1.0 - (a - b).abs() / melt).max(0.0);
            a.min(b) - 0.25 * near * near * melt
        })
    }

    /// Where the skin is on the way out from the middle of the bone. `None` if that is not
    /// in the flesh.
    fn skin(&self, from: Vec3, out: Vec3) -> Option<(f32, Vec3)> {
        const HALVINGS: usize = 18;
        if self.height(from) >= 0.0 {
            return None;
        }
        let step = 0.25 * self.bones.iter().map(|(_, melt)| melt / MELT).sum::<f32>()
            / self.bones.len() as f32;
        let is_out = |i: &usize| self.height(from + out * step * *i as f32) >= 0.0;
        let first = (1..=64).find(is_out)?;
        let (mut near, mut far) = (step * (first - 1) as f32, step * first as f32);
        for _ in 0..HALVINGS {
            let middle = 0.5 * (near + far);
            if self.height(from + out * middle) >= 0.0 {
                far = middle;
            } else {
                near = middle;
            }
        }
        let radius = 0.5 * (near + far);
        let p = from + out * radius;
        let slope = 0.02 * step;
        let rise = |axis: Vec3| self.height(p + axis * slope) - self.height(p - axis * slope);
        let normal = Vec3::new(rise(Vec3::X), rise(Vec3::Y), rise(Vec3::Z));
        Some((radius, normal.try_normalize()?))
    }

    /// Where the limb is after it glided this far over the skin: along the bone, and
    /// around it. `None` if the body does not go that far.
    fn at(&self, by: Vec2) -> Option<Glided> {
        let around = Quat::from_axis_angle(self.axis, by.y / self.radius);
        let out = around * self.out;
        let (radius, normal) = self.skin(self.middle(by), out)?;
        // It stays as deep under the skin as it was, or as high above it.
        let depth = (self.depth + radius - self.radius).max(LEAST * self.depth);
        Some(Glided {
            along: self.axis * by.x,
            bone: self.axis * self.along + out * depth,
            tilt: (Quat::from_rotation_arc(around * self.normal, normal) * around).normalize(),
        })
    }
}

impl Armature {
    /// The body beneath a limb, by its first joint. `None` if it has none to glide over.
    pub(crate) fn ground(&self, limb: usize) -> Option<Ground> {
        let sprout = self.sprout_at(limb)?;
        let parent = self.parent(limb)?;
        // All that hangs together with the bone it grows from, without other limbs.
        let mut starts = vec![0; self.joints_count()];
        for index in 1..self.joints_count() {
            starts[index] = match self.sprout_at(index) {
                Some(_) => index,
                None => starts[self.parent(index)?],
            };
        }
        let is_beneath =
            |index: &usize| starts[*index] == starts[parent] && self.sprout_at(*index).is_none();
        let place = |index: usize| self.joint_at_rest(JointId(index));
        let bones = (1..self.joints_count()).filter(is_beneath);
        let bones: Vec<_> = bones
            .filter_map(|index| {
                let bone = self.bone(JointId(index))?;
                let [from, to] = [place(self.parent(index)?), place(index)];
                let shape = TaperedCapsule::new(
                    from.position,
                    to.position,
                    from.radius,
                    to.radius,
                    bone.front,
                    bone.sections,
                );
                Some((shape, MELT * 0.5 * (from.radius + to.radius)))
            })
            .collect();
        let at = |index: usize| place(index).position;
        let next = sprout.next.or_else(|| {
            let mut next = (1..self.joints_count()).filter(is_beneath);
            next.find(|index| self.parent(*index) == Some(parent))
        });
        // The end of a limb goes on the way that it came.
        let axis = match next {
            Some(next) => at(next) - at(parent),
            None => at(parent) - at(self.parent(parent)?),
        };
        let axis = axis.try_normalize()?;
        let anchor = self.anchor(limb);
        let from = at(limb) - anchor;
        let along = from.dot(axis);
        let out = from - axis * along;
        if out.length() < CENTERED {
            return None;
        }
        let mut ground = Ground {
            bones,
            anchor,
            axis,
            along,
            depth: out.length(),
            out: out.normalize(),
            radius: 0.0,
            normal: Vec3::ZERO,
        };
        (ground.radius, ground.normal) = ground.skin(anchor + axis * along, ground.out)?;
        Some(ground)
    }

    /// How thick the body is where a limb grows from it, from the bone to the skin. `None`
    /// if the joint does not start a limb, or there is nothing for it to glide over.
    pub fn ground_beneath(&self, joint: JointId) -> Option<f32> {
        self.ground(joint.0).map(|ground| ground.radius)
    }

    /// Whether a joint starts a limb that glides. One that is locked does not.
    pub fn glides(&self, joint: JointId) -> bool {
        let at = self.joint_at_rest(joint);
        at.glide > 0.0 && at.turning != Turning::Locked && self.is_sprout(joint)
    }

    /// Lets a limb glide this far over the body it grows from, in meters. `joint` is its
    /// first. A limb that is [locked](Turning::Locked) stays.
    ///
    /// # Panics
    ///
    /// If `joint` belongs to another armature and does not exist here.
    pub fn set_glide(&mut self, joint: JointId, glide: f32) {
        self.joint_mut(joint).glide = glide.max(0.0);
    }

    /// The nearest place that a limb can glide to.
    pub(crate) fn glide_held(&self, index: usize, by: Vec2) -> Vec2 {
        let joint = self.joint_at_rest(JointId(index));
        if by == Vec2::ZERO || joint.glide <= 0.0 || !self.is_sprout(JointId(index)) {
            return Vec2::ZERO;
        }
        let by = by.clamp_length_max(joint.glide);
        let Some(ground) = self.ground(index) else {
            return Vec2::ZERO;
        };
        if ground.at(by).is_some() {
            return by;
        }
        // Up to where the body ends.
        let (mut near, mut far) = (0.0, 1.0);
        for _ in 0..12 {
            let middle = 0.5 * (near + far);
            if ground.at(by * middle).is_some() {
                near = middle;
            } else {
                far = middle;
            }
        }
        by * near
    }

    /// Where a limb is in a pose. `None` if it has not glided.
    pub(crate) fn glided(&self, index: usize, pose: &Pose) -> Option<Glided> {
        let by = self.glide_held(index, pose.glided(JointId(index)));
        if by == Vec2::ZERO {
            return None;
        }
        self.ground(index)?.at(by)
    }

    /// Around all the places that a limb can glide to, in a pose. Empty if it does not.
    pub fn glide_rim(&self, pose: &Pose, joint: JointId) -> Vec<Vec3> {
        const STEPS: usize = 48;
        let at = self.joint_at_rest(joint);
        let ground = self.ground(joint.0).filter(|_| self.glides(joint));
        let Some((ground, parent)) = ground.zip(self.parent(joint.0)) else {
            return Vec::new();
        };
        let (from, turn) = self.frames(pose)[parent];
        let turn = turn * self.wrung_under(joint.0, &self.wrings_under(pose));
        let start = self.joint_at_rest(JointId(parent)).position;
        let rim = (0..=STEPS).filter_map(|i| {
            let angle = std::f32::consts::TAU * i as f32 / STEPS as f32;
            let by = self.glide_held(joint.0, Vec2::from_angle(angle) * at.glide);
            let glided = ground.at(by)?;
            // On the skin, where it can be seen.
            let out = glided.bone.reject_from_normalized(ground.axis);
            let lift = out.normalize_or_zero() * (ground.radius - ground.depth).max(0.0);
            let p = ground.anchor + glided.along + glided.bone + lift;
            Some(from + turn * (p - start))
        });
        rim.collect()
    }
}
