use flesh_kernel::{Armature, Field, JointId, Pose, Quat, Vec3};
use rayon::prelude::*;

use crate::{Joint, Kind, Piece, Shape, Surface};

/// How far a joint is bent for its shape, in radians.
const BENT: f32 = std::f32::consts::FRAC_PI_2;
/// Two bones come no closer to each other than this.
const CLOSEST: f32 = 0.45;
/// Turns that are asked for but less than this are left out, and so are those that the
/// joint does not make in the end.
const LEAST: f32 = 0.3;
const STILL: f32 = 0.05;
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
    /// For each version of the skin.
    pub moves: Vec<Moves>,
    /// The same for plates that do not simply go along with the skeleton, by their place
    /// among the pieces of the model.
    pub plates: Vec<(usize, Vec<Moves>)>,
}

/// The points that a shape moves, and how they and their normals change.
pub type Moves = Vec<(u32, Vec3, Vec3)>;

/// The shapes of every joint that folds. `ids` tells the armature's joints from the
/// model's.
pub(crate) fn bends(
    armature: &Armature,
    rest: &Field,
    joints: &[Joint],
    ids: &[(JointId, usize)],
    pieces: &[Piece],
) -> Vec<Bend> {
    let skin = &pieces[0].versions;
    let near: Vec<_> = skin.iter().map(|shape| shape.mesh.neighbors()).collect();
    // What is locked never needs a shape.
    let folding = ids
        .iter()
        .filter(|(id, _)| armature.folds(*id) && !armature.is_locked(*id));
    let turns = folding.flat_map(|(id, joint)| {
        let turns = turns(armature, *id, joints, *joint);
        turns.map(|(name, turn)| (*id, *joint, name, turn))
    });
    let turns: Vec<_> = turns.collect();
    let bends = turns.into_par_iter().filter_map(|(id, joint, name, turn)| {
        let mut pose = Pose::default();
        pose.bend(id, turn);
        // Its limits and firm flesh may stop it short.
        let turn = armature.settled(&pose).rotation(id);
        if turn.angle_between(Quat::IDENTITY) < STILL {
            return None;
        }
        let posed = armature.compile_posed(&pose).ok()?;
        let bent = Bent {
            rest: Surface::skin(rest),
            fields: [rest, &posed],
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
        let plates = pieces.iter().enumerate();
        let plates = plates.filter_map(|(i, piece)| Some((i, bent.plate(piece)?)));
        let plates: Vec<_> = plates.collect();
        let most = moves[0].iter().map(|(_, way, _)| way.length());
        let most = most.fold(0.0, f32::max);
        (most > SEEN * bent.thick || !plates.is_empty()).then(|| Bend {
            name: format!("{}_{name}", joints[joint].name),
            joint,
            turn,
            moves,
            plates,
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
fn turns(
    armature: &Armature,
    id: JointId,
    joints: &[Joint],
    joint: usize,
) -> impl Iterator<Item = (&'static str, Quat)> {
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
    let farthest = [
        BENT.min(open - CLOSEST),
        -BENT.min(2.0 * std::f32::consts::PI - open - CLOSEST),
    ];
    let (axis, [close, back]) = match armature.hinge(id) {
        // It only goes its own way.
        Some(hinge) => {
            let [opened, closed] = hinge.range;
            (hinge.axis, [closed.min(BENT), opened.max(-BENT)])
        }
        None => (axis, farthest),
    };
    let ways = [("bend", close), ("back", back)];
    let ways = ways.into_iter().filter(|(_, angle)| angle.abs() > LEAST);
    ways.map(move |(name, angle)| (name, Quat::from_axis_angle(axis, angle)))
}

struct Bent<'a> {
    /// The skin as it is before.
    rest: Surface<'a>,
    /// The creature before and after.
    fields: [&'a Field; 2],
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

    /// How much of the turn each point of a shape gets from its joints.
    fn shares(&self, shape: &Shape) -> Vec<f32> {
        let shares = shape.weights.iter().map(|weights| {
            let along = weights.iter().filter(|(joint, _)| self.moved[*joint]);
            along.map(|(_, share)| share).sum()
        });
        shares.collect()
    }

    /// What the skeleton does with what it gives a share of the turn, as a matrix.
    fn linear(&self, share: f32) -> glam::Mat3 {
        glam::Mat3::from_quat(self.turn) * share
            + glam::Mat3::from_diagonal(Vec3::splat(1.0 - share))
    }

    /// How a plate stays stiff and goes where it belongs, if the skeleton alone gets that
    /// wrong.
    fn plate(&self, piece: &Piece) -> Option<Vec<Moves>> {
        if piece.kind != Kind::Plate {
            return None;
        }
        let [rest, posed] = self.fields.map(|field| {
            let mut plates = field.plates().iter();
            plates.find(|plate| *plate.name == *piece.name)
        });
        let (rest, posed) = (rest?, posed?);
        // The joints move it just as they should.
        if rest.is_limb {
            return None;
        }
        let turn = posed.turn * rest.turn.inverse();
        let mut most: f32 = 0.0;
        let versions = piece.versions.iter().map(|shape| {
            let points = shape.mesh.points.iter().zip(self.shares(shape));
            let points = points.zip(&shape.normals).enumerate();
            let moves = points.map(|(i, ((p, share), normal))| {
                let linear = self.linear(share);
                let there = posed.origin + turn * (*p - rest.origin);
                let away = there - (self.pivot + linear * (*p - self.pivot));
                most = most.max(away.length());
                let own = Quat::IDENTITY.slerp(self.turn, share);
                let normal = own.inverse() * turn * *normal - *normal;
                (i as u32, linear.inverse() * away, normal)
            });
            moves.collect()
        });
        let versions: Vec<Moves> = versions.collect();
        (most > SEEN * self.thick).then_some(versions)
    }

    fn moves(&self, shape: &Shape, near: &[Vec<u32>]) -> Moves {
        let points = &shape.mesh.points;
        let shares = self.shares(shape);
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
            let way = self.linear(shares[i]).inverse() * away;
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

/// The joints that move a plate, with their shares. One that reaches over a joint turns only
/// part of the way when that bends, which is measured here.
pub(crate) fn plate_shares(
    armature: &Armature,
    ids: &[(JointId, usize)],
    joints: &[Joint],
    mover: usize,
    name: &str,
) -> Vec<(usize, f32)> {
    let turn_of = |field: &Field| {
        let mut plates = field.plates().iter();
        plates.find(|plate| *plate.name == *name).map(|p| p.turn)
    };
    let rest = armature.compile().ok().and_then(|field| turn_of(&field));
    let share = |joint: usize| -> Option<f32> {
        let (id, _) = ids.iter().find(|(_, place)| *place == joint)?;
        if !armature.folds(*id) {
            return None;
        }
        let (_, turn) = turns(armature, *id, joints, joint).next()?;
        let mut pose = Pose::default();
        pose.bend(*id, turn);
        let turn = armature.settled(&pose).rotation(*id);
        let posed = turn_of(&armature.compile_posed(&pose).ok()?)?;
        let axis = turn.to_scaled_axis();
        if axis.length() < STILL {
            return None;
        }
        let own = (posed * rest?.inverse()).to_scaled_axis();
        Some((own.dot(axis) / axis.length_squared().max(1e-9)).clamp(0.0, 1.0))
    };
    let mut shares = Vec::new();
    let mut left = 1.0;
    if let (Some(parent), Some(share)) = (joints[mover].parent, share(mover)) {
        shares.push((parent, 1.0 - share));
        left = share;
    }
    let children = (0..joints.len()).filter(|i| joints[*i].parent == Some(mover));
    for (child, share) in children.filter_map(|child| Some((child, share(child)?))) {
        shares.push((child, share.min(left)));
        left -= share.min(left);
    }
    shares.push((mover, left));
    shares.retain(|(_, share)| *share > 0.01);
    let sum: f32 = shares.iter().map(|(_, share)| share).sum();
    shares.iter_mut().for_each(|(_, share)| *share /= sum);
    shares
}
