//! Where the skin of a body creases, for the brush that folds it.
//!
//! The folds are there all along, one pattern for the whole body at rest, and the brush
//! only brings them out. So strokes that cross each other add up instead of clashing.
//! They run square to the bones, crowd and deepen toward a joint, and part around a plate
//! under the skin.

use std::f32::consts::PI;

use glam::Vec3;

use crate::Field;

/// Between two folds, in widths of the brush.
const GAP: f32 = 0.24;
/// How deep the deepest folds are, in gaps.
const DEPTH: f32 = 0.36;
/// How deep folds far from any joint are, next to those at one.
const FAR: f32 = 0.3;

/// A place where the body bends.
#[derive(Clone, Debug)]
pub(crate) struct Joint {
    pub at: Vec3,
    pub radius: f32,
    /// The bones that meet there.
    pub bones: Vec<Bone>,
}

#[derive(Clone, Debug)]
pub(crate) struct Bone {
    pub start: Vec3,
    pub way: Vec3,
    pub length: f32,
    pub radius: f32,
}

/// A plate under the skin.
#[derive(Clone, Debug)]
pub(crate) struct Cap {
    pub at: Vec3,
    pub out: Vec3,
    pub radius: f32,
}

/// Where the skin folds.
#[derive(Clone, Debug)]
pub(crate) struct Wrinkles {
    joints: Vec<Joint>,
    caps: Vec<Cap>,
    /// How far along the limb each cap is from each joint, joint by joint.
    middles: Vec<f32>,
    gap: f32,
    /// What the grid can hold.
    round: f32,
}

/// Where the bones of a body meet.
pub(crate) fn joints(rest: &Field) -> Vec<Joint> {
    let bones: Vec<_> = rest.parts().iter().filter(|part| !part.is_muscle).collect();
    let mut joints: Vec<Joint> = Vec::new();
    for part in &bones {
        let at = part.rest.start();
        let radius = part.rest.radii()[0].max(1e-6);
        if joints
            .iter()
            .any(|joint| joint.at.distance(at) < 0.05 * radius)
        {
            continue;
        }
        let meet = bones.iter().filter(|other| {
            let ends = [other.rest.start(), other.rest.end()];
            ends.iter().any(|end| end.distance(at) < 0.05 * radius)
        });
        let bones = meet.map(|other| {
            let (start, end) = (other.rest.start(), other.rest.end());
            let radii = other.rest.radii();
            Bone {
                start,
                way: (end - start).try_normalize().unwrap_or(Vec3::Y),
                length: start.distance(end),
                radius: radii[0].max(radii[1]).max(1e-6),
            }
        });
        joints.push(Joint {
            at,
            radius,
            bones: bones.collect(),
        });
    }
    joints
}

/// The plates under its skin.
pub(crate) fn caps(rest: &Field) -> Vec<Cap> {
    let plates = rest.plates().iter().filter(|plate| !plate.is_rod);
    let caps = plates.map(|plate| Cap {
        at: plate.center,
        out: plate.out(),
        radius: plate.radius,
    });
    caps.collect()
}

impl Wrinkles {
    /// All the folds of a body, for a brush of this width.
    pub fn new(rest: &Field, width: f32, voxel: f32) -> Self {
        let (joints, caps) = (joints(rest), caps(rest));
        let middles = joints
            .iter()
            .flat_map(|joint| caps.iter().map(|cap| joint.along(cap.at)));
        Self {
            middles: middles.collect(),
            joints,
            caps,
            gap: GAP * width,
            round: voxel / (GAP * width),
        }
    }

    /// The joints that matter this close to a place, as most of them are far off.
    pub fn near(&self, at: Vec3, reach: f32) -> Vec<usize> {
        // How the shares of two joints compare depends on the difference of these.
        let far = |joint: &Joint, more: f32| {
            let away = (joint.at.distance(at) + more).max(0.0) / joint.radius;
            (away / 1.5).powi(2)
        };
        let least = self.joints.iter().map(|joint| far(joint, reach));
        let least = least.fold(f32::INFINITY, f32::min);
        let joints = self.joints.iter().enumerate();
        joints
            .filter(|(_, joint)| far(joint, -reach) < least + 14.0)
            .map(|(i, _)| i)
            .collect()
    }

    /// How far a place on the skin stands out, once it is all folded. Below 0 in a crease.
    /// `near` are the joints to go by, and `parted` is room to work in.
    pub fn height(&self, q: Vec3, near: &[usize], parted: &mut Vec<f32>) -> f32 {
        let shown = self.part(q, parted);
        if shown <= 0.0 {
            return 0.0;
        }
        // Both sides of a body fold alike.
        let even = Vec3::new(q.x.hypot(0.3 * self.gap), q.y, q.z) / self.gap;
        let far = |i: usize| q.distance(self.joints[i].at) / self.joints[i].radius;
        let least = near.iter().map(|i| far(*i)).fold(f32::INFINITY, f32::min);
        let mut sum = 0.0;
        let mut total = 0.0;
        for &i in near {
            let away = far(i);
            // Next to the closest one, or all would be 0 far from any of them.
            let share = ((least * least - away * away) / 2.25).exp();
            total += share;
            let near = ((2.6 - away) / 1.6).clamp(0.0, 1.0);
            let depth = FAR + (1.0 - FAR) * near * near * (3.0 - 2.0 * near);
            sum += share * depth * self.creases(i, q, even, parted);
        }
        -DEPTH * self.gap * shown * sum / total.max(1e-30)
    }

    /// From 0 on top of a fold to 1 down in a crease.
    fn creases(&self, joint: usize, q: Vec3, even: Vec3, parted: &[f32]) -> f32 {
        let mut along = self.joints[joint].along(q);
        let middles = &self.middles[joint * self.caps.len()..];
        for (middle, stays) in middles.iter().zip(parted) {
            along = middle + (along - middle) * stays;
        }
        along /= self.gap;
        // Skin does not fold along a ruler.
        along += 0.22 * wave(even * 0.55) + 0.12 * wave(even * 1.3 + 5.0);
        let line = along.round();
        let away = (along - line).hypot(self.round) - self.round;
        // Some are deep and some shallow, and none of them goes all the way around.
        let depth = 0.75 + 0.25 * (line * 2.4).sin();
        let fades = (0.75 + 0.6 * wave(even * 0.4 + line * 3.7)).clamp(0.15, 1.0);
        depth * fades * (1.0 - 2.0 * away).max(0.0).powi(3)
    }

    /// Around a cap the lines part, like water around a stone. Writes down how much of the way
    /// from each cap is left at a place, and returns how much of the folds shows there.
    fn part(&self, q: Vec3, parted: &mut Vec<f32>) -> f32 {
        let mut shown = 1.0;
        parted.clear();
        parted.extend(self.caps.iter().map(|cap| {
            let from = q - cap.at;
            let up = from.dot(cap.out);
            // Not on the far side of the limb.
            let facing = ease(up / cap.radius + 1.0);
            let away = (from - cap.out * up).length() / cap.radius;
            shown *= 1.0 - facing * (1.0 - ease((away - 0.85) / 0.5));
            1.0 - facing / away.max(1.0).powi(2)
        }));
        shown
    }
}

impl Joint {
    /// How far along the limb a place is from here, going by the bones close to it.
    fn along(&self, q: Vec3) -> f32 {
        let mut sum = 0.0;
        let mut total = 0.0;
        for bone in &self.bones {
            let t = (q - bone.start).dot(bone.way).clamp(0.0, bone.length);
            let away = q.distance(bone.start + bone.way * t) / bone.radius;
            let share = (-2.0 * away * away).exp() + 1e-12;
            sum += share * (q - self.at).dot(bone.way);
            total += share;
        }
        sum / total.max(1e-30)
    }
}

/// Goes from 0 to 1 with no corners.
fn ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Something uneven between -1 and 1.
fn wave(p: Vec3) -> f32 {
    let a = (p.x * 1.7 + (p.y * 1.3).sin() + p.z * 0.6).sin();
    let b = (p.y * 1.9 + (p.z * 1.1 + PI).sin() - p.x * 0.7).sin();
    let c = (p.z * 1.6 + (p.x * 1.5).sin() + p.y * 0.5).sin();
    (a + b + c) / 3.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Armature, Bone, Joint, mirrored};

    /// A leg that hangs down with its knee in the middle.
    fn leg() -> Field {
        let mut leg = Armature::new("hip", Joint::new(Vec3::Y * 0.4, 0.09, 0.05));
        let hip = leg.find("hip").unwrap();
        let knee = leg.grow(
            hip,
            "knee",
            Joint::new(Vec3::ZERO, 0.07, 0.05),
            Bone::default(),
        );
        let foot = Joint::new(Vec3::Y * -0.4, 0.05, 0.02);
        leg.grow(knee, "foot", foot, Bone::default());
        leg.compile().unwrap()
    }

    fn height(folds: &Wrinkles, q: Vec3) -> f32 {
        folds.height(q, &folds.near(q, 0.0), &mut Vec::new())
    }

    /// The deepest crease between two heights, down the front.
    fn deepest(folds: &Wrinkles, heights: [f32; 2]) -> f32 {
        let place = |i: i32| heights[0] + (heights[1] - heights[0]) * i as f32 / 300.0;
        let places = (0..=300).flat_map(|i| [-1, 0, 1].map(|k| (0.02 * k as f32, place(i))));
        places
            .map(|(x, y)| height(folds, Vec3::new(x, y, 0.07)))
            .fold(0.0, f32::min)
    }

    #[test]
    fn folds_are_deepest_at_the_joint() {
        let leg = leg();
        let folds = Wrinkles::new(&leg, 0.3, 0.0005);
        let [knee, shin] = [[-0.06, 0.06], [-0.28, -0.2]].map(|at| deepest(&folds, at));
        assert!(knee < 1.8 * shin && shin < 0.0, "{knee} {shin}");
    }

    #[test]
    fn folds_run_across_and_match_on_both_sides() {
        let folds = Wrinkles::new(&leg(), 0.1, 0.0005);
        let (mut down, mut around) = (0.0, 0.0);
        for i in 0..400 {
            let turn = i as f32 * 2.4;
            let y = 0.1 * (i as f32 / 200.0 - 1.0);
            let q = Vec3::new(0.07 * turn.sin(), y, 0.07 * turn.cos());
            let here = height(&folds, q);
            assert!((here - height(&folds, mirrored(q))).abs() < 1e-5);
            let step = 0.002;
            let side = Vec3::new(turn.cos(), 0.0, -turn.sin());
            down += (height(&folds, q + Vec3::Y * step) - here).abs();
            around += (height(&folds, q + side * step) - here).abs();
        }
        assert!(down > 2.0 * around, "{down} {around}");
    }

    #[test]
    fn nothing_jumps() {
        let folds = Wrinkles::new(&leg(), 0.1, 0.0005);
        let place = |i: i32| Vec3::new(0.03, i as f32 * 1e-4 - 0.2, 0.06);
        for i in 0..4000 {
            let step = height(&folds, place(i + 1)) - height(&folds, place(i));
            assert!(step.abs() < 5e-4, "{step} at {}", place(i));
        }
    }
}
