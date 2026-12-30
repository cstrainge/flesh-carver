use std::collections::VecDeque;

use flesh_kernel::{Armature, Field, JointId, Pose, PosedHead, Quat, Vec2, Vec3};
use rayon::prelude::*;

use crate::{
    Joint, Kind, Piece, Shape, Surface,
    model::{Original, Skeleton},
    weights::Shares,
};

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
/// Where the lightest version changes less than this, the others are left alone, relative to
/// the same.
const SLIGHT: f32 = 5e-3;
/// Skin that the bend leaves alone is this far from where it was at most, relative to the
/// same, or in the units of the creature where a limb is so thin that this is no longer sure.
const SAME: f32 = 1e-3;
const UNSURE: f32 = 3e-5;
/// How far a point may go to find the bent skin, relative to the thickness of the limb.
const FAR: f32 = 0.9;
/// The way to the bent skin leaves out anything smaller than this, relative to the thickness
/// of the limb.
const BROAD: f32 = 0.15;
/// Rounds of evening out normals for that at most.
const ROUNDS: f32 = 60.0;
/// Neighbors are taken apart by this many times their distance at most.
const STEEP: f32 = 3.0;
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
    /// The joints of the model that move, which is one if it bends. A limb that is not in the
    /// skeleton can glide, and then it takes along whatever grows from it. None if that is
    /// nothing.
    pub joints: Vec<usize>,
    /// How they are turned where the whole shape counts, from rest.
    pub turn: Quat,
    /// How far each of them goes there. A joint that only bends stays.
    pub shifts: Vec<Vec3>,
    /// For each version of the skin. None if the model has no skin.
    pub moves: Vec<Moves>,
    /// The same for plates that do not simply go along with the skeleton, by their place
    /// among the pieces of the model.
    pub plates: Vec<(usize, Vec<Moves>)>,
}

/// Around a limb that glides, the skin is dragged along this many times as far as it goes.
const DRAG: f32 = 2.5;

/// Rounds of spreading out the skin that is dragged.
const SLACK: usize = 30;

/// The ways a limb glides: along the bone beneath it, and around that.
pub(crate) const GLIDES: [(&str, Vec2); 4] = [
    ("glide_on", Vec2::X),
    ("glide_back", Vec2::NEG_X),
    ("glide_around", Vec2::Y),
    ("glide_around_back", Vec2::NEG_Y),
];

/// The points that a shape moves, and how they and their normals change.
pub type Moves = Vec<(u32, Vec3, Vec3)>;

/// What bends, and how.
#[derive(Clone, Copy)]
pub(crate) struct Bending<'a> {
    pub armature: &'a Armature,
    /// The same creature with the skin that it has here.
    pub cover: &'a Armature,
    pub rest: &'a Field,
    pub joints: &'a [Joint],
    pub ids: &'a [(JointId, usize)],
    pub whole: &'a Skeleton,
    pub secondary: &'a [JointId],
    /// What it is a variant of. That decides which shapes there are.
    pub original: Option<&'a Original<'a>>,
    /// Whether to leave out what hardly shows.
    pub is_whole: bool,
}

/// The shapes of every joint that folds. `ids` tells the armature's joints from the
/// model's, and `whole` is the skeleton with the secondary joints as well.
pub(crate) fn bends(of: &Bending, pieces: &[Piece]) -> Vec<Bend> {
    let Bending {
        armature,
        cover,
        rest,
        joints,
        ids,
        whole,
        secondary,
        original,
        is_whole,
    } = *of;
    let posed = |pose: &Pose| {
        let mut posed = cover.compile_posed(&armature.settled(pose)).ok()?;
        // Sculpting goes along.
        posed.set_stiff(rest.stiff().cloned());
        posed.set_clay(rest.coat().map(|coat| coat.clay().clone()));
        Some(posed)
    };
    let (first, first_joints) = match original {
        Some(original) => (original.armature, &*original.joints),
        None => (armature, joints),
    };
    let skin = pieces.iter().filter(|piece| piece.kind == Kind::Skin);
    let skin = skin.flat_map(|piece| &piece.versions);
    let still = Surface::skin(rest);
    let near = skin.map(|shape| {
        let points = shape.mesh.points.par_iter();
        let off = points.map(|p| still.distance(*p));
        (shape.mesh.neighbors(), off.collect())
    });
    let near: Vec<(Vec<Vec<u32>>, Vec<f32>)> = near.collect();
    // What is locked never needs a shape.
    let folding = ids
        .iter()
        .filter(|(id, _)| first.folds(*id) && !first.is_locked(*id))
        .filter(|(id, _)| !secondary.contains(id));
    let turns = folding.flat_map(|(id, joint)| {
        let turns = turns(first, *id, first_joints, *joint);
        turns.map(|(name, turn)| (*id, *joint, name, turn))
    });
    let turns: Vec<_> = turns.collect();
    let bends = turns.into_par_iter().filter_map(|(id, joint, name, turn)| {
        let mut pose = Pose::default();
        pose.bend(id, turn);
        // Its limits and firm flesh may stop it short.
        let settled = first.settled(&pose).rotation(id);
        if settled.angle_between(Quat::IDENTITY) < STILL {
            return None;
        }
        let turn = armature.settled(&pose).rotation(id);
        let posed = posed(&pose)?;
        let bent = Bent {
            fields: [rest, &posed],
            pivot: joints[joint].position,
            turn,
            shift: Vec3::ZERO,
            posed: Surface::skin(&posed),
            thick: armature.joint_at_rest(id).radius,
            moved: (0..joints.len())
                .map(|i| is_beyond(joints, i, joint))
                .collect(),
            glide: None,
        };
        let name = format!("{}_{name}", joints[joint].name);
        bent.bend(name, vec![joint], vec![Vec3::ZERO], pieces, &near, is_whole)
    });
    let mut bends: Vec<Bend> = bends.collect();
    let gliding = secondary.iter().filter(|id| first.glides(**id));
    let glides = gliding.flat_map(|id| GLIDES.map(|(name, way)| (*id, name, way)));
    let glides: Vec<_> = glides.collect();
    let glides = glides.into_par_iter().filter_map(|(id, name, way)| {
        let mut pose = Pose::default();
        pose.glide(id, way * armature.joint_at_rest(id).glide);
        let posed = posed(&pose)?;
        let turn = armature.turn_before(&pose, id);
        let place = |pose: &Pose, id: JointId| {
            let mut places = armature.joints(pose).into_iter();
            places.find(|(other, _)| *other == id).map(|(_, p)| p)
        };
        // What grows from the limb and is in the skeleton.
        let is_carried = |mut joint: JointId| loop {
            match armature.parent_of(joint) {
                Some(parent) if parent == id => return true,
                Some(parent) if secondary.contains(&parent) => joint = parent,
                _ => return false,
            }
        };
        let carried = ids.iter().filter(|(other, _)| !secondary.contains(other));
        let carried = carried.filter(|(other, _)| !armature.is_belly(*other) && is_carried(*other));
        let carried: Vec<_> = carried.collect();
        let shifts = carried.iter().map(|(other, _)| {
            let there = place(&pose, *other);
            there.map_or(Vec3::ZERO, |p| p - armature.joint_at_rest(*other).position)
        });
        let shifts: Vec<Vec3> = shifts.collect();
        let carried: Vec<usize> = carried.iter().map(|(_, joint)| *joint).collect();
        let start = armature.joint_at_rest(id).position;
        let bent = Bent {
            fields: [rest, &posed],
            pivot: start,
            turn,
            shift: place(&pose, id)? - start,
            posed: Surface::skin(&posed),
            thick: beneath(armature, id),
            moved: (0..joints.len())
                .map(|i| carried.iter().any(|joint| is_beyond(joints, i, *joint)))
                .collect(),
            glide: Some((armature, whole, id)),
        };
        let name = format!("{}_{name}", armature.name(id));
        bent.bend(name, carried, shifts, pieces, &near, is_whole)
    });
    bends.extend(glides.collect::<Vec<_>>());
    bends
}

/// How far a jaw is open for its shape, in radians.
const GAPING: f32 = 0.8;
/// What the name of that shape ends in.
pub(crate) const STRETCH: &str = "_stretch";

/// The shapes of skin that jaws stretch. `jaws` are their joints, for each head.
pub(crate) fn stretches(rest: &Field, jaws: &[Option<usize>], pieces: &[Piece]) -> Vec<Bend> {
    let heads = rest.heads().iter().zip(jaws);
    let bends = heads.filter_map(|(head, jaw)| {
        let (jaw, mouth) = ((*jaw)?, head.mouth?);
        let open = GAPING.min(mouth.widest());
        if mouth.folds <= 0.0 || open - mouth.open < LEAST {
            return None;
        }
        let from = |p: Vec3| head.sinking(p, open) - head.sinking(p, mouth.open);
        let skin = pieces.iter().filter(|piece| piece.kind == Kind::Skin);
        let skin = skin.flat_map(|piece| &piece.versions).map(|shape| {
            let points = shape.mesh.points.par_iter().zip(&shape.normals).enumerate();
            let moves = points.filter_map(|(i, (p, normal))| {
                let by = from(*p);
                if by.length() < SAME * head.posed.length {
                    return None;
                }
                let step = 2e-3 * head.posed.length;
                // A slope of the shape along the skin tilts the normal.
                let slope = [Vec3::X, Vec3::Y, Vec3::Z]
                    .map(|way| (from(*p + way * step) - from(*p - way * step)).dot(*normal));
                let tilted = *normal - Vec3::from(slope) / (2.0 * step);
                let along = *normal * (tilted - *normal).dot(*normal);
                Some((i as u32, by, (tilted - along).normalize() - *normal))
            });
            moves.collect()
        });
        Some(Bend {
            name: format!("{}{STRETCH}", head.name),
            joints: vec![jaw],
            turn: head.jaw_turn(open),
            shifts: vec![Vec3::ZERO],
            moves: skin.collect(),
            plates: Vec::new(),
        })
    });
    bends.collect()
}

/// How much of the shape that [stretches] makes shows with a jaw open this far.
pub(crate) fn stretched(head: &PosedHead, open: f32) -> f32 {
    let widest = head.mouth.map_or(GAPING, |mouth| mouth.widest());
    let rest = head.mouth.map_or(0.0, |mouth| mouth.open);
    ((open - rest) / (GAPING.min(widest) - rest).max(1e-3)).clamp(0.0, 1.0)
}

/// How thick the body is under a limb that glides over it.
fn beneath(armature: &Armature, id: JointId) -> f32 {
    let own = armature.joint_at_rest(id).radius;
    armature.ground_beneath(id).unwrap_or(own)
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
    /// The creature before and after.
    fields: [&'a Field; 2],
    pivot: Vec3,
    turn: Quat,
    /// How far the pivot itself goes.
    shift: Vec3,
    posed: Surface<'a>,
    thick: f32,
    /// Which joints of the model turn along.
    moved: Vec<bool>,
    /// The limb that glides, if this is no bend.
    glide: Option<(&'a Armature, &'a Skeleton, JointId)>,
}

impl Bent<'_> {
    /// How much of the way each point really goes with a limb that glides, by all joints
    /// that there are.
    fn whole_shares(&self, piece: &Piece, shape: &Shape) -> Option<Vec<f32>> {
        let (armature, whole, limb) = self.glide?;
        let (_, start) = whole.places.iter().find(|(id, _)| *id == limb)?;
        let points = shape.mesh.points.par_iter();
        let shares: Vec<Shares> = match piece.kind {
            Kind::Plate => points
                .map(|p| whole.on_solid(armature, &piece.name, *p))
                .collect(),
            _ => whole.weights(self.fields[0], &shape.mesh),
        };
        let shares = shares.iter().map(|shares| {
            let along = shares.iter();
            let along = along.filter(|(joint, _)| is_beyond(&whole.joints, *joint, *start));
            along.map(|(_, share)| share).sum()
        });
        Some(shares.collect())
    }

    /// Where a point goes that gets a share of the turn.
    fn placed(&self, p: Vec3, share: f32) -> Vec3 {
        p.lerp(
            self.pivot + self.shift + self.turn * (p - self.pivot),
            share,
        )
    }

    /// What has to be added to a point so that the skeleton takes it there.
    fn way(&self, p: Vec3, share: f32, there: Vec3) -> Vec3 {
        self.linear(share).inverse() * (there - self.placed(p, share))
    }

    /// The skin when a limb glides under it. The skin on the limb goes along, and that
    /// around it is dragged, less and less with the distance.
    fn slides(&self, shape: &Shape, near: &[Vec<u32>], whole: Vec<f32>) -> Moves {
        let points = &shape.mesh.points;
        let reach = DRAG * self.shift.length().max(1e-6);
        // How far each point is from the limb along the skin.
        let mut far: Vec<f32> = whole.iter().map(|share| (1.0 - share) * reach).collect();
        let mut open: VecDeque<usize> = (0..points.len()).filter(|i| whole[*i] > 0.0).collect();
        while let Some(i) = open.pop_front() {
            for n in near[i].iter().map(|n| *n as usize) {
                let there = far[i] + points[i].distance(points[n]);
                if there < far[n] - 1e-3 * reach {
                    far[n] = there;
                    open.push_back(n);
                }
            }
        }
        let drag = |far: f32| {
            let t = (1.0 - far / reach).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let drags: Vec<f32> = far.into_iter().map(drag).collect();
        let settled = |i: usize, there: Vec3| match drags[i] > 0.0 {
            true => self.posed.settle(there),
            false => there,
        };
        let there = (0..points.len()).into_par_iter();
        let there = there.map(|i| settled(i, self.placed(points[i], drags[i])));
        let mut there: Vec<Vec3> = there.collect();
        // Creases that open or close leave the points in heaps. Each goes to where its
        // neighbors went, more so the less it is a part of the limb itself.
        for _ in 0..SLACK {
            let next = (0..points.len()).into_par_iter().map(|i| {
                if drags[i] == 0.0 || whole[i] > 0.95 {
                    return there[i];
                }
                let ways = near[i].iter().map(|n| *n as usize);
                let ways = ways.map(|n| there[n] - points[n]);
                let even = points[i] + ways.sum::<Vec3>() / near[i].len() as f32;
                let middle = near[i].iter().map(|n| there[*n as usize]).sum::<Vec3>();
                let even = even.lerp(middle / near[i].len() as f32, 0.5);
                settled(i, there[i].lerp(even, 0.6 * (1.0 - whole[i])))
            });
            there = next.collect();
        }
        let own = self.shares(shape);
        let moves = (0..points.len()).into_par_iter().filter_map(|i| {
            let there = there[i];
            let way = self.way(points[i], own[i], there);
            let turn = Quat::IDENTITY.slerp(self.turn, own[i]);
            let normal = self.posed.gradient(there).normalize_or(Vec3::Y);
            let normal = turn.inverse() * normal - shape.normals[i];
            (way.length() > 2e-3 * self.thick).then_some((i as u32, way, normal))
        });
        moves.collect()
    }

    /// The shape, if there is anything to see.
    fn bend(
        &self,
        name: String,
        joints: Vec<usize>,
        shifts: Vec<Vec3>,
        pieces: &[Piece],
        near: &[(Vec<Vec<u32>>, Vec<f32>)],
        is_whole: bool,
    ) -> Option<Bend> {
        let skin = pieces.iter().find(|piece| piece.kind == Kind::Skin);
        let versions = skin
            .into_iter()
            .flat_map(|skin| skin.versions.iter().map(move |shape| (skin, shape)));
        let versions: Vec<_> = versions.zip(near).collect();
        // The lightest first, because it tells where there is anything to do in the others.
        let mut moves: Vec<Moves> = Vec::new();
        let mut lightest: Option<(usize, Vec<bool>)> = None;
        for ((skin, shape), (near, off)) in versions.into_iter().rev() {
            if let Some(whole) = self.whole_shares(skin, shape) {
                moves.push(self.slides(shape, near, whole));
                continue;
            }
            let quads = &shape.mesh.quads;
            let is_open = match &lightest {
                Some((count, changes)) if quads.len() % count == 0 => {
                    // Quads that were cut stay in order.
                    let parts = quads.len() / count;
                    let mut is_open = vec![false; shape.mesh.points.len()];
                    for (i, quad) in quads.iter().enumerate() {
                        if changes[i / parts] {
                            quad.iter().for_each(|i| is_open[*i as usize] = true);
                        }
                    }
                    is_open
                }
                _ => vec![true; shape.mesh.points.len()],
            };
            let (found, changed) = self.moves(shape, near, off, &is_open);
            if lightest.is_none() {
                lightest = Some((quads.len(), around(shape, near, changed)));
            }
            moves.push(found);
        }
        moves.reverse();
        let plates = pieces.iter().enumerate();
        let plates = plates.filter_map(|(i, piece)| Some((i, self.plate(piece)?)));
        let plates: Vec<_> = plates.collect();
        let most = moves
            .first()
            .into_iter()
            .flatten()
            .map(|(_, way, _)| way.length());
        let most = most.fold(0.0, f32::max);
        (!is_whole || most > SEEN * self.thick || !plates.is_empty()).then_some(Bend {
            name,
            joints,
            turn: self.turn,
            shifts,
            moves,
            plates,
        })
    }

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
        if rest.is_limb {
            // Its joints move it just as they should, if they are all there.
            let versions = piece.versions.iter().map(|shape| {
                let whole = self.whole_shares(piece, shape)?;
                let shares = self.shares(shape).into_iter().zip(whole);
                let points = shape.mesh.points.iter().zip(shares).enumerate();
                let moves = points.filter(|(_, (_, (own, whole)))| (own - whole).abs() > 1e-3);
                let moves = moves.map(|(i, (p, (own, whole)))| {
                    let normal = shape.normals[i];
                    let [own_turn, turn] =
                        [own, whole].map(|share| Quat::IDENTITY.slerp(self.turn, share));
                    let way = self.way(*p, own, self.placed(*p, whole));
                    (i as u32, way, own_turn.inverse() * turn * normal - normal)
                });
                Some(moves.collect::<Moves>())
            });
            let versions = versions.collect::<Option<Vec<Moves>>>()?;
            return versions
                .iter()
                .any(|moves| !moves.is_empty())
                .then_some(versions);
        }
        let turn = posed.turn * rest.turn.inverse();
        let mut most: f32 = 0.0;
        let versions = piece.versions.iter().map(|shape| {
            let points = shape.mesh.points.iter().zip(self.shares(shape));
            let points = points.zip(&shape.normals).enumerate();
            let moves = points.map(|(i, ((p, share), normal))| {
                let linear = self.linear(share);
                let there = posed.origin + turn * (*p - rest.origin);
                let away = there - (self.pivot + self.shift * share + linear * (*p - self.pivot));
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

    /// What the points that are open do, and which ones differ from what the skeleton does
    /// alone. `off` is how far each of them is outside of the resting skin.
    fn moves(
        &self,
        shape: &Shape,
        near: &[Vec<u32>],
        off: &[f32],
        is_open: &[bool],
    ) -> (Moves, Vec<bool>) {
        let points = &shape.mesh.points;
        let shares = self.shares(shape);
        let bent = |i: usize| {
            let turned = self.pivot + self.shift + self.turn * (points[i] - self.pivot);
            points[i].lerp(turned, shares[i])
        };
        let turn = |i: usize| Quat::IDENTITY.slerp(self.turn, shares[i]);
        let outward = broad_normals(shape, near, BROAD * self.thick);
        let found: Vec<Option<f32>> = (0..points.len())
            .into_par_iter()
            .map(|i| {
                if !is_open[i] {
                    return Some(0.0);
                }
                let there = bent(i);
                // Next to a toe, no quad of the body is exactly where the skin is. What
                // counts is whether the bend changes that.
                let is_stiff = shares[i] < 1e-3 || shares[i] > 1.0 - 1e-3;
                let same = UNSURE.max(SAME * self.thick);
                if is_stiff && (self.posed.distance(there) - off[i]).abs() < same {
                    return Some(0.0);
                }
                // Lips that touch have no skin of their own there.
                let is_plain = off[i].abs() < 0.02 * self.thick;
                let height = self.height(there, turn(i) * outward[i]);
                height.filter(|_| is_plain).map(|height| height + off[i])
            })
            .collect();
        let mut heights: Vec<f32> = found.iter().map(|h| h.unwrap_or(0.0)).collect();
        let is_hidden = |i: usize| found[i].is_none();
        // From its border inward, or the middle of a wide crease would hardly be reached.
        let mut left: Vec<usize> = (0..points.len()).filter(|i| is_hidden(*i)).collect();
        let mut is_known: Vec<bool> = found.iter().map(Option::is_some).collect();
        loop {
            let next = left.iter().filter_map(|i| {
                let known = near[*i]
                    .iter()
                    .map(|n| *n as usize)
                    .filter(|n| is_known[*n]);
                let known: Vec<f32> = known.map(|n| heights[n]).collect();
                let even = known.iter().sum::<f32>() / known.len() as f32;
                (!known.is_empty()).then_some((*i, even))
            });
            let next: Vec<(usize, f32)> = next.collect();
            if next.is_empty() {
                break;
            }
            for (i, height) in next {
                (heights[i], is_known[i]) = (height, true);
            }
            left.retain(|i| !is_known[*i]);
        }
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
        calm(&mut heights, &outward, points, near);
        let coat = self.fields[1].coat();
        let held = |i: usize| coat.and_then(|coat| coat.held(points[i]));
        let held: Vec<_> = (0..points.len()).into_par_iter().map(held).collect();
        // Solid clay goes along as a whole.
        let hold = |i: usize, there: Vec3| match held[i] {
            Some((place, _, share)) => there.lerp(place, share),
            None => there,
        };
        let out = |i: usize| turn(i) * outward[i] * heights[i];
        let goes = |i: usize| hold(i, bent(i) + out(i));
        let moves = (0..points.len()).into_par_iter().filter_map(|i| {
            let there = goes(i);
            if there.distance(bent(i)) < 2e-3 * self.thick {
                return None;
            }
            // The skeleton will turn it, so that is taken back first.
            let way = self.linear(shares[i]).inverse() * (there - bent(i));
            let normal = match found[i] {
                Some(_) => self.posed.gradient(there).normalize_or(Vec3::Y),
                None => turn(i) * shape.normals[i],
            };
            let normal = match held[i] {
                Some((_, turned, share)) => normal.lerp(turned * shape.normals[i], share),
                None => normal,
            };
            let normal = normal.normalize_or(Vec3::Y);
            let normal = turn(i).inverse() * normal - shape.normals[i];
            Some((i as u32, way, normal))
        });
        let changed = (0..points.len()).map(|i| {
            let is_bent = shares[i] > 1e-3 && shares[i] < 1.0 - 1e-3;
            is_bent || is_hidden(i) || goes(i).distance(bent(i)) > SLIGHT * self.thick
        });
        (moves.collect(), changed.collect())
    }
}

/// Which way is out, without small things such as veins, creases and scars. The sides of those
/// face any way, and points that look for the bent skin along them would end up all over it.
fn broad_normals(shape: &Shape, near: &[Vec<u32>], size: f32) -> Vec<Vec3> {
    let points = &shape.mesh.points;
    let sides = points.par_iter().zip(near).map(|(p, near)| {
        let sides = near.iter().map(|n| points[*n as usize].distance(*p));
        sides.sum::<f32>() / near.len().max(1) as f32
    });
    let side = sides.sum::<f32>() / points.len().max(1) as f32;
    let rounds = (size / side.max(1e-9)).powi(2).min(ROUNDS) as usize;
    let mut broad = shape.normals.clone();
    for _ in 0..rounds {
        let next = near.par_iter().enumerate().map(|(i, near)| {
            let around: Vec3 = near.iter().map(|n| broad[*n as usize]).sum();
            0.5 * broad[i] + 0.5 * around / near.len().max(1) as f32
        });
        broad = next.collect();
    }
    let broad = broad.into_iter().zip(&shape.normals);
    broad.map(|(broad, own)| broad.normalize_or(*own)).collect()
}

/// Brings heights down until no side of a quad gets much longer than [`STEEP`] times what it is.
/// Skin that ends up inside of other flesh, or in a deep crease, would tear otherwise.
fn calm(heights: &mut [f32], outward: &[Vec3], points: &[Vec3], near: &[Vec<u32>]) {
    let most = near.par_iter().enumerate().map(|(i, near)| {
        let sides = near.iter().map(|n| {
            // Ways that spread carry neighbors apart the further they go.
            let spread = outward[i].distance(outward[*n as usize]).max(1e-6);
            STEEP * points[i].distance(points[*n as usize]) / spread
        });
        sides.fold(f32::INFINITY, f32::min)
    });
    let most: Vec<f32> = most.collect();
    for (height, most) in heights.iter_mut().zip(most) {
        *height = height.clamp(-most, most);
    }
    let mut open: VecDeque<usize> = (0..points.len()).collect();
    while let Some(i) = open.pop_front() {
        for n in near[i].iter().map(|n| *n as usize) {
            let step = STEEP * points[i].distance(points[n]);
            let [low, high] = [heights[i].min(0.0) - step, heights[i].max(0.0) + step];
            let there = heights[n].clamp(low, high);
            if (there - heights[n]).abs() > 1e-2 * step {
                heights[n] = there;
                open.push_back(n);
            }
        }
    }
}

/// Which quads have a point that changed, or are next to one that has.
fn around(shape: &Shape, near: &[Vec<u32>], changed: Vec<bool>) -> Vec<bool> {
    let is_near = (0..changed.len()).map(|i| {
        let mut beside = near[i].iter().map(|n| changed[*n as usize]);
        changed[i] || beside.any(|is| is)
    });
    let is_near: Vec<bool> = is_near.collect();
    let quads = shape.mesh.quads.iter();
    let touches = quads.map(|quad| quad.iter().any(|i| is_near[*i as usize]));
    touches.collect()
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
