//! The moves of a creature, as other tools play them: how every joint of the skeleton is
//! turned at each frame, and how strong each shape is.

use std::f32::consts::PI;

use flesh_kernel::{Armature, Field, Floor, JointId, Move, Pose, Quat, Vec3};
use rayon::prelude::*;

use crate::{
    Bend, Model,
    bends::{Fold, GLIDES, folds},
    expressions::{is_sided, own_turns},
    model::{Original, Skeleton, secondary},
};

/// Joints that turn less than this, in radians, or move less than this part of the size of
/// the creature stay as they are.
const STILL: f32 = 1e-4;

/// A move, worked out for every frame.
#[derive(Clone, Debug)]
pub struct Clip {
    pub name: String,
    /// How long it is. There is a pose for each frame, and one for the end.
    pub frames: u32,
    /// The joints that move.
    pub tracks: Vec<Track>,
    /// Which [bends](Model::bends) show, and how strong they are at each frame, from 0 to 1.
    pub bends: Vec<(usize, Vec<f32>)>,
    /// The same for [what a face does](Model::faces).
    pub faces: Vec<(usize, Vec<f32>)>,
}

/// How a joint moves, relative to its parent.
#[derive(Clone, Debug)]
pub struct Track {
    pub joint: usize,
    pub turns: Vec<Quat>,
    /// Empty if it only turns.
    pub places: Vec<Vec3>,
}

impl Model {
    /// Adds moves that the creature can make, on a floor if there is one. The rest is what
    /// the model was made from.
    pub fn add_moves(
        &mut self,
        armature: &Armature,
        original: Option<&Armature>,
        rest: &Field,
        moves: &[Move],
        floor: Option<&Floor>,
    ) {
        if moves.is_empty() {
            return;
        }
        let secondary = secondary(armature);
        let original = original.and_then(|original| Original::new(original, armature));
        let first = original.as_ref().map_or(armature, |first| first.armature);
        let mover = Mover {
            armature,
            floor,
            rest,
            folds: folds(rest),
            skeleton: Skeleton::new([armature, first], rest, &secondary),
            secondary,
        };
        let clips = moves.iter().filter_map(|one| mover.clip(self, one));
        self.clips = clips.collect();
    }
}

struct Mover<'a> {
    armature: &'a Armature,
    floor: Option<&'a Floor>,
    rest: &'a Field,
    folds: Vec<Fold>,
    /// Has the same joints as the model.
    skeleton: Skeleton,
    secondary: Vec<JointId>,
}

impl Mover<'_> {
    fn clip(&self, model: &Model, one: &Move) -> Option<Clip> {
        let poses = (0..=one.frames).map(|frame| self.pose(one, frame));
        let poses: Vec<[Pose; 2]> = poses.collect::<Option<_>>()?;
        let placed: Vec<_> = poses.iter().map(|[_, bare]| self.placed(bare)).collect();
        let far = STILL * self.rest.bounding_sphere().1;
        let tracks = model.joints.iter().enumerate().filter_map(|(joint, own)| {
            // How a joint that is turned and placed like this is so for its parent.
            let within = |turned: &[(Quat, Vec3)]| {
                let (turn, place) = turned[joint];
                let turn = turn * own.turn;
                own.parent.map_or((turn, place), |parent| {
                    let (on, from) = turned[parent];
                    let back = (on * model.joints[parent].turn).inverse();
                    (back * turn, back * (place - from))
                })
            };
            let at_rest = model.joints.iter().map(|j| (Quat::IDENTITY, j.position));
            let (turn, place) = within(&at_rest.collect::<Vec<_>>());
            let (turns, places): (Vec<_>, Vec<_>) = placed.iter().map(|all| within(all)).unzip();
            let is_shifted = places.iter().any(|at: &Vec3| at.distance(place) > far);
            let is_turned = turns.iter().any(|to: &Quat| to.angle_between(turn) > STILL);
            (is_shifted || is_turned).then_some(Track {
                joint,
                turns,
                places: if is_shifted { places } else { Vec::new() },
            })
        });
        let shown = |strengths: &Vec<f32>| strengths.iter().any(|share| *share > STILL);
        let is_fold = |bend: &Bend| self.folds.iter().any(|fold| fold.name == bend.name);
        let posed = model.bends.iter().any(is_fold).then(|| {
            let fields = poses.par_iter();
            let fields = fields.map(|[_, bare]| self.armature.compile_posed(bare).ok());
            fields.collect::<Vec<_>>()
        });
        let bends = model.bends.iter().enumerate().map(|(i, bend)| {
            let fold = self.folds.iter().find(|fold| fold.name == bend.name);
            if let (Some(fold), Some(posed)) = (fold, &posed) {
                let shut = |field: &Option<Field>| field.as_ref().map_or(0.0, |f| fold.shut(f));
                return (i, posed.iter().map(shut).collect());
            }
            let strengths = poses.iter().map(|[_, bare]| self.bent(bend, bare));
            (i, strengths.collect())
        });
        let faces = model.faces.iter().enumerate().map(|(i, face)| {
            let strengths = poses.iter().map(|[whole, _]| expressed(whole, &face.name));
            (i, strengths.collect())
        });
        Some(Clip {
            name: one.name.to_string(),
            frames: one.frames,
            tracks: tracks.collect(),
            bends: bends.filter(|(_, strengths)| shown(strengths)).collect(),
            faces: faces.filter(|(_, strengths)| shown(strengths)).collect(),
        })
    }

    /// The creature at a frame, and the same without its expressions. Their shapes hold all
    /// that those do, also to the bones.
    fn pose(&self, one: &Move, frame: u32) -> Option<[Pose; 2]> {
        // What loops is at its start again after its last frame, and the clip ends there.
        let pose = one.at(self.armature, self.floor, frame as f32)?;
        let mut bare = pose.clone();
        for (name, _) in pose.expressions() {
            bare.express(name, 0.0);
        }
        let bare = self.armature.settled(&bare);
        Some([pose, bare])
    }

    /// How each joint is turned from rest in the world, and where it is.
    fn placed(&self, pose: &Pose) -> Vec<(Quat, Vec3)> {
        let joints = &self.skeleton.joints;
        let mut own = own_turns(
            self.armature,
            &self.secondary,
            &self.skeleton,
            self.rest,
            pose,
        );
        for limb in &self.skeleton.limbs {
            let way = (limb.ends[1] - limb.ends[0]).normalize_or(Vec3::Y);
            let twist = twist(pose.rotation(limb.id), way);
            let wring = self.armature.joint_at_rest(limb.id).wring;
            for (joint, share) in limb.along_joints(wring) {
                own[joint] = Quat::from_axis_angle(way, twist * share);
            }
        }
        // Joints of the body are where the body has them, also if a bone gets longer or a limb
        // that is not in the skeleton takes them along.
        let mut body = vec![None; joints.len()];
        let places = self.armature.joints(pose);
        for (id, joint) in &self.skeleton.places {
            if self.secondary.contains(id) || self.armature.is_belly(*id) {
                continue;
            }
            let turn = self.armature.turn_before(pose, *id) * pose.rotation(*id);
            let place = places.iter().find(|(other, _)| other == id);
            body[*joint] = place.map(|(_, place)| (turn.normalize(), *place));
        }
        let mut placed: Vec<(Quat, Vec3)> = Vec::new();
        for (i, joint) in joints.iter().enumerate() {
            // Parents come first.
            let on = joint.parent.map(|parent| {
                let (turn, place) = placed[parent];
                let along = joint.position - joints[parent].position;
                (turn * own[i], place + turn * along)
            });
            let at = body[i].or(on);
            placed.push(at.unwrap_or((own[i], joint.position)));
        }
        placed
    }

    /// How much of the shape of a bend shows in a pose.
    fn bent(&self, bend: &Bend, pose: &Pose) -> f32 {
        let own = |name: &str| self.armature.find(name);
        let glide = GLIDES.iter().find_map(|(name, way)| {
            let limb = bend.name.strip_suffix(name)?.strip_suffix('_')?;
            Some((own(limb)?, *way))
        });
        if let Some((limb, way)) = glide.filter(|(limb, _)| self.secondary.contains(limb)) {
            let most = self.armature.joint_at_rest(limb).glide;
            let far = (pose.glided(limb) / most.max(1e-6)).dot(way);
            return far.clamp(0.0, 1.0);
        }
        let Some(id) = bend.joints.first().and_then(|joint| {
            let mut places = self.skeleton.places.iter();
            // Joints that are not in the skeleton have the place of another.
            places.find(|(id, place)| place == joint && !self.secondary.contains(id))
        }) else {
            return 0.0;
        };
        let (axis, whole) = bend.turn.to_axis_angle();
        (twist(pose.rotation(id.0), axis) / whole.max(1e-6)).clamp(0.0, 1.0)
    }
}

/// How far something is turned about an axis, in radians, up to half a turn either way.
fn twist(turn: Quat, axis: Vec3) -> f32 {
    let along = turn.xyz().dot(axis);
    if along.hypot(turn.w) < 1e-3 {
        // Of half a turn to the side, nothing says how much is about it.
        return 0.0;
    }
    let half = along.atan2(turn.w);
    2.0 * (half - PI * (half / PI).round())
}

/// How much there is of an expression whose [shape](crate::Face) has this name. One with two
/// sides has a shape for each.
fn expressed(pose: &Pose, shape: &str) -> f32 {
    let expressions = pose.expressions().iter();
    let share = expressions.filter_map(|(name, [left, right])| {
        match (shape.strip_prefix(&**name)?, is_sided(name)) {
            ("Left", true) => Some(*left),
            ("Right", true) => Some(*right),
            ("", false) => Some(0.5 * (left + right)),
            _ => None,
        }
    });
    share.sum()
}
