//! Hair and feathers as strips: thin quads that stand on the skin, with pictures of hairs on
//! them that let the rest shine through.
//!
//! Whoever makes them only says where each point grows from. It moves like the skin there.

use glam::{Quat, Vec2};
use rayon::prelude::*;

use flesh_kernel::Vec3;

use crate::{Joint, Kind, Mesh, Model, Moves, Piece, Role, Shape};

/// Strips of one sort, such as all hair of a creature.
#[derive(Clone, Debug, Default)]
pub struct Strips {
    pub name: String,
    /// Joints of their own, for what turns stiffly around its root.
    pub bones: Vec<StripBone>,
    /// The [pieces](Piece) that a [`Hold::Part`] can go with, by their names.
    pub parts: Vec<String>,
    /// The same from the finest to the lightest, as many as other pieces have.
    pub versions: Vec<StripMesh>,
}

#[derive(Clone, Debug)]
pub struct StripBone {
    pub name: String,
    /// Where it is at rest, on the skin that carries it.
    pub root: Vec3,
    pub turn: Quat,
}

#[derive(Clone, Debug, Default)]
pub struct StripMesh {
    pub points: Vec<Vec3>,
    /// One for each point.
    pub normals: Vec<Vec3>,
    pub quads: Vec<[u32; 4]>,
    /// Where the corners of each quad are in the textures, from 0 to 1. 0 is at the bottom.
    pub uvs: Vec<[Vec2; 4]>,
    /// What moves each point.
    pub holds: Vec<Hold>,
}

/// What a point of a strip goes with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hold {
    /// The skin, or whatever else is at this place.
    Skin(Vec3),
    /// The same, but on one of the [parts](Strips::parts), even if another one covers it at rest.
    Part(Vec3, usize),
    /// One of the [bones](Strips::bones) of the strips.
    Bone(usize),
}

/// The points of all pieces that strips can grow from, at their finest.
struct Ground<'a> {
    pieces: &'a [Piece],
}

impl Ground<'_> {
    /// The piece and the point of it that are nearest to each place. If a place belongs to one
    /// of these parts, only that one counts, with what decorates it.
    fn nearest(&self, places: &[(Vec3, Option<usize>)], parts: &[String]) -> Vec<(usize, usize)> {
        let of_part = parts.iter().map(|part| {
            let is_in = |piece: &Piece| piece.name == *part || piece.on.as_ref() == Some(part);
            let own = (0..self.pieces.len()).filter(|i| is_in(&self.pieces[*i]));
            own.collect::<Vec<_>>()
        });
        let of_part: Vec<_> = of_part.collect();
        let all: Vec<_> = (0..self.pieces.len()).collect();
        let key =
            |(place, part): &(Vec3, Option<usize>)| (place.to_array().map(f32::to_bits), *part);
        // Neighbors in a strip mostly share a root.
        let mut asked = places.to_vec();
        asked.sort_by_key(key);
        asked.dedup();
        let found = asked.par_iter().map(|asked| {
            let (place, part) = asked;
            let own = part.map(|part| &of_part[part]);
            let pieces = own.filter(|own| !own.is_empty()).unwrap_or(&all);
            let points = pieces.iter().flat_map(|&i| {
                let points = self.pieces[i].versions[0].mesh.points.iter().enumerate();
                points.map(move |(k, p)| (p.distance_squared(*place), i, k))
            });
            let (_, i, k) = points
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .unwrap_or_default();
            (key(asked), (i, k))
        });
        let found: crate::maps::HashMap<_, _> = found.collect::<Vec<_>>().into_iter().collect();
        places.iter().map(|place| found[&key(place)]).collect()
    }
}

impl Model {
    /// Adds hair and feathers. They bend, bulge and make faces with the skin that they grow
    /// from. Must come before [`Self::add_moves`].
    pub fn add_strips(&mut self, strips: &[Strips]) {
        let bodies = self.pieces.len();
        if bodies == 0 {
            return;
        }
        for strips in strips {
            self.add_some(strips, bodies);
        }
    }

    fn add_some(&mut self, strips: &Strips, bodies: usize) {
        let ground = Ground {
            pieces: &self.pieces[..bodies],
        };
        let roots: Vec<_> = strips.bones.iter().map(|bone| (bone.root, None)).collect();
        let shares =
            |(piece, point): (usize, usize)| &self.pieces[piece].versions[0].weights[point];
        let first = self.joints.len();
        let bones = strips.bones.iter().zip(ground.nearest(&roots, &[]));
        let bones = bones.map(|(bone, on)| {
            let most = shares(on).iter().max_by(|a, b| a.1.total_cmp(&b.1));
            Joint {
                name: bone.name.clone(),
                role: Role::Strip,
                parent: Some(most.map_or(0, |(joint, _)| *joint)),
                position: bone.root,
                turn: bone.turn,
            }
        });
        let bones: Vec<Joint> = bones.collect();
        if strips.versions.iter().all(|mesh| mesh.quads.is_empty()) {
            // A slider hides them. All variants of a creature have the same bones.
            self.joints.extend(bones);
            return;
        }
        // For every version, the skin that each point goes with.
        let grounds = strips.versions.iter().map(|mesh| {
            let places = mesh.holds.iter().map(|hold| match hold {
                Hold::Skin(place) => (*place, None),
                Hold::Part(place, part) => (*place, Some(*part)),
                Hold::Bone(bone) => roots[*bone],
            });
            ground.nearest(&places.collect::<Vec<_>>(), &strips.parts)
        });
        let grounds: Vec<Vec<(usize, usize)>> = grounds.collect();
        let versions = strips.versions.iter().zip(&grounds).map(|(mesh, on)| {
            let weights = mesh.holds.iter().zip(on).map(|(hold, on)| match hold {
                Hold::Skin(_) | Hold::Part(..) => shares(*on).clone(),
                Hold::Bone(bone) => vec![(first + bone, 1.0)],
            });
            Shape {
                weights: weights.collect(),
                mesh: Mesh {
                    points: mesh.points.clone(),
                    quads: mesh.quads.clone(),
                    ..Mesh::default()
                },
                normals: mesh.normals.clone(),
                uvs: mesh.uvs.clone(),
                open: Vec::new(),
                open_normals: Vec::new(),
                turning: Vec::new(),
                depths: Vec::new(),
                kinds: Vec::new(),
            }
        });
        let versions = versions.collect();
        // Every shape that moves the skin takes along what grows there.
        let along = |moves: &dyn Fn(usize) -> Option<Moves>| -> Option<Vec<Moves>> {
            let ways = (0..bodies).map(|piece| {
                let all = moves(piece).unwrap_or_default().into_iter();
                all.map(|(point, way, _)| (point as usize, way)).collect()
            });
            let ways: Vec<crate::maps::HashMap<usize, Vec3>> = ways.collect();
            let versions = grounds.iter().map(|on| {
                let points = (0..).zip(on);
                let moved = points.filter_map(|(i, (piece, point))| {
                    Some((i, *ways[*piece].get(point)?, Vec3::ZERO))
                });
                moved.collect::<Moves>()
            });
            let versions: Vec<Moves> = versions.collect();
            versions
                .iter()
                .any(|moves| !moves.is_empty())
                .then_some(versions)
        };
        let own = self.pieces.len();
        let first_of = |all: &[(usize, Vec<Moves>)], piece: usize| {
            let found = all.iter().find(|(other, _)| *other == piece)?;
            found.1.first().cloned()
        };
        let bends = self.bends.iter().map(|bend| {
            along(&|piece| match self.pieces[piece].is_body() {
                true => bend.moves.first().cloned(),
                false => first_of(&bend.plates, piece),
            })
        });
        let bends: Vec<_> = bends.collect();
        let faces = self.faces.iter();
        let faces = faces.map(|face| along(&|piece| first_of(&face.moves, piece)));
        let faces: Vec<_> = faces.collect();

        for (bend, moves) in self.bends.iter_mut().zip(bends) {
            bend.plates.extend(moves.map(|moves| (own, moves)));
        }
        for (face, moves) in self.faces.iter_mut().zip(faces) {
            face.moves.extend(moves.map(|moves| (own, moves)));
        }
        self.pieces.push(Piece {
            name: strips.name.clone(),
            kind: Kind::Hair,
            on: None,
            versions,
        });
        self.joints.extend(bones);
    }
}
