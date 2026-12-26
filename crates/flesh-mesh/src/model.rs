use flesh_kernel::{Armature, Field, JointId, Quat, Vec3};
use rayon::prelude::*;

use crate::{
    Bend, Density, Mesh, MeshError, Surface,
    bends::bends,
    bits::{ball, teeth},
    mesh,
};

/// How long the edges around a limb are in the lightest version, relative to the size of
/// the creature.
const EDGE: f32 = 0.055;
/// How often every quad of the lightest version is cut in four.
const CUTS: usize = 2;
/// The most joints that move one point. Game engines like few.
const MOST: usize = 4;
/// How broadly skin stretches over a joint, relative to how thick the limb is.
const STRETCH: f32 = 1.5;
/// Lips that touch would grow together. So a mouth is at least this far open while its skin
/// is made, in radians, and closes again afterwards.
const AJAR: f32 = 0.5;

/// A creature at rest, ready for other tools.
#[derive(Clone, Debug)]
pub struct Model {
    pub name: String,
    /// Parents come before their children.
    pub joints: Vec<Joint>,
    /// The skin first, then every plate that shows the eyeballs and the teeth.
    pub pieces: Vec<Piece>,
    /// What the skin does besides following the skeleton when a joint bends.
    pub bends: Vec<Bend>,
    /// Plates that could not be turned into a mesh, and why.
    pub notices: Vec<String>,
}

/// A joint of the skeleton. It turns everything after it.
#[derive(Clone, Debug)]
pub struct Joint {
    pub name: String,
    pub parent: Option<usize>,
    pub position: Vec3,
    /// Its y axis points along the bone that starts here.
    pub turn: Quat,
}

/// What a piece is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Skin,
    Plate,
    Eye,
    Tooth,
}

/// Something with a surface of its own.
#[derive(Clone, Debug)]
pub struct Piece {
    pub name: String,
    pub kind: Kind,
    /// The same thing from the finest to the lightest.
    pub versions: Vec<Shape>,
}

#[derive(Clone, Debug)]
pub struct Shape {
    pub mesh: Mesh,
    /// One for each point.
    pub normals: Vec<Vec3>,
    /// The joints that move each point, with shares that add up to 1.
    pub weights: Vec<Vec<(usize, f32)>>,
}

impl Model {
    /// `flesh` is the armature's own at rest, with whatever was sculpted on it.
    pub fn new(name: &str, armature: &Armature, flesh: &Field) -> Result<Self, MeshError> {
        let field = flesh;
        let skeleton = Skeleton::new(armature, field);
        let density = Density {
            edge: EDGE * field.bounding_sphere().1,
            cuts: CUTS,
        };

        let ajar = field.with_mouths_open(AJAR);
        let shares = |p: Vec3| skeleton.shares(&ajar, p);
        let mut skin = versions(Surface::skin(&ajar), density, shares)?;
        for shape in &mut skin {
            let closed = shape.mesh.points.iter().map(|p| ajar.closed(*p));
            let closed: Vec<Vec3> = closed.collect();
            let old = std::mem::replace(&mut shape.mesh.points, closed);
            let normals = shape.mesh.normals();
            for (i, p) in old.into_iter().enumerate() {
                if shape.mesh.points[i] != p {
                    shape.normals[i] = normals[i];
                }
            }
        }
        let mut pieces = vec![Piece {
            name: "skin".into(),
            kind: Kind::Skin,
            versions: skin,
        }];
        let mut notices = Vec::new();
        let plates = field.plates().par_iter().map(|plate| {
            let home = armature.plates().iter().find(|p| p.name == plate.name);
            let joint = home.map_or(0, |plate| skeleton.mover(armature, &plate.home));
            (
                plate,
                versions(Surface::plate(plate, field), density, |_| {
                    vec![(joint, 1.0)]
                }),
            )
        });
        for (plate, versions) in plates.collect::<Vec<_>>() {
            match versions {
                Ok(versions) => {
                    let points = &versions[0].mesh.points;
                    let shows = |p: &Vec3| field.whole_skin(*p) > 0.0;
                    if points.iter().any(shows) {
                        pieces.push(Piece {
                            name: plate.name.to_string(),
                            kind: Kind::Plate,
                            versions,
                        });
                    }
                }
                Err(MeshError(why)) => notices.push(format!("{} is missing: {why}", plate.name)),
            }
        }
        for eye in field.eyes() {
            let joint = skeleton.mover(armature, &eye.home);
            pieces.push(Piece {
                name: eye.name.to_string(),
                kind: Kind::Eye,
                versions: (0..=CUTS).map(|cut| ball(eye, CUTS - cut, joint)).collect(),
            });
        }
        for (head, jaw) in field.heads().iter().zip(&skeleton.jaws) {
            let (Some(jaw), false) = (jaw, head.teeth.is_empty()) else {
                continue;
            };
            let skull = skeleton.mover(armature, &head.home);
            pieces.push(Piece {
                name: format!("{}_teeth", head.name),
                kind: Kind::Tooth,
                versions: (0..=CUTS)
                    .map(|cut| teeth(head, CUTS + 1 - cut, [skull, *jaw]))
                    .collect(),
            });
        }
        Ok(Self {
            name: name.to_owned(),
            bends: bends(
                armature,
                field,
                &skeleton.joints,
                &skeleton.places,
                &pieces[0].versions,
            ),
            joints: skeleton.joints,
            pieces,
            notices,
        })
    }

    /// How many quads each version has, from the finest to the lightest.
    pub fn sizes(&self) -> Vec<usize> {
        let size = |version: usize| {
            let quads = self
                .pieces
                .iter()
                .map(|piece| piece.versions[version].mesh.quads.len());
            quads.sum()
        };
        (0..=CUTS).map(size).collect()
    }
}

fn versions(
    surface: Surface,
    density: Density,
    shares: impl Fn(Vec3) -> Vec<(usize, f32)> + Sync,
) -> Result<Vec<Shape>, MeshError> {
    let meshes = mesh(surface, density)?.into_iter().rev();
    let shape = |mesh: Mesh| {
        let points = mesh.points.par_iter();
        let normals = points
            .clone()
            .map(|p| surface.gradient(*p).normalize_or(Vec3::Y));
        Shape {
            normals: normals.collect(),
            weights: points.map(|p| shares(*p)).collect(),
            mesh,
        }
    };
    Ok(meshes.map(shape).collect())
}

struct Skeleton {
    joints: Vec<Joint>,
    /// The place in the skeleton of each joint of the armature, in order. The belly of a
    /// muscle has none of its own, because it does not bend.
    places: Vec<(JointId, usize)>,
    /// The joint that moves each part of the field.
    movers: Vec<usize>,
    /// The joint of the jaw in each head of the field that has a mouth.
    jaws: Vec<Option<usize>>,
}

impl Skeleton {
    fn new(armature: &Armature, field: &Field) -> Self {
        let mut joints: Vec<Joint> = Vec::new();
        let mut places: Vec<(JointId, usize)> = Vec::new();
        for (id, position) in armature.joints(&flesh_kernel::Pose::default()) {
            let parent = armature.parent_of(id).map(|parent| place(&places, parent));
            if let (true, Some(parent)) = (armature.is_belly(id), parent) {
                places.push((id, parent));
                continue;
            }
            places.push((id, joints.len()));
            joints.push(Joint {
                name: armature.name(id).to_owned(),
                parent,
                position,
                turn: Quat::IDENTITY,
            });
        }
        let mut skeleton = Self {
            joints,
            places,
            movers: Vec::new(),
            jaws: Vec::new(),
        };
        let movers = field
            .parts()
            .iter()
            .map(|part| skeleton.mover(armature, &part.name));
        skeleton.movers = movers.collect();

        // Along the first bone that goes on from there. A tip points like the one before.
        let mut is_turned = vec![false; skeleton.joints.len()];
        for (part, mover) in field.parts().iter().zip(&skeleton.movers) {
            if !part.is_muscle && !is_turned[*mover] {
                is_turned[*mover] = true;
                let [side, axis, front] = part.rest.frame();
                let turn = glam::Mat3::from_cols(side, axis, front);
                skeleton.joints[*mover].turn = Quat::from_mat3(&turn).normalize();
            }
        }
        for i in 0..skeleton.joints.len() {
            if let (false, Some(parent)) = (is_turned[i], skeleton.joints[i].parent) {
                skeleton.joints[i].turn = skeleton.joints[parent].turn;
            }
        }
        for head in field.heads() {
            let jaw = head.mouth.map(|mouth| {
                let place = head.posed;
                let parent = skeleton.mover(armature, &head.home);
                let along = place.turn * mouth.jaw_way();
                let side = place.turn * Vec3::X;
                let turn = glam::Mat3::from_cols(side, along, side.cross(along));
                skeleton.joints.push(Joint {
                    name: format!("{}_jaw", head.name),
                    parent: Some(parent),
                    position: place.outside(mouth.hinge()),
                    turn: Quat::from_mat3(&turn).normalize(),
                });
                skeleton.joints.len() - 1
            });
            skeleton.jaws.push(jaw);
        }
        skeleton
    }

    /// The joint that moves a bone: the one it starts from, not the one it is named after.
    fn mover(&self, armature: &Armature, bone: &str) -> usize {
        let Some(joint) = armature.find(bone) else {
            return 0;
        };
        place(&self.places, armature.parent_of(joint).unwrap_or(joint))
    }

    fn shares(&self, field: &Field, p: Vec3) -> Vec<(usize, f32)> {
        let nearest = field.weights(p, 0.0);
        let nearest = nearest.iter().max_by(|a, b| a.1.total_cmp(&b.1));
        let thick = nearest.map_or(0.0, |(part, _)| {
            let [a, b] = part.rest.radii();
            a.max(b)
        });
        let mut shares: Vec<(usize, f32)> = Vec::new();
        for (part, share) in field.weights(p, STRETCH * thick) {
            let index = field
                .parts()
                .iter()
                .position(|other| std::ptr::eq(other, part));
            let joint = self.movers[index.expect("a part of this field")];
            match shares.iter_mut().find(|(other, _)| *other == joint) {
                Some((_, sum)) => *sum += share,
                None => shares.push((joint, share)),
            }
        }
        for (head, jaw) in field.heads().iter().zip(&self.jaws) {
            let Some(jaw) = jaw else {
                continue;
            };
            let share = head.jaw_share(p);
            shares
                .iter_mut()
                .for_each(|(_, other)| *other *= 1.0 - share);
            shares.push((*jaw, share));
        }
        shares.sort_by(|a, b| b.1.total_cmp(&a.1));
        shares.truncate(MOST);
        shares.retain(|(_, share)| *share > 0.005);
        let sum: f32 = shares.iter().map(|(_, share)| share).sum();
        if shares.is_empty() {
            return vec![(0, 1.0)];
        }
        shares.iter_mut().for_each(|(_, share)| *share /= sum);
        shares
    }
}

fn place(places: &[(JointId, usize)], joint: JointId) -> usize {
    let found = places.iter().find(|(id, _)| *id == joint);
    found.map_or(0, |(_, place)| *place)
}
