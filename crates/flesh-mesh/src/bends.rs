use flesh_kernel::{Armature, Field, JointId, Pose, Quat, Vec3};
use rayon::prelude::*;

use crate::{Joint, Shape, Surface};

/// How far a joint is bent for its shape, in radians.
const BENT: f32 = std::f32::consts::FRAC_PI_2;
/// Two bones come no closer to each other than this.
const CLOSEST: f32 = 0.45;
/// A joint that is straighter than this at rest bends to its front and its back.
const STRAIGHT: f32 = 0.2;
/// Shapes that move nothing further than this are left out, relative to the thickness of
/// the limb.
const SEEN: f32 = 0.04;
/// How far a point may go to find the bent skin, relative to the thickness of the limb.
const FAR: f32 = 0.7;
/// Rounds of filling in what is hidden in the crease from the skin around it.
const FILL: usize = 40;
/// Rounds of evening out the shape, or it would show the borders of the crease.
const EVEN: usize = 3;

/// How the skin differs from what the skeleton alone does with it when one joint bends:
/// muscles bunch up and flesh rolls out of the crease. Other tools add it to the resting
/// skin, in proportion to how far the joint is bent.
#[derive(Clone, Debug)]
pub struct Bend {
    pub name: String,
    /// The joint of the model that bends.
    pub joint: usize,
    /// How it is turned where the whole shape counts, from rest.
    pub turn: Quat,
    /// For each version of the skin, the points that move and how they and their normals
    /// change.
    pub moves: Vec<Vec<(u32, Vec3, Vec3)>>,
}

/// The shapes of every joint that folds. `ids` tells the armature's joints from the
/// model's.
pub(crate) fn bends(
    armature: &Armature,
    rest: &Field,
    joints: &[Joint],
    ids: &[(JointId, usize)],
    skin: &[Shape],
) -> Vec<Bend> {
    let near: Vec<_> = skin.iter().map(|shape| shape.mesh.neighbors()).collect();
    let folding = ids.iter().filter(|(id, _)| armature.folds(*id));
    let turns = folding.flat_map(|(id, joint)| {
        let turns = turns(joints, *joint);
        turns.map(|(name, turn)| (*id, *joint, name, turn))
    });
    let turns: Vec<_> = turns.collect();
    let bends = turns.into_par_iter().filter_map(|(id, joint, name, turn)| {
        let mut pose = Pose::default();
        pose.bend(id, turn);
        // Firm flesh may stop it short.
        let turn = armature.settled(&pose).rotation(id);
        let posed = armature.compile_posed(&pose).ok()?;
        let bent = Bent {
            rest: Surface::skin(rest),
            pivot: joints[joint].position,
            turn,
            posed: Surface::skin(&posed),
            thick: armature.joint_at_rest(id).radius,
            moved: (0..joints.len())
                .map(|i| is_beyond(joints, i, joint))
                .collect(),
        };
        let moves = skin.iter().zip(&near);
        let moves: Vec<_> = moves.map(|(shape, near)| bent.moves(shape, near)).collect();
        let most = moves[0].iter().map(|(_, way, _)| way.length());
        let most = most.fold(0.0, f32::max);
        (most > SEEN * bent.thick).then(|| Bend {
            name: format!("{}_{name}", joints[joint].name),
            joint,
            turn,
            moves,
        })
    });
    bends.collect()
}

fn is_beyond(joints: &[Joint], mut joint: usize, from: usize) -> bool {
    while joint != from {
        match joints[joint].parent {
            Some(parent) => joint = parent,
            None => return false,
        }
    }
    true
}

/// The ways a joint bends: closing further, or to its front, and the other way.
fn turns(joints: &[Joint], joint: usize) -> impl Iterator<Item = (&'static str, Quat)> {
    let here = &joints[joint];
    let back = here
        .parent
        .map(|parent| (joints[parent].position - here.position).normalize_or_zero());
    let child = joints.iter().find(|other| other.parent == Some(joint));
    let out = child.map(|child| (child.position - here.position).normalize_or_zero());
    let (back, out) = (back.unwrap_or(Vec3::ZERO), out.unwrap_or(Vec3::ZERO));
    let open = out.angle_between(back);
    let axis = match open > std::f32::consts::PI - STRAIGHT {
        true => here.turn * Vec3::X,
        false => out.cross(back).normalize_or(here.turn * Vec3::X),
    };
    let ways = [
        ("bend", BENT.min(open - CLOSEST)),
        (
            "back",
            -BENT.min(2.0 * std::f32::consts::PI - open - CLOSEST),
        ),
    ];
    let ways = ways.into_iter().filter(|(_, angle)| angle.abs() > 0.3);
    ways.map(move |(name, angle)| (name, Quat::from_axis_angle(axis, angle)))
}

struct Bent<'a> {
    /// The skin as it is before.
    rest: Surface<'a>,
    pivot: Vec3,
    turn: Quat,
    posed: Surface<'a>,
    thick: f32,
    /// Which joints of the model turn along.
    moved: Vec<bool>,
}

impl Bent<'_> {
    /// How far the skin over a point sticks out of what the skeleton makes of it, or
    /// `None` if there is no skin near, as inside a crease.
    fn height(&self, p: Vec3, out: Vec3) -> Option<f32> {
        let most = FAR * self.thick;
        let mut height = 0.0;
        for _ in 0..24 {
            let away = self.posed.distance(p + out * height);
            if away.abs() < 2e-3 * self.thick {
                return Some(height);
            }
            height -= away;
            if height.abs() > most {
                return None;
            }
        }
        None
    }

    fn moves(&self, shape: &Shape, near: &[Vec<u32>]) -> Vec<(u32, Vec3, Vec3)> {
        let points = &shape.mesh.points;
        let shares: Vec<f32> = shape
            .weights
            .iter()
            .map(|weights| {
                let along = weights.iter().filter(|(joint, _)| self.moved[*joint]);
                along.map(|(_, share)| share).sum()
            })
            .collect();
        let bent = |i: usize| {
            let turned = self.pivot + self.turn * (points[i] - self.pivot);
            points[i].lerp(turned, shares[i])
        };
        let turn = |i: usize| Quat::IDENTITY.slerp(self.turn, shares[i]);
        let found: Vec<Option<f32>> = (0..points.len())
            .into_par_iter()
            .map(|i| {
                // Lips that touch have no skin of their own there.
                let is_plain = self.rest.distance(points[i]).abs() < 0.02 * self.thick;
                let height = self.height(bent(i), turn(i) * shape.normals[i]);
                height.filter(|_| is_plain)
            })
            .collect();
        let mut heights: Vec<f32> = found.iter().map(|h| h.unwrap_or(0.0)).collect();
        let is_hidden = |i: usize| found[i].is_none();
        let is_border = |i: usize| near[i].iter().any(|n| is_hidden(*n as usize));
        for round in 0..FILL + EVEN {
            let is_open = |i: &usize| is_hidden(*i) || round >= FILL && is_border(*i);
            let next: Vec<(usize, f32)> = (0..points.len())
                .filter(is_open)
                .map(|i| {
                    let around = near[i].iter().map(|n| heights[*n as usize]);
                    let even = around.sum::<f32>() / near[i].len() as f32;
                    let own = if round >= FILL { heights[i] } else { even };
                    (i, 0.5 * (even + own))
                })
                .collect();
            for (i, height) in next {
                heights[i] = height;
            }
        }
        let moves = (0..points.len()).into_par_iter().filter_map(|i| {
            if heights[i].abs() < 2e-3 * self.thick {
                return None;
            }
            // The skeleton will turn it, so that is taken back first.
            let away = turn(i) * shape.normals[i] * heights[i];
            let share = shares[i];
            let linear = glam::Mat3::from_quat(self.turn) * share
                + glam::Mat3::from_diagonal(Vec3::splat(1.0 - share));
            let way = linear.inverse() * away;
            let there = bent(i) + away;
            let normal = match found[i] {
                Some(_) => self.posed.gradient(there).normalize_or(Vec3::Y),
                None => turn(i) * shape.normals[i],
            };
            let normal = turn(i).inverse() * normal - shape.normals[i];
            Some((i as u32, way, normal))
        });
        moves.collect()
    }
}
