//! How deep what stands on the floor settles into it.
//!
//! Soft feet give way under the weight on them. The floor only squishes flesh that reaches
//! into it, see [`Press`](crate::Press), so whatever carries weight in a move goes in a little,
//! and the body comes down with it. A foot that gets all of the weight goes deeper than one
//! that shares it, and one that is lifted comes out again.

use glam::{Vec2, Vec3};

use crate::{
    Armature, Floor, Pose,
    moves::{TOUCHES, can_stand},
};

/// How deep the softest flesh goes in with all of the weight on it, relative to how thick the
/// limb is.
const SINKS: f32 = 0.25;
/// How far from right above a foot the weight still counts as on it, relative to the size of
/// the body.
const NEAR: f32 = 0.05;

struct Foot {
    index: usize,
    at: Vec3,
    /// From 0 for one that is about to touch the floor to 1 for one that does.
    touch: f32,
    share: f32,
    /// How much deeper it goes than the pose has it.
    sinks: f32,
}

/// Lets what stands on the floor settle into it. Doing that again changes nothing, so a pose
/// that comes from here can become a key.
pub(crate) fn settle_in(armature: &Armature, pose: Pose, floor: &Floor) -> Pose {
    if armature.squish() <= 0.0 {
        return pose;
    }
    let joints = armature.joints(&pose);
    let rest = armature.joints(&Pose::default());
    let start = joints[0].1;
    let reach = joints.iter().map(|(_, at)| at.distance(start));
    let size = reach.fold(0.0, f32::max);
    let near = TOUCHES * size;
    if near <= 0.0 {
        return pose;
    }
    let radius = |i: usize| armature.joint_at_rest(joints[i].0).radius;
    let above = |i: usize, at: Vec3| floor.above(at) - radius(i);
    // How high it is where its skin just touches: the skin may be further out than the joint.
    let height = |i: usize| {
        let skin = above(i, rest[i].1);
        let skin = if (0.0..=near).contains(&skin) {
            skin
        } else {
            0.0
        };
        above(i, joints[i].1) - skin
    };
    let mut feet: Vec<Foot> = (0..joints.len())
        .filter(|i| can_stand(armature, joints[*i].0))
        .filter_map(|index| {
            let t = (1.0 - height(index) / near).clamp(0.0, 1.0);
            (t > 0.0).then(|| Foot {
                index,
                at: joints[index].1,
                touch: t * t * (3.0 - 2.0 * t),
                share: 0.0,
                sinks: 0.0,
            })
        })
        .collect();
    if feet.is_empty() {
        return pose;
    }
    let along = floor.along();
    let flat = |p: Vec3| Vec2::from(along.map(|way| p.dot(way)));
    let weight = flat(middle(armature, &joints));
    for foot in &mut feet {
        let away = flat(foot.at).distance_squared(weight) + (NEAR * size).powi(2);
        foot.share = foot.touch / away;
    }
    let all: f32 = feet.iter().map(|foot| foot.share).sum();
    let mut down = 0.0;
    for foot in &mut feet {
        foot.share /= all;
        let deep = SINKS * armature.squish() * radius(foot.index) * foot.share.sqrt() * foot.touch;
        // Where a key presses it in already, that counts.
        foot.sinks = (deep - (-height(foot.index)).max(0.0)).max(0.0);
        down += foot.share * foot.sinks;
    }
    if feet.iter().all(|foot| foot.sinks < 1e-5 * size) {
        return pose;
    }
    let mut settled = pose;
    settled.shift(settled.shifted() - floor.up() * down);
    let goals: Vec<_> = feet
        .iter()
        .map(|foot| (joints[foot.index].0, foot.at - floor.up() * foot.sinks))
        .filter(|(joint, _)| !armature.pivots(&settled, *joint).is_empty())
        .collect();
    match goals.is_empty() {
        true => settled,
        false => armature.plant(&settled, &goals, Vec3::Z),
    }
}

/// About where the weight is, from how thick the limbs are. [`Heft`](crate::Heft) knows it
/// better, but has to weigh all of the flesh for that.
fn middle(armature: &Armature, joints: &[(crate::JointId, Vec3)]) -> Vec3 {
    let (mut mass, mut moment) = (0.0, Vec3::ZERO);
    for (joint, at) in joints {
        let Some(parent) = armature.parent_of(*joint) else {
            continue;
        };
        let from = joints[parent.0].1;
        let [a, b] = [parent, *joint].map(|joint| armature.joint_at_rest(joint).radius);
        let own = (a * a + a * b + b * b) * from.distance(*at);
        mass += own;
        moment += own * 0.5 * (from + *at);
    }
    match mass > 0.0 {
        true => moment / mass,
        false => joints[0].1,
    }
}
