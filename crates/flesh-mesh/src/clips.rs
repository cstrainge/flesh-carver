//! The moves of a creature, as other tools play them: how every joint of the skeleton is
//! turned at each frame, and how strong each shape is.

use std::f32::consts::PI;

use flesh_kernel::{Armature, Field, Floor, JointId, Move, Pose, Quat, Take, Vec3};

use rayon::prelude::*;

use crate::{
    Bend, Model, StripBone,
    bends::{GLIDES, STRETCH, stretched},
    expressions::{is_sided, own_turns},
    maps::HashMap,
    model::{Original, Skeleton, secondary},
};

/// Joints that turn less than this, in radians, or move less than this part of the size of
/// the creature stay as they are.
const STILL: f32 = 1e-4;

/// What comes after the name of the joint that a bone leads to, in the name of the one that
/// moves the soft flesh around it. See [`Armature::lumps`].
pub const JIGGLE: &str = "_jiggle";

/// A move, worked out for every frame.
#[derive(Clone, Debug)]
pub struct Clip {
    pub name: String,
    /// How long it is. There is a pose for each frame, and one for the end.
    pub frames: u32,
    /// Whether it goes on from its start when it is over. The last pose is the first then.
    pub loops: bool,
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
        self.add_moves_with(armature, original, rest, moves, floor, None);
    }

    /// The same for a creature with [`Strips`](crate::Strips) that have bones of their own.
    /// `strip_bones` says where those are on posed flesh, in any order. Without it, they are
    /// stiff on the joint they grow from.
    pub fn add_moves_with(
        &mut self,
        armature: &Armature,
        original: Option<&Armature>,
        rest: &Field,
        moves: &[Move],
        floor: Option<&Floor>,
        strip_bones: Option<&StripBones>,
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
            skeleton: Skeleton::new([armature, first], rest, &secondary),
            secondary,
            strip_bones,
        };
        let clips = moves.iter().filter_map(|one| mover.clip(self, one));
        self.clips = clips.collect();
    }
}

/// Where the bones of strips are on posed flesh.
pub type StripBones<'a> = dyn Fn(&Field) -> Vec<StripBone> + Sync + 'a;

struct Mover<'a> {
    armature: &'a Armature,
    floor: Option<&'a Floor>,
    rest: &'a Field,
    /// Has the same joints as the model.
    skeleton: Skeleton,
    secondary: Vec<JointId>,
    strip_bones: Option<&'a StripBones<'a>>,
}

impl Mover<'_> {
    fn clip(&self, model: &Model, one: &Move) -> Option<Clip> {
        // Limbs that are loose swing as they do on the timeline, and soft flesh jiggles if it
        // has bones for that.
        let lumps = self.lumps();
        let mut firm = self.armature.clone();
        if lumps.is_empty() {
            firm.set_jiggle(0.0);
        }
        let take = Take::has_any(&firm)
            .then(|| Take::work_out(&firm, one, self.floor, None, |_| true))
            .flatten();
        let poses = (0..=one.frames).map(|frame| self.pose(one, take.as_ref(), frame));
        let poses: Vec<[Pose; 2]> = poses.collect::<Option<_>>()?;
        let placed = poses.iter().enumerate().map(|(frame, [_, bare])| {
            let mut placed = self.placed(bare);
            if let Some(take) = take.as_ref().filter(|_| !lumps.is_empty()) {
                // The pose has its sway already.
                if let Ok(body) = self.armature.compile_posed(bare) {
                    let ids: Vec<JointId> = lumps.iter().map(|(_, id)| *id).collect();
                    let away = take.lumps(self.armature, &body, &ids, frame as f32);
                    for ((joint, _), away) in lumps.iter().zip(away) {
                        placed[*joint].1 += away;
                    }
                }
            }
            placed
        });
        let mut placed: Vec<_> = placed.collect();
        placed
            .par_iter_mut()
            .zip(&poses)
            .for_each(|(placed, [_, bare])| {
                self.place_strips(model, bare, placed);
            });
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
        let bends = model.bends.iter().enumerate().map(|(i, bend)| {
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
            loops: one.loops,
            tracks: tracks.collect(),
            bends: bends.filter(|(_, strengths)| shown(strengths)).collect(),
            faces: faces.filter(|(_, strengths)| shown(strengths)).collect(),
        })
    }

    /// The joints that move soft flesh, and those that its bones lead to.
    fn lumps(&self) -> Vec<(usize, JointId)> {
        let joints = self.skeleton.joints.iter().enumerate();
        let lumps = joints.filter_map(|(i, joint)| {
            let bone = joint.name.strip_suffix(JIGGLE)?;
            Some((i, self.armature.find(bone)?))
        });
        lumps.collect()
    }

    /// The creature at a frame, and the same without its expressions. Their shapes hold all
    /// that those do, also to the bones.
    fn pose(&self, one: &Move, take: Option<&Take>, frame: u32) -> Option<[Pose; 2]> {
        // What loops is at its start again after its last frame, and the clip ends there.
        let mut pose = one.at(self.armature, self.floor, frame as f32)?;
        if let Some(take) = take {
            pose = take.sway(frame as f32).pose(self.armature, &pose);
        }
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

    /// Adds where the joints of strips are, which come after all others.
    fn place_strips(&self, model: &Model, pose: &Pose, placed: &mut Vec<(Quat, Vec3)>) {
        let rest = &model.joints;
        let first = placed.len();
        for joint in &rest[first..] {
            let on = joint.parent.unwrap_or(0);
            let (turn, place) = placed[on];
            placed.push((turn, place + turn * (joint.position - rest[on].position)));
        }
        let Some(find) = self.strip_bones.filter(|_| rest.len() > first) else {
            return;
        };
        let Ok(mut flesh) = self.armature.compile_posed(pose) else {
            return;
        };
        flesh.set_clay(self.rest.coat().map(|coat| coat.clay().clone()));
        let found = find(&flesh);
        let found: HashMap<_, _> = found.iter().map(|bone| (&*bone.name, bone)).collect();
        for (joint, placed) in rest.iter().zip(placed).skip(first) {
            if let Some(bone) = found.get(&*joint.name) {
                *placed = ((bone.turn * joint.turn.inverse()).normalize(), bone.root);
            }
        }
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
        let head = bend.name.strip_suffix(STRETCH).and_then(|name| {
            let mut heads = self.rest.heads().iter();
            heads.find(|head| *head.name == *name)
        });
        if let Some(head) = head {
            return pose
                .opening(&head.name)
                .map_or(0.0, |open| stretched(head, open));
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
