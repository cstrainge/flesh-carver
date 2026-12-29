//! What a creature can do, as shapes for other tools. Face capture finds them by name and
//! sets how strong each is.
//!
//! It knows nothing of bones, so a shape holds all that an expression does: also the jaw, the
//! lids, where the eyes look and the joints that bend. Whoever also turns the bone of a jaw or a
//! lid gets both, one on top of the other.

use flesh_kernel::{Armature, CAPTURED, Expression, Field, JointId, Pose, PosedEye, Quat, Vec3};
use rayon::prelude::*;

use crate::{Kind, Moves, Piece, Shape, model::Skeleton};

/// Points that go no further than this, relative to the size of the creature, stay.
const SEEN: f32 = 2e-5;

/// An expression that is fully there, as a shape that is added to the resting creature.
#[derive(Clone, Debug)]
pub struct Face {
    /// The name in the creature's file. Those that face capture knows with two sides end in
    /// `Left` or `Right`.
    pub name: String,
    /// The pieces of the model that it moves, and what it does with every version of them.
    pub moves: Vec<(usize, Vec<Moves>)>,
}

/// The shapes of all expressions. `rest` is the creature at rest, and `ajar` the same with
/// the open mouths that the skin was made with.
pub(crate) fn faces(
    armature: &Armature,
    secondary: &[JointId],
    skeleton: &Skeleton,
    [rest, ajar]: [&Field; 2],
    pieces: &[Piece],
) -> Vec<Face> {
    let shapes = armature.expressions().iter().flat_map(|expression| {
        let name = &expression.name;
        if is_sided(name) {
            let sides = [("Left", [1.0, 0.0]), ("Right", [0.0, 1.0])];
            let sides = sides.map(|(side, shares)| (expression, format!("{name}{side}"), shares));
            sides.to_vec()
        } else {
            vec![(expression, name.to_string(), [1.0; 2])]
        }
    });
    let shapes: Vec<_> = shapes.collect();
    let least = SEEN * rest.bounding_sphere().1;
    let shapes = shapes
        .into_par_iter()
        .filter_map(|(expression, name, shares)| {
            let mut pose = Pose::default();
            pose.express_sides(&expression.name, shares);
            let pulled = pulled(armature, expression, &pose)?;
            let turns = turns(armature, secondary, skeleton, rest, &pose);
            let moves = pieces.iter().enumerate().map(|(i, piece)| {
                let versions = piece.versions.iter();
                let versions = versions.map(|shape| match piece.kind {
                    Kind::Skin => moved(shape, Some((&pulled, ajar)), &turns, least),
                    _ => moved(shape, None, &turns, least),
                });
                (i, versions.collect::<Vec<_>>())
            });
            let is_still = |(_, versions): &(usize, Vec<Moves>)| versions.iter().all(Vec::is_empty);
            let moves: Vec<_> = moves.filter(|moves| !is_still(moves)).collect();
            // What the creature has nothing for would only be in the way.
            (!moves.is_empty()).then_some(Face { name, moves })
        });
    shapes.collect()
}

/// Whether an expression has a shape for each side, because face capture does.
pub(crate) fn is_sided(name: &str) -> bool {
    let mut known = CAPTURED.iter();
    known.any(|(known, has_sides, _)| *has_sides && *known == name)
}

/// The resting creature with only its skin pulled.
fn pulled(armature: &Armature, expression: &Expression, pose: &Pose) -> Option<Field> {
    let mut still = armature.clone();
    still.set_expression(Expression {
        name: expression.name.clone(),
        ..Expression::default()
    });
    still.compile_posed(pose).ok()
}

/// How a joint of the model turns things, and where it takes what was in the middle of the
/// world.
#[derive(Clone, Copy)]
struct Turned {
    turn: Quat,
    shift: Vec3,
}

impl Turned {
    fn put(self, p: Vec3) -> Vec3 {
        self.turn * p + self.shift
    }
}

/// How every joint of the model is turned in a pose, about its own place and with all that
/// it is on.
fn turns(
    armature: &Armature,
    secondary: &[JointId],
    skeleton: &Skeleton,
    rest: &Field,
    pose: &Pose,
) -> Vec<Turned> {
    let pose = &armature.settled(&armature.expressed(pose));
    let own = own_turns(armature, secondary, skeleton, rest, pose);
    let mut turns: Vec<Turned> = Vec::new();
    for (joint, turn) in skeleton.joints.iter().zip(own) {
        // Parents come first.
        let on = joint.parent.map_or(
            Turned {
                turn: Quat::IDENTITY,
                shift: Vec3::ZERO,
            },
            |parent| turns[parent],
        );
        let turn = on.turn * turn;
        let shift = on.put(joint.position) - turn * joint.position;
        turns.push(Turned { turn, shift });
    }
    turns
}

/// How a settled pose without expressions turns every joint of the model by itself.
pub(crate) fn own_turns(
    armature: &Armature,
    secondary: &[JointId],
    skeleton: &Skeleton,
    rest: &Field,
    pose: &Pose,
) -> Vec<Quat> {
    let mut own = vec![Quat::IDENTITY; skeleton.joints.len()];
    for (id, joint) in &skeleton.places {
        if !secondary.contains(id) && !armature.is_belly(*id) {
            own[*joint] = pose.rotation(*id);
        }
    }
    for (head, jaw) in rest.heads().iter().zip(&skeleton.jaws) {
        if let (Some(jaw), Some(open)) = (jaw, pose.opening(&head.name)) {
            let axis = head.posed.turn * Vec3::X;
            own[*jaw] = Quat::from_axis_angle(axis, open - head.rest_open);
        }
    }
    for (eye, joints) in rest.eyes().iter().zip(&skeleton.eyes) {
        let open = pose.opening(&eye.name);
        for (i, (joint, shut)) in joints.lids.iter().zip(eye.shutting()).enumerate() {
            let lid = pose.opening(&format!("{}.lid{}", eye.name, i + 1));
            let at_rest = eye.lids[i].open;
            if let Some(open) = lid.or(open)
                && at_rest > 0.0
            {
                let share = 1.0 - open.clamp(0.0, 1.0) / at_rest;
                own[*joint] = Quat::from_scaled_axis(shut.to_scaled_axis() * share);
            }
        }
        if let Some(ball) = joints.ball {
            own[ball] = look(armature, eye, pose);
        }
    }
    own
}

/// How a pose turns an eyeball that is at rest.
fn look(armature: &Armature, eye: &PosedEye, pose: &Pose) -> Quat {
    let to = |part: &str| {
        let name = format!("{}.{part}", eye.name);
        let at_rest = armature.resting_opening(&name);
        pose.opening(&name).or(at_rest).unwrap_or(0.0)
    };
    let gaze = eye.gaze_to(flesh_kernel::Vec2::new(to("look_front"), to("look_up")));
    (gaze * eye.gaze.inverse()).normalize()
}

/// What happens to the points of a shape. For skin, `pulled` is the field that pulls at it
/// and the one that it was made from.
fn moved(shape: &Shape, pulled: Option<(&Field, &Field)>, turns: &[Turned], least: f32) -> Moves {
    let mesh = &shape.mesh;
    let stretched = pulled.map(|(pulled, ajar)| {
        let points = mesh.points.par_iter().enumerate();
        let points = points.map(|(i, p)| {
            // Lips that are shut are in one place, but they were apart when they were made.
            let made = shape.open.get(i).copied().unwrap_or(*p);
            pulled.tugged(*p, |head| {
                let head = &ajar.heads()[head];
                let mouth = head.mouth.as_ref();
                mouth.is_some_and(|mouth| mouth.is_on_jaw(head.inside(made)))
            })
        });
        let mut there = mesh.clone();
        there.points = points.collect();
        (mesh.normals(), there.normals(), there.points)
    });
    let points = mesh.points.iter().enumerate();
    let moves = points.filter_map(|(i, p)| {
        let mut to = *p;
        let mut normal = shape.normals[i];
        if let Some((before, after, points)) = &stretched {
            to = points[i];
            normal = (normal + after[i] - before[i]).normalize_or(normal);
        }
        let weights = &shape.weights[i];
        let there: Vec3 = weights.iter().map(|(j, w)| turns[*j].put(to) * *w).sum();
        let out: Vec3 = weights
            .iter()
            .map(|(j, w)| turns[*j].turn * normal * *w)
            .sum();
        let by = there - *p;
        let out = out.normalize_or(normal) - shape.normals[i];
        (by.length() > least).then_some((i as u32, by, out))
    });
    moves.collect()
}
