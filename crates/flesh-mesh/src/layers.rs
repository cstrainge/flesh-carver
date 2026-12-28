//! Splits a creature into what is hard and what is soft, for engines that draw flesh in
//! their own way, such as mist or slime around a skeleton.

use flesh_kernel::{Armature, Field, JointId, Quat, Vec3};
use glam::Vec2;
use rayon::prelude::*;

use crate::{
    Bend, Face, Kind, MeshError, Model, Moves, Shape,
    model::{Layer, Original, Skeleton, secondary},
};

/// The layers that things are in if nobody chose another.
const BONES: &str = "bones";
const FLESH: &str = "flesh";
/// Flesh over a solid limb is this many times as thick as the limb.
const COVER: f32 = 1.7;
/// Where there is no bone, flesh that is drawn tight keeps this much of its thickness.
const CORE: f32 = 0.35;
/// How thick tight flesh is on the bones, and how wide it spans the gaps between them,
/// relative to the size of the creature.
const TIGHT: f32 = 0.004;
const SPAN: f32 = 0.03;
/// Rounds of bringing the skin to the bones.
const STEPS: usize = 24;
/// Rounds of evening out how it is spread on them.
const EVEN: usize = 6;

impl Model {
    /// The creature in layers with the same skeleton and the same clip: `bones`, which is
    /// everything hard, also where it is deep in the flesh, and `flesh`. That is a closed
    /// shell, which also covers solid limbs that something else grows from. Those that end
    /// in the open, like claws, stay bare. Hard things go to the
    /// [layer](Armature::export_layer) that was chosen for them instead, if there is one.
    ///
    /// The flesh has a shape called `tight` that draws it onto the bones, and it knows the
    /// [`depths`](Shape::depths) of its points. `original` is as for a
    /// [variant](Self::variant).
    pub fn layers(
        name: &str,
        armature: &Armature,
        original: Option<&Armature>,
        flesh: &Field,
    ) -> Result<Vec<(String, Self)>, MeshError> {
        let secondary = &secondary(armature);
        let original = original.and_then(|original| Original::new(original, armature));
        let original = original.as_ref();
        let first = original.map_or(armature, |first| first.armature);
        let skeleton = || Skeleton::new([armature, first], flesh, secondary).like(original);
        let build = |cover: &Armature, field: &Field, skeleton: Skeleton, layer: Layer| {
            let covers = [armature, cover];
            Self::build(name, covers, original, field, skeleton, secondary, layer)
        };
        let covered = covered(armature);
        let bones = || build(armature, flesh, skeleton(), Layer::Bones);
        let soft = || {
            let Some(cover) = &covered else {
                return build(armature, flesh, skeleton(), Layer::Flesh);
            };
            let mut field = cover.compile().map_err(|e| MeshError(e.to_string()))?;
            field.set_stiff(flesh.stiff().cloned());
            field.set_clay(flesh.coat().map(|coat| coat.clay().clone()));
            field.wear(flesh.hide().cloned());
            let skeleton = skeleton().wearing(armature, &field);
            build(cover, &field, skeleton, Layer::Flesh)
        };
        let (bones, soft) = rayon::join(bones, soft);
        let (mut bones, mut soft) = (bones?, soft?);
        let tight = Tight::new(armature, flesh, &soft.open);
        let mut moves = Vec::new();
        for piece in soft.pieces.iter_mut().filter(|p| p.kind == Kind::Skin) {
            moves.extend(piece.versions.iter_mut().map(|shape| tight.wrap(shape)));
        }
        let shape = |moves| Bend {
            name: "tight".into(),
            joints: Vec::new(),
            turn: Quat::IDENTITY,
            shifts: Vec::new(),
            moves,
            plates: Vec::new(),
        };
        // The bones have a pause for it in their clip.
        bones.bends.push(shape(Vec::new()));
        soft.bends.push(shape(moves));
        let mut layers = vec![(FLESH.to_owned(), soft)];
        for (index, piece) in bones.pieces.iter().enumerate() {
            let part = match piece.kind {
                Kind::Tooth => piece.name.trim_end_matches("_teeth"),
                _ => &piece.name,
            };
            let layer = armature.export_layer(part).unwrap_or(BONES);
            let place = layers.iter().position(|(name, _)| name == layer);
            let place = place.unwrap_or_else(|| {
                layers.push((layer.to_owned(), bones.without_pieces()));
                layers.len() - 1
            });
            layers[place].1.take_piece(&bones, index);
        }
        Ok(layers)
    }

    /// The skeleton and its clip, with nothing on it.
    fn without_pieces(&self) -> Self {
        let bends = self.bends.iter().map(|bend| Bend {
            plates: Vec::new(),
            ..bend.clone()
        });
        let faces = self.faces.iter().map(|face| Face {
            name: face.name.clone(),
            moves: Vec::new(),
        });
        Self {
            pieces: Vec::new(),
            bends: bends.collect(),
            faces: faces.collect(),
            ..self.clone()
        }
    }

    /// Adds a hard piece of another layer, with what the clip does to it.
    fn take_piece(&mut self, other: &Self, index: usize) {
        for (bend, theirs) in self.bends.iter_mut().zip(&other.bends) {
            let plate = theirs.plates.iter().find(|(plate, _)| *plate == index);
            let plate = plate.map(|(_, moves)| (self.pieces.len(), moves.clone()));
            bend.plates.extend(plate);
        }
        for face in &other.faces {
            let moves = face.moves.iter().find(|(piece, _)| *piece == index);
            let Some((_, moves)) = moves else {
                continue;
            };
            let moves = (self.pieces.len(), moves.clone());
            // One layer has no shape for what only another does.
            match self.faces.iter_mut().find(|own| own.name == face.name) {
                Some(own) => own.moves.push(moves),
                None => self.faces.push(Face {
                    name: face.name.clone(),
                    moves: vec![moves],
                }),
            }
        }
        self.pieces.push(other.pieces[index].clone());
    }
}

/// Whether something grows from a solid piece.
fn is_covered(armature: &Armature, joints: &[JointId], first: JointId) -> bool {
    let piece = armature.solid_piece(first);
    joints.iter().any(|joint| {
        let parent = armature.parent_of(*joint);
        !piece.contains(joint) && parent.is_some_and(|parent| piece.contains(&parent))
    })
}

fn joints(armature: &Armature) -> Vec<JointId> {
    let joints = armature.joints(&flesh_kernel::Pose::default());
    joints.into_iter().map(|(joint, _)| joint).collect()
}

/// The creature with flesh over its solid limbs, if that changes anything.
fn covered(armature: &Armature) -> Option<Armature> {
    let joints = joints(armature);
    let mut cover = armature.clone();
    let mut is_changed = false;
    for first in joints.iter().copied() {
        if armature.solid_root(first) != Some(first) || !is_covered(armature, &joints, first) {
            continue;
        }
        is_changed = true;
        for joint in armature.solid_piece(first) {
            let radius = armature.joint_at_rest(joint).radius;
            cover.set_solid(joint, 0.0, Default::default());
            cover.set_radius(joint, COVER * radius);
        }
    }
    is_changed.then_some(cover)
}

/// Flesh that is drawn onto the bones.
struct Tight<'a> {
    /// Has everything hard.
    hard: &'a Field,
    /// Those of its plates that are under the flesh.
    under: Vec<usize>,
    /// Has the flesh.
    soft: &'a Field,
    size: f32,
}

impl<'a> Tight<'a> {
    fn new(armature: &Armature, hard: &'a Field, soft: &'a Field) -> Self {
        let joints = joints(armature);
        let is_under = |i: &usize| {
            let plate = &hard.plates()[*i];
            let first = armature.find(&plate.name).filter(|_| plate.is_limb);
            first.is_none_or(|first| {
                let inside = plate.path.iter().filter(|p| {
                    let p = plate.origin + plate.turn * **p;
                    soft.whole_skin(p) < 0.0
                });
                2 * inside.count() > plate.path.len() || is_covered(armature, &joints, first)
            })
        };
        Self {
            under: (0..hard.plates().len()).filter(is_under).collect(),
            size: hard.bounding_sphere().1,
            hard,
            soft,
        }
    }

    /// How far it is to the nearest bone, and to where tight flesh is. `near` are the bones
    /// to look at.
    fn distances(&self, near: &[usize], p: Vec3) -> [f32; 2] {
        let span = SPAN * self.size;
        let mut bone = f32::INFINITY;
        let mut flesh = f32::INFINITY;
        let mut melt = |away: f32| {
            let close = (1.0 - (flesh - away).abs() / span).max(0.0);
            flesh = flesh.min(away) - 0.25 * span * close * close;
        };
        for i in near {
            let away = self.hard.plate_distance(*i, p);
            bone = bone.min(away);
            melt(away - TIGHT * self.size);
        }
        for part in self.soft.parts().iter().filter(|part| !part.is_muscle) {
            let (from, to) = (part.posed.start(), part.posed.end());
            let along = to - from;
            let t = (p - from).dot(along) / along.length_squared().max(1e-12);
            let t = t.clamp(0.0, 1.0);
            let [a, b] = part.posed.radii();
            melt(p.distance(from + along * t) - CORE * (a + (b - a) * t));
        }
        [bone, flesh]
    }

    /// Brings a point to where tight flesh is, and tells which way it faces there.
    fn drawn(&self, near: &[usize], mut p: Vec3, steps: usize) -> (Vec3, Vec3) {
        let step = 0.1 * SPAN * self.size;
        let slope = |p: Vec3| {
            let ways = [
                Vec3::new(1.0, -1.0, -1.0),
                Vec3::new(-1.0, -1.0, 1.0),
                Vec3::new(-1.0, 1.0, -1.0),
                Vec3::ONE,
            ];
            let ways = ways.map(|way| way * self.distances(near, p + way * step)[1]);
            ways.iter().sum::<Vec3>() / (4.0 * step)
        };
        for _ in 0..steps {
            let away = self.distances(near, p)[1];
            if away.abs() < 0.05 * TIGHT * self.size {
                break;
            }
            let slope = slope(p);
            p -= slope * (0.8 * away / slope.length_squared().max(0.25));
        }
        (p, slope(p).normalize_or(Vec3::Y))
    }

    /// Finds how a shape of the flesh gets tight, and fills in its depths.
    fn wrap(&self, shape: &mut Shape) -> Moves {
        let points = &shape.mesh.points;
        // On its way a point never gets closer to a bone that is much further than the
        // nearest one.
        let near: Vec<Vec<usize>> = points
            .par_iter()
            .map(|p| {
                let all = self.under.iter();
                let all = all.map(|i| (*i, self.hard.plate_distance(*i, *p)));
                let all: Vec<(usize, f32)> = all.collect();
                let least = all
                    .iter()
                    .fold(f32::INFINITY, |least, (_, d)| least.min(*d));
                let most = 3.0 * least.max(0.0) + 2.0 * SPAN * self.size;
                let near = all.into_iter().filter(|(_, away)| *away < most);
                near.map(|(i, _)| i).collect()
            })
            .collect();
        let drawn = |p: &[Vec3], steps: usize| -> Vec<(Vec3, Vec3)> {
            let all = p.par_iter().zip(&near);
            all.map(|(p, near)| self.drawn(near, *p, steps)).collect()
        };
        let mut there = drawn(points, STEPS);
        let around = shape.mesh.neighbors();
        for _ in 0..EVEN {
            let even = (0..points.len()).map(|i| {
                let near = around[i].iter().map(|n| there[*n as usize].0);
                there[i]
                    .0
                    .lerp(near.sum::<Vec3>() / around[i].len() as f32, 0.5)
            });
            there = drawn(&even.collect::<Vec<_>>(), 4);
        }
        let depths = (0..points.len()).into_par_iter().map(|i| {
            let bone = self.distances(&near[i], points[i])[0];
            let sinks = points[i].distance(there[i].0);
            // Without any bone it is as deep as it sinks.
            Vec2::new(
                if bone.is_finite() {
                    bone.max(0.0)
                } else {
                    sinks
                },
                sinks,
            )
        });
        let depths = depths.collect();
        let moves = there.iter().enumerate();
        let moves = moves.map(|(i, (p, out))| (i as u32, *p - points[i], *out - shape.normals[i]));
        let moves = moves.collect();
        shape.depths = depths;
        moves
    }
}
