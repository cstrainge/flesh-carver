use crate::maps::HashMap;
use std::{
    f32::consts::FRAC_PI_2,
    hash::{Hash, Hasher},
};

use flesh_kernel::{Armature, Field, JointId, Quat, Vec3};
use glam::Vec2;
use rayon::prelude::*;

use crate::{
    Bend, Clip, Density, Face, Mesh, MeshError, Surface,
    bends::{Bending, Moves, bends, plate_shares, stretches},
    bits::{ball, is_stub, limb, teeth},
    cage::missing,
    clips::JIGGLE,
    expressions::faces,
    iron::soften,
    lips, mesh,
    pack::pack,
    unwrap::{Flat, unwrap},
    weights::{Shares, held, mix, strongest},
};

/// How long the edges around a limb are in the lightest version, relative to the size of
/// the creature.
const EDGE: f32 = 0.055;
/// How often every quad of the lightest version is cut in four.
const CUTS: usize = 2;
/// How wide a tiny solid limb is at most, from its middle and for the size of the creature.
const TINY: f32 = 0.012;
/// A solid limb thicker than this, in radii of the creature, gets four times the quads, or
/// the edge where it lies over the next one is ragged. So does a short one, which is all
/// outline.
const STOUT: f32 = 0.04;
/// How broadly skin stretches over a joint, relative to how thick the limb is.
const STRETCH: f32 = 1.5;
/// Lips that touch would grow together. So a mouth is open while its skin is made, and closes
/// again afterwards. How far at least, and how far where the jaw does not run into the chest,
/// in radians.
const AJAR: [f32; 2] = [0.1, 0.5];
/// A limb that wrings when its end twists gets joints for that if it is this many times as
/// long as it is thick. In shorter ones the skin hardly pinches.
const LONG: f32 = 3.5;
/// In a hand or an ear nobody sees it, so it is also this long for the size of the creature.
const BIG: f32 = 0.12;
/// What sits on such a limb is no further from its middle than this many times its thickness.
const NEAR: f32 = 3.0;
/// How many joints spread the twist along it, evenly up to its end.
pub(crate) const TWISTS: usize = 2;
/// A normal that is further off its quads than this, as a cosine, gives way to theirs.
const ASKEW: f32 = 0.2;
/// Skin that shrinks to less than this when a mouth shuts is spread out again, with so many
/// rings of quads around it, in so many rounds.
const SQUASHED: f32 = 0.6;
const CHEEK: usize = 4;
const SPREAD: usize = 60;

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
    /// What it can do with its face, or with anything else.
    pub faces: Vec<Face>,
    /// The limbs that wring.
    pub twists: Vec<Twist>,
    /// The joints of all eyelids, and how they turn to shut the eyes.
    pub blink: Vec<(usize, Quat)>,
    /// The moves that it can play, see [`Self::add_moves`].
    pub clips: Vec<Clip>,
    /// Plates that could not be turned into a mesh, and why.
    pub notices: Vec<String>,
    pub size: Size,
    /// The creature with its mouths open, for looking at its lips.
    pub(crate) open: Field,
    /// The same with flesh in its mouths, for the skin around them. An open jaw folds that.
    pub(crate) shut: Field,
}

/// How large a model gets in a file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    /// How many times larger the real creature is than the model.
    pub scale: f32,
    /// How long the unit is that the file is in, in meters. `None` is what other tools expect:
    /// centimeters in an `.fbx`, which says so itself, and meters in an `.obj`, which cannot.
    pub unit: Option<f32>,
}

impl Hash for Size {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.scale.to_bits().hash(state);
        self.unit.map(f32::to_bits).hash(state);
    }
}

impl Default for Size {
    fn default() -> Self {
        Self {
            scale: 1.0,
            unit: None,
        }
    }
}

/// A joint of the skeleton. It turns everything after it.
#[derive(Clone, Debug)]
pub struct Joint {
    pub name: String,
    pub role: Role,
    pub parent: Option<usize>,
    pub position: Vec3,
    /// Its y axis points along the bone that starts here.
    pub turn: Quat,
}

/// What a joint moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Bone,
    Jaw,
    /// An eyeball or an eyelid, which turn around the middle of the ball.
    Eye,
    /// Turns a part of the way along when the end of its limb twists. See [`Twist`].
    Twist,
    /// Shifts the soft flesh around the middle of a bone, for it to jiggle.
    Jiggle,
    /// Turns some feathers around their root.
    Strip,
}

/// How a long limb wrings when what is at its end twists, like a forearm with its hand. The
/// skeleton does not do that by itself: whoever twists the end has to turn these along.
#[derive(Clone, Debug)]
pub struct Twist {
    /// The joint that twists.
    pub joint: usize,
    /// Those that go along, with their share of the twist.
    pub along: Vec<(usize, f32)>,
    /// How the joint is turned to show it.
    pub turn: Quat,
}

/// What a piece is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Skin,
    Plate,
    Eye,
    Tooth,
    /// Hair and feathers, on strips that are seen from both sides.
    Hair,
}

/// What of a creature a model has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Layer {
    /// All that shows.
    All,
    /// Everything hard, as a whole, also where it is deep in the flesh.
    Bones,
    /// The skin alone.
    Flesh,
}

/// Something with a surface of its own.
#[derive(Clone, Debug)]
pub struct Piece {
    pub name: String,
    pub kind: Kind,
    /// The hard piece that this one only decorates. A file has both as one, see
    /// [`Model::joined`].
    pub on: Option<String>,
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
    /// Where the corners of each quad are in the textures, from 0 to 1. Pieces of the same
    /// [`Kind`] share one square, and all versions of a piece share one layout.
    pub uvs: Vec<[Vec2; 4]>,
    /// Where the points of the skin are with its mouths open, if it has any.
    pub(crate) open: Vec<Vec3>,
    /// The normals of the skin with its mouths open, if it has any.
    pub(crate) open_normals: Vec<Vec3>,
    /// Normals for programs that turn them with the joints, as game engines do, and Blender
    /// does not. Skin that a jaw stretches needs others there. Empty if they are the same.
    pub(crate) turning: Vec<Vec3>,
    /// For every point, how deep the nearest bone is and how far the skin sinks when it is
    /// drawn tight, if this is flesh around bones.
    pub depths: Vec<Vec2>,
    /// Where quads of another kind than the piece begin, and which, if it is made of several.
    pub(crate) kinds: Vec<(usize, Kind)>,
}

impl Shape {
    /// What each quad is made of, in a piece of this kind.
    pub(crate) fn kinds(&self, own: Kind) -> Vec<Kind> {
        let mut kinds = vec![own; self.mesh.quads.len()];
        for (from, kind) in &self.kinds {
            kinds[*from..].fill(*kind);
        }
        kinds
    }

    /// Adds another hard one, and tells how many points there were before.
    fn append(&mut self, other: &Self) -> u32 {
        let before = self.mesh.points.len() as u32;
        self.mesh.points.extend(&other.mesh.points);
        let quads = other.mesh.quads.iter();
        self.mesh.quads.extend(quads.map(|q| q.map(|i| i + before)));
        self.normals.extend(&other.normals);
        self.weights.extend(other.weights.iter().cloned());
        self.uvs.extend(&other.uvs);
        if !self.depths.is_empty() {
            self.depths.resize(self.mesh.points.len(), Vec2::ZERO);
        }
        before
    }

    /// Which way the skin faces at a corner of a quad. That is the normal of its point, except
    /// at the rim of thin skin, where each side has its own.
    pub(crate) fn normal(&self, quad: usize, corner: usize) -> Vec3 {
        let mesh = &self.mesh;
        let is_rim = |i: &u32| mesh.rims.binary_search(i).is_ok();
        let quad = &mesh.quads[quad];
        let own = self.normals[quad[corner] as usize];
        if !is_rim(&quad[corner]) {
            return own;
        }
        let inside = quad.iter().filter(|i| !is_rim(i));
        let side: Vec3 = inside.map(|i| self.normals[*i as usize]).sum();
        side.normalize_or(own)
    }

    /// All places in the textures, each once, and which of them every corner of every quad
    /// has.
    pub(crate) fn places(&self) -> (Vec<Vec2>, Vec<u32>) {
        let mut places = Vec::new();
        let mut names = HashMap::default();
        let corners = self.uvs.iter().flatten().map(|p| {
            // Corners that meet differ by rounding at most.
            let name = (*p * 65536.0).round().as_ivec2();
            *names.entry(name).or_insert_with(|| {
                places.push(*p);
                places.len() as u32 - 1
            })
        });
        let corners = corners.collect();
        (places, corners)
    }
}

impl Model {
    /// `flesh` is the armature's own at rest, with whatever was sculpted on it.
    ///
    /// [Secondary](Armature::is_secondary) joints are not in the skeleton. Their flesh is a
    /// part of the skin like any other, and follows the nearest joint further in that is.
    pub fn new(name: &str, armature: &Armature, flesh: &Field) -> Result<Self, MeshError> {
        Self::variant(name, armature, None, flesh)
    }

    /// The same for a creature that is `original` with its sliders moved. All variants of one
    /// have the same joints, turned the same way at rest, and shapes with the same names, so
    /// that animations for one fit them all.
    pub fn variant(
        name: &str,
        armature: &Armature,
        original: Option<&Armature>,
        flesh: &Field,
    ) -> Result<Self, MeshError> {
        let secondary = &secondary(armature);
        let original = original.and_then(|original| Original::new(original, armature));
        let first = original.as_ref().map_or(armature, |first| first.armature);
        let skeleton = Skeleton::new([armature, first], flesh, secondary);
        let skeleton = skeleton.like(original.as_ref());
        let covers = [armature; 2];
        let original = original.as_ref();
        Self::build(
            name,
            covers,
            original,
            flesh,
            skeleton,
            secondary,
            Layer::All,
        )
    }

    /// `cover` is what the skin is made of, which is the armature itself or the same with
    /// flesh over its solid limbs. `flesh` is the field of that one, and `skeleton` fits it.
    pub(crate) fn build(
        name: &str,
        [armature, cover]: [&Armature; 2],
        original: Option<&Original>,
        flesh: &Field,
        skeleton: Skeleton,
        secondary: &[JointId],
        layer: Layer,
    ) -> Result<Self, MeshError> {
        let field = &flesh.clone().with_shortcuts();
        let density = Density {
            edge: EDGE * field.bounding_sphere().1,
            cuts: CUTS,
        };

        // Skin that is stretched once a jaw opens is a shape of its own.
        let ajar = field
            .with_mouths_ajar(AJAR[0], AJAR[1])
            .without_stretched_skin();
        let weigh = |mesh: &Mesh| skeleton.weights(&ajar, mesh);
        // Lids are thin, so nothing that looks for their outside may find the hollow behind.
        // How they are made knows that shape, and only the normals need it.
        let [full, empty] = [ajar.with_full_sockets(), ajar.without_balls()];
        let mut skin = match layer {
            Layer::Bones => Vec::new(),
            _ => versions([&full, &empty].map(Surface::skin), density, weigh)?,
        };
        let mut notices = Vec::new();
        if let Some(finest) = skin.first() {
            let lost = missing(Surface::skin(&full), &finest.mesh);
            notices.extend(
                lost.iter()
                    .map(|bone| format!("the end of {bone} is missing")),
            );
        }
        let shut = field.without_openings();
        for shape in &mut skin {
            let closed = shape.mesh.points.iter().map(|p| ajar.closed_lips(*p));
            let mut closed: Vec<Vec3> = closed.collect();
            for head in field.heads() {
                let open = head.mouth.map_or(0.0, |mouth| mouth.open);
                closed.iter_mut().for_each(|p| *p += head.sinking(*p, open));
            }
            let old = std::mem::replace(&mut shape.mesh.points, closed);
            spread_cheeks(shape, &old, &ajar, Surface::skin(&shut));
            lips::join(ajar.heads(), Surface::skin(&shut), &mut shape.mesh);
            unfold_cheeks(shape, &old, &ajar, Surface::skin(&shut));
            skeleton.stretch_cheeks(shape, &old, &ajar);
            close_normals(shape, &old, &ajar, &skeleton.jaws);
            if !ajar.heads().is_empty() {
                shape.open = old;
            }
        }
        let mut pieces = Vec::new();
        if !skin.is_empty() {
            pieces.push(Piece {
                name: "skin".into(),
                kind: Kind::Skin,
                on: None,
                versions: skin,
            });
        }
        let stiff = armature.without_strings();
        let is_hard = layer != Layer::Flesh;
        let plates = field.plates().par_iter().enumerate();
        let plates = plates.filter(|_| is_hard).map(|(i, plate)| {
            if plate.is_limb {
                // A spine as thin as this, unlike a thin wing, looks the same with a quarter of the quads.
                let widest = plate.thickness * (1.0 / plate.narrow).max(1.0);
                let size = field.bounding_sphere().1;
                let most = match () {
                    () if widest < TINY * size && is_stub(plate) => CUTS,
                    () if widest < TINY * size => CUTS - 1,
                    () if plate.thickness > STOUT * size || is_stub(plate) => CUTS + 1,
                    () => CUTS,
                };
                let versions = (0..=CUTS).map(|cut| {
                    let cuts = most.saturating_sub(cut);
                    let distance = |p: Vec3| field.plate_distance(i, p);
                    let shares = |p: Vec3| skeleton.on_solid(armature, &plate.name, p);
                    limb(plate, [cuts, most], distance, shares)
                });
                return (plate, Ok(versions.collect()));
            }
            let home = armature.plates().iter().find(|p| p.name == plate.name);
            let joint = home.map_or(0, |plate| skeleton.mover(armature, &plate.home));
            let (places, joints) = (&skeleton.places, &skeleton.joints);
            let shares = plate_shares(&stiff, places, joints, joint, &plate.name);
            let shares = skeleton.wrung(shares, plate.center);
            (
                plate,
                versions([Surface::plate(field, i); 2], density, |mesh| {
                    vec![shares.clone(); mesh.points.len()]
                }),
            )
        });
        for (plate, versions) in plates.collect::<Vec<_>>() {
            match versions {
                Ok(versions) => {
                    let points = &versions[0].mesh.points;
                    let shows = |p: &Vec3| field.whole_skin(*p) > 0.0;
                    if layer == Layer::Bones || points.iter().any(shows) {
                        pieces.push(Piece {
                            name: plate.name.to_string(),
                            kind: Kind::Plate,
                            on: host(armature, &plate.name),
                            versions,
                        });
                    }
                }
                Err(MeshError(why)) => notices.push(format!("{} is missing: {why}", plate.name)),
            }
        }
        let eyes = field.eyes().iter().zip(&skeleton.eyes);
        for (eye, joints) in eyes.filter(|_| is_hard) {
            let Some(joint) = joints.ball else {
                continue;
            };
            pieces.push(Piece {
                name: eye.name.to_string(),
                kind: Kind::Eye,
                on: None,
                versions: (0..=CUTS).map(|cut| ball(eye, CUTS - cut, joint)).collect(),
            });
        }
        let heads = field.heads().iter().zip(&skeleton.jaws);
        for (head, jaw) in heads.filter(|_| is_hard) {
            let (Some(jaw), false) = (jaw, head.teeth.is_empty()) else {
                continue;
            };
            let skull = skeleton.mover(armature, &head.home);
            pieces.push(Piece {
                name: format!("{}_teeth", head.name),
                kind: Kind::Tooth,
                on: None,
                versions: (0..=CUTS)
                    .map(|cut| teeth(head, CUTS + 1 - cut, [skull, *jaw]))
                    .collect(),
            });
        }
        lay_out(&mut pieces, &skeleton.joints, &ajar);
        let blink = field.eyes().iter().zip(&skeleton.eyes);
        let blink = blink.flat_map(|(eye, joints)| joints.lids.iter().copied().zip(eye.shutting()));
        // Where flesh goes that is not in the skeleton is only known with all joints.
        let whole = Skeleton::new([armature; 2], field, &[]);
        let of = Bending {
            armature,
            cover,
            rest: field,
            joints: &skeleton.joints,
            ids: &skeleton.places,
            whole: &whole,
            secondary,
            original,
            // Layers that go together have the same clip, also where one of them is still.
            // So do variants.
            is_whole: layer == Layer::All && original.is_none(),
        };
        let mut bends = bends(&of, &pieces);
        bends.extend(stretches(field, &skeleton.jaws, &pieces));
        Ok(Self {
            name: name.to_owned(),
            blink: blink.collect(),
            twists: skeleton.twists(armature),
            bends,
            clips: Vec::new(),
            faces: faces(armature, secondary, &skeleton, [field, &ajar], &pieces),
            joints: skeleton.joints,
            pieces,
            notices,
            size: Size::default(),
            open: ajar,
            shut: field.with_full_mouths().without_balls(),
        })
    }

    /// The same model with everything that only decorates a hard piece made a part of that
    /// piece. Hundreds of spines would otherwise be drawn one by one in a game. Textures are
    /// painted before, because each part has its own look.
    pub fn joined(&self) -> Self {
        let place = |name: &str| self.pieces.iter().position(|piece| piece.name == name);
        self.gathered(|i| self.pieces[i].on.as_deref().and_then(place).unwrap_or(i))
    }

    /// What the bone on the ground is called, which moves a creature through a game.
    pub(crate) fn root_name(&self) -> &'static str {
        let is_taken = |joint: &Joint| joint.name.eq_ignore_ascii_case("root");
        match self.joints.iter().any(is_taken) {
            true => "ground",
            false => "root",
        }
    }

    /// The same model as game engines like it: a single piece that stands on the ground, where
    /// its root will be, with y up. `ground` is how high that is, which is below its lowest
    /// point if nobody knows. What it plays moves along.
    pub fn for_engine(&self, ground: Option<f32>) -> Self {
        let mut own = self.clone();
        for shape in own.pieces.iter_mut().flat_map(|piece| &mut piece.versions) {
            if !shape.turning.is_empty() {
                shape.normals = std::mem::take(&mut shape.turning);
            }
        }
        let mut one = own.gathered(|_| 0);
        // Unreal takes no dots in the names of shapes, and warns about each.
        let mut taken: Vec<String> = one.faces.iter().map(|face| face.name.clone()).collect();
        for bend in &mut one.bends {
            bend.name = bend.name.replace(|c: char| !c.is_alphanumeric(), "_");
            while taken.contains(&bend.name) {
                bend.name.push('_');
            }
            taken.push(bend.name.clone());
            // What belongs to plates has become a part of the skin.
            if self
                .pieces
                .first()
                .is_some_and(|piece| piece.kind == Kind::Skin)
            {
                for (_, versions) in std::mem::take(&mut bend.plates) {
                    if bend.moves.is_empty() {
                        bend.moves = versions;
                    } else {
                        let own = bend.moves.iter_mut().zip(versions);
                        own.for_each(|(own, more)| own.extend(more));
                    }
                }
            }
        }
        let points = one
            .pieces
            .iter()
            .flat_map(|piece| &piece.versions[0].mesh.points);
        let lowest = points.map(|p| p.y).fold(f32::INFINITY, f32::min);
        let down = Vec3::Y * ground.unwrap_or(if lowest.is_finite() { lowest } else { 0.0 });
        one.place(|p| p - down, |v| v, Quat::IDENTITY);
        one
    }

    /// The same with z up, for Unreal.
    pub fn for_unreal(&self, ground: Option<f32>) -> Self {
        let mut one = self.for_engine(ground);
        let turn = |v: Vec3| Vec3::new(v.x, -v.z, v.y);
        one.place(turn, turn, Quat::from_rotation_x(FRAC_PI_2));
        one
    }

    /// Moves and turns all of it. The three say the same, for places, ways and joints.
    fn place(&mut self, at: impl Fn(Vec3) -> Vec3, way: impl Fn(Vec3) -> Vec3, turned: Quat) {
        for shape in self.pieces.iter_mut().flat_map(|piece| &mut piece.versions) {
            shape.mesh.points.iter_mut().for_each(|p| *p = at(*p));
            shape.normals.iter_mut().for_each(|n| *n = way(*n));
        }
        let bends = self.bends.iter_mut();
        let bends = bends.flat_map(|b| {
            b.moves
                .iter_mut()
                .chain(b.plates.iter_mut().flat_map(|(_, all)| all))
        });
        let faces = self.faces.iter_mut().flat_map(|face| &mut face.moves);
        for (_, by, normal) in bends.chain(faces.flat_map(|(_, all)| all)).flatten() {
            (*by, *normal) = (way(*by), way(*normal));
        }
        for joint in &mut self.joints {
            joint.position = at(joint.position);
            joint.turn = turned * joint.turn;
        }
        for track in self.clips.iter_mut().flat_map(|clip| &mut clip.tracks) {
            // All others are relative to their parents.
            if self.joints[track.joint].parent.is_none() {
                track.turns.iter_mut().for_each(|to| *to = turned * *to);
                track.places.iter_mut().for_each(|p| *p = at(*p));
            }
        }
    }

    /// The same model with every piece made a part of its host.
    fn gathered(&self, host: impl Fn(usize) -> usize) -> Self {
        let mut pieces: Vec<Piece> = Vec::new();
        // Where each piece went, and how many points were there before, in every version.
        let mut went = vec![(0, Vec::new()); self.pieces.len()];
        for (i, piece) in self.pieces.iter().enumerate() {
            if host(i) == i {
                went[i] = (pieces.len(), vec![0; piece.versions.len()]);
                pieces.push(piece.clone());
            }
        }
        for (i, piece) in self.pieces.iter().enumerate() {
            if host(i) != i {
                let to = went[host(i)].0;
                let own = pieces[to].kind;
                let versions = pieces[to].versions.iter_mut().zip(&piece.versions);
                let before = versions.map(|(all, part)| {
                    let last = all.kinds.last().map_or(own, |(_, kind)| *kind);
                    if last != piece.kind {
                        all.kinds.push((all.mesh.quads.len(), piece.kind));
                    }
                    all.append(part)
                });
                went[i] = (to, before.collect());
            }
        }
        let gather = |moves: &[(usize, Vec<Moves>)]| {
            let mut all: Vec<(usize, Vec<Moves>)> = Vec::new();
            for (piece, versions) in moves {
                let (to, before) = &went[*piece];
                let moved = versions.iter().zip(before).map(|(moves, before)| {
                    let moves = moves
                        .iter()
                        .map(|(p, by, normal)| (p + before, *by, *normal));
                    moves.collect::<Moves>()
                });
                match all.iter_mut().find(|(other, _)| other == to) {
                    Some((_, own)) => own.iter_mut().zip(moved).for_each(|(a, b)| a.extend(b)),
                    None => all.push((*to, moved.collect())),
                }
            }
            all
        };
        let mut joined = self.clone();
        for bend in &mut joined.bends {
            bend.plates = gather(&bend.plates);
        }
        for face in &mut joined.faces {
            face.moves = gather(&face.moves);
        }
        joined.pieces = pieces;
        joined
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

/// The solid limb in the skeleton that a secondary one grows from, unless the artist wants it
/// in a layer of its own.
fn host(armature: &Armature, name: &str) -> Option<String> {
    let first = armature.find(name)?;
    if !armature.is_secondary(first) || armature.export_layer(name).is_some() {
        return None;
    }
    let below = std::iter::successors(armature.parent_of(first), |j| armature.parent_of(*j));
    let mut limbs = below.filter_map(|joint| armature.solid_root(joint));
    let limb = limbs.find(|limb| !armature.is_secondary(*limb))?;
    Some(armature.name(limb).to_owned())
}

/// The joints that stay out of the skeleton.
pub(crate) fn secondary(armature: &Armature) -> Vec<JointId> {
    let joints = armature.joints(&flesh_kernel::Pose::default()).into_iter();
    let joints = joints.map(|(joint, _)| joint);
    joints
        .filter(|joint| armature.is_secondary(*joint))
        .collect()
}

/// The area of the quads around each point.
fn areas(quads: &[[u32; 4]], points: &[Vec3]) -> Vec<f32> {
    let mut areas = vec![0.0; points.len()];
    for quad in quads {
        let [a, b, c, d] = quad.map(|i| points[i as usize]);
        let area = (c - a).cross(d - b).length();
        quad.iter().for_each(|i| areas[*i as usize] += area);
    }
    areas
}

/// The most rounds of looking for folds in the cheeks behind a shut mouth.
const UNFOLD: usize = 40;
/// How far from the hollow of a mouth skin is cheek, in radii of the lips.
const CHEEK_FROM: f32 = 1.2;
/// How far around skin that a jaw pulls along partly its pull is spread, relative to the length
/// of the head.
const CHEEK_FAR: f32 = 0.12;
/// How much shorter that is on lips and in a mouth.
const LIP_FAR: f32 = 3.0;
/// In how many steps.
const CHEEK_ROUNDS: usize = 400;

/// Which points of a skin are not on lips or in a mouth. `open` is where they are with the
/// mouths `ajar`.
fn outside_mouths(mesh: &Mesh, open: &[Vec3], ajar: &Field) -> Vec<bool> {
    let is_lip = mesh.lips();
    let is_outside = |(p, is_lip): (&Vec3, &bool)| {
        if !mesh.lips.is_empty() {
            return !is_lip;
        }
        let away = |head: &flesh_kernel::PosedHead| head.from_mouth(*p) * head.posed.length;
        let mut heads = ajar.heads().iter();
        heads.all(|head| away(head) > CHEEK_FROM * head.lip())
    };
    open.par_iter().zip(&is_lip).map(is_outside).collect()
}

/// Shut jaws squash the cheeks behind the corners of the mouth to a line. This spreads the
/// points there evenly over the `shut` skin. [`Skeleton::stretch_cheeks`] then has
/// to weigh them again.
fn spread_cheeks(shape: &mut Shape, open: &[Vec3], ajar: &Field, shut: Surface) {
    let mesh = &mut shape.mesh;
    let (before, after) = (areas(&mesh.quads, open), areas(&mesh.quads, &mesh.points));
    let is_outside = outside_mouths(mesh, open, ajar);
    let is_outside = |i: usize| is_outside[i];
    let mut is_loose: Vec<bool> = (0..open.len())
        .map(|i| mesh.points[i] != open[i] && after[i] < SQUASHED * before[i])
        .collect();
    let near = mesh.neighbors();
    for _ in 0..CHEEK {
        let around = |i: usize| near[i].iter().any(|n| is_loose[*n as usize]);
        let next = (0..open.len()).map(|i| is_loose[i] || around(i) && is_outside(i));
        is_loose = next.collect();
    }
    let loose: Vec<usize> = (0..open.len()).filter(|i| is_loose[*i]).collect();
    for _ in 0..SPREAD {
        let moved = loose.par_iter().map(|i| {
            let p = mesh.points[*i];
            let around = near[*i].iter().map(|n| mesh.points[*n as usize]);
            let middle = around.sum::<Vec3>() / near[*i].len() as f32;
            let p = p.lerp(middle, 0.7);
            // The corners themselves have no skin of their own while they are shut.
            if is_outside(*i) { shut.settle(p) } else { p }
        });
        let moved: Vec<Vec3> = moved.collect();
        for (i, p) in loose.iter().zip(moved) {
            mesh.points[*i] = p;
        }
    }
}

/// Evens out the skin behind the corners of shut mouths where a quad is still folded over.
fn unfold_cheeks(shape: &mut Shape, open: &[Vec3], ajar: &Field, shut: Surface) {
    let mesh = &mut shape.mesh;
    let is_outside = outside_mouths(mesh, open, ajar);
    // Only there, since eyes and the throat have folds of their own.
    let is_cheek = |i: usize| {
        let p = mesh.points[i];
        let mut heads = ajar.heads().iter();
        heads.any(|head| {
            let (middle, reach) = head.bounding_sphere();
            let is_near = open[i].distance(middle) < reach && head.from_mouth(open[i]) < CHEEK_FAR;
            let is_behind = head.behind_corners(p) * head.flat() >= 1.0;
            is_near && (is_behind || is_outside[i] && head.flat() > 0.0)
        })
    };
    let is_cheek: Vec<bool> = (0..open.len()).map(is_cheek).collect();
    let near = mesh.neighbors();
    for _ in 0..UNFOLD {
        let folded = mesh.quads.par_iter().filter(|quad| {
            if !quad.iter().all(|i| is_cheek[*i as usize]) {
                return false;
            }
            let [a, b, c, d] = quad.map(|i| mesh.points[i as usize]);
            let out = shut.gradient((a + b + c + d) * 0.25);
            [[a, b, d], [b, c, a], [c, d, b], [d, a, c]]
                .iter()
                .any(|[p, next, last]| (next - p).cross(last - p).dot(out) <= 0.0)
        });
        let folded: Vec<&[u32; 4]> = folded.collect();
        if folded.is_empty() {
            break;
        }
        let around = folded.into_iter().flatten().flat_map(|i| {
            let i = *i as usize;
            near[i].iter().map(|n| *n as usize).chain([i])
        });
        let mut loose: Vec<usize> = around.filter(|i| is_cheek[*i]).collect();
        loose.sort_unstable();
        loose.dedup();
        let moved = loose.par_iter().map(|i| {
            let around = near[*i].iter().map(|n| mesh.points[*n as usize]);
            let middle = around.sum::<Vec3>() / near[*i].len() as f32;
            shut.settle(mesh.points[*i].lerp(middle, 0.7))
        });
        let moved: Vec<Vec3> = moved.collect();
        for (i, p) in loose.into_iter().zip(moved) {
            mesh.points[i] = p;
        }
    }
}

/// Works out the normals of a skin whose mouths were just closed. `open` is where its points
/// were, and its normals are still those from there.
fn close_normals(shape: &mut Shape, open: &[Vec3], ajar: &Field, jaws: &[Option<usize>]) {
    let weights = &shape.weights;
    // The joints that open the mouths, and how much of that a point does.
    let turns = |i: usize| {
        let heads = ajar.heads().iter().zip(jaws);
        heads.filter_map(move |(head, jaw)| {
            let (mouth, jaw) = (head.mouth?, (*jaw)?);
            let share = weights[i].iter().find(|(joint, _)| *joint == jaw)?.1;
            let hinge = head.posed.outside(mouth.hinge());
            let turn = mouth.open - head.rest_open;
            Some((share, hinge, head.posed.turn * Vec3::X, turn))
        })
    };
    let mesh = &shape.mesh;
    let mut wide = mesh.clone();
    for (i, p) in wide.points.iter_mut().enumerate() {
        for (share, hinge, axis, turn) in turns(i) {
            *p = p.lerp(
                hinge + Quat::from_axis_angle(axis, turn) * (*p - hinge),
                share,
            );
        }
    }
    let (shut, wide) = (mesh.normals(), wide.normals());
    let (before, after) = (areas(&mesh.quads, open), areas(&mesh.quads, &mesh.points));
    let all = (0..open.len()).map(|i| {
        let own = shape.normals[i];
        if mesh.points[i] == open[i] {
            return [own; 3];
        }
        let (closed, opened) = (shut[i], wide[i]);
        let back = turns(i).fold(opened, |normal, (share, _, axis, turn)| {
            // What a mix of standing still and turning with the jaw turns by.
            let (sin, cos) = turn.sin_cos();
            let turn = (share * sin).atan2(1.0 - share + share * cos);
            Quat::from_axis_angle(axis, -turn) * normal
        });
        // Skin that is squashed while the mouth is shut shows more when it is open.
        let left = after[i] / before[i].max(1e-12);
        let shows = ((left - 0.3) / 0.4).clamp(0.0, 1.0);
        [closed, opened, back.lerp(closed, shows).normalize_or(back)]
    });
    let all: Vec<[Vec3; 3]> = all.collect();
    let [closed, opened, turning] = [0, 1, 2].map(|k| all.iter().map(|n| n[k]).collect());
    shape.normals = closed;
    if !ajar.heads().is_empty() {
        (shape.open_normals, shape.turning) = (opened, turning);
    }
}

/// `light` is the surface that the normals are from.
fn versions(
    [surface, light]: [Surface; 2],
    density: Density,
    weigh: impl Fn(&Mesh) -> Vec<Shares>,
) -> Result<Vec<Shape>, MeshError> {
    let meshes = mesh(surface, density)?.into_iter().rev();
    let shape = |mesh: Mesh| {
        let points = mesh.points.par_iter();
        let normals = points.map(|p| light.gradient(*p).normalize_or(Vec3::Y));
        let mut normals: Vec<Vec3> = normals.collect();
        soften(light, &mesh, &mut normals);
        // Where skin was stretched over a gap, the surface under it faces another way.
        for (normal, flat) in normals.iter_mut().zip(mesh.normals()) {
            if normal.dot(flat) < ASKEW {
                *normal = flat;
            }
        }
        let weights = weigh(&mesh);
        Shape {
            normals,
            weights,
            uvs: Vec::new(),
            open: Vec::new(),
            open_normals: Vec::new(),
            turning: Vec::new(),
            depths: Vec::new(),
            kinds: Vec::new(),
            mesh,
        }
    };
    Ok(meshes.map(shape).collect())
}

/// Gives all pieces their places in the textures.
fn lay_out(pieces: &mut [Piece], joints: &[Joint], field: &Field) {
    let limbs = limbs(joints);
    for kind in [Kind::Skin, Kind::Plate, Kind::Eye, Kind::Tooth] {
        let same = pieces.par_iter_mut().filter(|piece| piece.kind == kind);
        let mut same: Vec<&mut Piece> = same.collect();
        let flats = same.par_iter_mut().map(|piece| -> Vec<Vec<Flat>> {
            let versions = &mut piece.versions;
            if !versions[0].mesh.flats.is_empty() {
                let flats = versions.iter_mut().map(|shape| &mut shape.mesh.flats);
                return flats.map(std::mem::take).collect();
            }
            let coarsest = &versions[versions.len() - 1];
            let limb = |quad: &[u32; 4]| -> u32 {
                let mut sums = vec![0.0; joints.len()];
                for (joint, share) in quad.iter().flat_map(|i| &coarsest.weights[*i as usize]) {
                    sums[limbs[*joint]] += share;
                }
                let most = (0..sums.len()).max_by(|a, b| sums[*a].total_cmp(&sums[*b]));
                most.unwrap_or(0) as u32
            };
            let parts: Vec<u32> = coarsest.mesh.quads.iter().map(limb).collect();
            // With mouths open, or cheeks would get too few pixels for when they stretch.
            let laid = |shape: &Shape| {
                let mut mesh = shape.mesh.clone();
                if !shape.open.is_empty() {
                    mesh.points.clone_from(&shape.open);
                }
                mesh
            };
            let shown = shown(&laid(coarsest), &coarsest.normals, field);
            let meshes = versions.iter().rev().map(laid);
            let mut flats = unwrap(&meshes.collect::<Vec<_>>(), &parts, &shown);
            flats.reverse();
            flats
        });
        let mut flats: Vec<Vec<Vec<Flat>>> = flats.collect();
        pack(&mut flats);
        for (piece, flats) in same.into_iter().zip(flats) {
            for (shape, flats) in piece.versions.iter_mut().zip(flats) {
                shape.uvs = flats.iter().map(|flat| flat.corners).collect();
            }
        }
    }
}

/// The first joint of the limb that each joint is in. A new limb starts where a skeleton
/// forks, and a jaw is one of its own. Eyelids belong to what they are on.
pub(crate) fn limbs(joints: &[Joint]) -> Vec<usize> {
    let is_bone = |i: usize| joints[i].role == Role::Bone;
    let mut limbs: Vec<usize> = Vec::new();
    for (i, joint) in joints.iter().enumerate() {
        let on = joint.parent.filter(|parent| {
            let children = (0..joints.len()).filter(|j| joints[*j].parent == Some(*parent));
            matches!(
                joint.role,
                Role::Eye | Role::Twist | Role::Jiggle | Role::Strip
            ) || is_bone(i) && children.filter(|j| is_bone(*j)).count() == 1
        });
        limbs.push(on.map_or(i, |parent| limbs[parent]));
    }
    limbs
}

/// How much each point of the skin is seen, for seams to go where it is little: in creases,
/// underneath, behind, and on the inside of limbs.
fn shown(mesh: &Mesh, normals: &[Vec3], field: &Field) -> Vec<f32> {
    let surface = Surface::skin(field);
    let (_, size) = field.bounding_sphere();
    let middle = field.parts()[0].posed.start().x;
    let points = mesh.points.par_iter().zip(normals);
    let shown = points.map(|(p, out)| {
        let free = [0.02, 0.05, 0.12, 0.25].map(|far| {
            let far = far * size;
            (surface.distance(*p + *out * far) / far).clamp(0.0, 1.0)
        });
        let free = 0.25 * free.iter().sum::<f32>();
        let aside = (p.x - middle) / size;
        let outward = out.x * (10.0 * aside).clamp(-1.0, 1.0);
        let toward = 1.0 + 0.45 * out.y + 0.3 * out.z + 0.45 * outward;
        // The line down the middle is a fine place for a seam.
        let place = if aside.abs() < 1e-4 { 0.6 } else { 1.0 };
        0.15 + free * free * toward.max(0.1) * place
    });
    shown.collect()
}

/// The joints of an eye.
pub(crate) struct EyeJoints {
    /// `None` for an opening without a ball.
    pub(crate) ball: Option<usize>,
    pub(crate) lids: Vec<usize>,
}

pub(crate) struct Skeleton {
    pub(crate) joints: Vec<Joint>,
    /// The place in the skeleton of each joint of the armature, in order. The belly of a
    /// muscle has none of its own, because it does not bend, and neither have secondary
    /// joints.
    pub(crate) places: Vec<(JointId, usize)>,
    /// The joint that moves each part of the field.
    movers: Vec<usize>,
    /// The limbs that wring, and which of them each part of the field is in.
    pub(crate) limbs: Vec<Wrung>,
    wrings: Vec<Option<usize>>,
    /// The flesh that jiggles, and which of it is around each part of the field.
    soft: Vec<Soft>,
    jiggles: Vec<Option<usize>>,
    /// The joint of the jaw in each head of the field that has a mouth.
    pub(crate) jaws: Vec<Option<usize>>,
    /// The joints of each eye of the field: the ball, the upper and the lower lid.
    pub(crate) eyes: Vec<EyeJoints>,
}

/// A limb that wrings when the joint at its end twists.
pub(crate) struct Wrung {
    pub(crate) id: JointId,
    /// The bones in it, and the joints that move those.
    bones: Vec<JointId>,
    movers: Vec<usize>,
    pub(crate) ends: [Vec3; 2],
    thick: f32,
    /// The first of its [`TWISTS`] joints, which are in a row.
    first: usize,
}

impl Wrung {
    /// The joints that go along when its end twists, with their shares if this much of the
    /// twist does.
    pub(crate) fn along_joints(&self, wring: f32) -> impl Iterator<Item = (usize, f32)> {
        let share = move |i| wring * (i + 1) as f32 / TWISTS as f32;
        let first = self.first;
        (0..TWISTS).map(move |i| (first + i, share(i)))
    }

    /// How far along it a point is, from 0 to 1.
    fn along(&self, p: Vec3) -> f32 {
        let way = self.ends[1] - self.ends[0];
        ((p - self.ends[0]).dot(way) / way.length_squared().max(1e-12)).clamp(0.0, 1.0)
    }

    /// Gives what a joint of the limb has of a point there to the joints that twist.
    fn split(&self, joint: usize, share: f32, t: f32) -> [(usize, f32); 2] {
        let t = t * TWISTS as f32;
        let before = (t as usize).min(TWISTS - 1);
        let part = t - before as f32;
        let own = match before {
            0 => joint,
            _ => self.first + before - 1,
        };
        [
            (own, share * (1.0 - part)),
            (self.first + before, share * part),
        ]
    }
}

/// The flesh around a bone that has a joint of its own to jiggle with.
struct Soft {
    /// What it is made of. A muscle on the bone divides it.
    bones: Vec<JointId>,
    joint: usize,
    /// What it hangs on. It moves all skin around the bone that this would move otherwise, up
    /// to where the next flesh takes over, because skin does not jiggle less at a joint.
    parent: usize,
}

/// What the variants of a creature come from.
pub(crate) struct Original<'a> {
    pub(crate) armature: &'a Armature,
    pub(crate) joints: Vec<Joint>,
}

impl<'a> Original<'a> {
    /// `None` if the variant has other joints, as if someone built on it.
    pub(crate) fn new(armature: &'a Armature, variant: &Armature) -> Option<Self> {
        let joints = |armature: &Armature| {
            let joints = armature.joints(&flesh_kernel::Pose::default()).into_iter();
            let joints = joints.map(|(id, _)| {
                let name = armature.name(id).to_owned();
                (id, name, armature.parent_of(id), armature.is_belly(id))
            });
            joints.collect::<Vec<_>>()
        };
        if joints(armature) != joints(variant) {
            return None;
        }
        let field = armature.compile().ok()?;
        let joints = Skeleton::new([armature; 2], &field, &secondary(variant)).joints;
        Some(Self { armature, joints })
    }
}

impl Skeleton {
    /// With its joints turned as in the original at rest, wherever they are.
    pub(crate) fn like(mut self, original: Option<&Original>) -> Self {
        for joint in &mut self.joints {
            let theirs = original.into_iter().flat_map(|original| &original.joints);
            if let Some(theirs) = theirs.into_iter().find(|other| other.name == joint.name) {
                joint.turn = theirs.turn;
            }
        }
        self
    }

    /// The same skeleton for another field of the same creature.
    pub(crate) fn wearing(self, armature: &Armature, field: &Field) -> Self {
        let movers = field.parts().iter();
        let movers = movers.map(|part| self.mover(armature, &part.name));
        Self {
            movers: movers.collect(),
            wrings: wrings(&self.limbs, armature, field),
            jiggles: jiggles(&self.soft, armature, field),
            ..self
        }
    }

    /// The skeleton of the first of two armatures. It is a variant of the second, which
    /// decides what joints there are.
    pub(crate) fn new(
        [armature, original]: [&Armature; 2],
        field: &Field,
        secondary: &[JointId],
    ) -> Self {
        let mut joints: Vec<Joint> = Vec::new();
        let mut places: Vec<(JointId, usize)> = Vec::new();
        for (id, position) in armature.joints(&flesh_kernel::Pose::default()) {
            let parent = armature.parent_of(id).map(|parent| place(&places, parent));
            let is_left_out = armature.is_belly(id) || secondary.contains(&id);
            if let (true, Some(parent)) = (is_left_out, parent) {
                places.push((id, parent));
                continue;
            }
            places.push((id, joints.len()));
            joints.push(Joint {
                name: armature.name(id).to_owned(),
                role: Role::Bone,
                parent,
                position,
                turn: Quat::IDENTITY,
            });
        }
        let mut skeleton = Self {
            joints,
            places,
            movers: Vec::new(),
            limbs: Vec::new(),
            wrings: Vec::new(),
            soft: Vec::new(),
            jiggles: Vec::new(),
            jaws: Vec::new(),
            eyes: Vec::new(),
        };
        let movers = field
            .parts()
            .iter()
            .map(|part| skeleton.mover(armature, &part.name));
        skeleton.movers = movers.collect();

        // Along the first bone that goes on from there. A tip points like the one before.
        let mut is_turned = vec![false; skeleton.joints.len()];
        for (part, mover) in field.parts().iter().zip(&skeleton.movers) {
            // What is left out does not show which way the joint before it points.
            let start = armature
                .find(&part.name)
                .and_then(|id| armature.parent_of(id));
            let is_own = start.is_none_or(|start| !secondary.contains(&start));
            if is_own && !part.is_muscle && !is_turned[*mover] {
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
                    role: Role::Jaw,
                    parent: Some(parent),
                    position: place.outside(mouth.hinge()),
                    turn: Quat::from_mat3(&turn).normalize(),
                });
                skeleton.joints.len() - 1
            });
            skeleton.jaws.push(jaw);
        }
        for eye in field.eyes() {
            let parent = skeleton.mover(armature, &eye.home);
            // Other tools find the other side by the end of a name.
            let (name, side) = ["_left", "_right"]
                .iter()
                .find_map(|side| Some((eye.name.strip_suffix(side)?, *side)))
                .unwrap_or((&eye.name, ""));
            let mut add = |part: &str, turn: Quat| {
                let [across, up, out] = [Vec3::X, Vec3::Y, Vec3::Z].map(|way| turn * way);
                let turn = glam::Mat3::from_cols(across, out, -up);
                skeleton.joints.push(Joint {
                    name: format!("{name}{part}{side}"),
                    role: Role::Eye,
                    parent: Some(parent),
                    position: eye.center,
                    turn: Quat::from_mat3(&turn).normalize(),
                });
                skeleton.joints.len() - 1
            };
            let ball = eye.has_ball.then(|| add("", eye.gaze));
            let lids = (1..=eye.lids.len()).map(|i| match (eye.lids.len(), i) {
                (1, _) => add("_lid", eye.turn),
                (2, 1) => add("_upper_lid", eye.turn),
                (2, _) => add("_lower_lid", eye.turn),
                _ => add(&format!("_lid{i}"), eye.turn),
            });
            let lids = lids.collect();
            skeleton.eyes.push(EyeJoints { ball, lids });
        }
        skeleton.add_twists([armature, original], field, secondary);
        skeleton.add_jiggles([armature, original], field);
        skeleton
    }

    /// Adds the joints that move soft flesh, after all others, if the creature jiggles.
    fn add_jiggles(&mut self, [armature, original]: [&Armature; 2], field: &Field) {
        // Of the original, or some variants would have more joints.
        let lumps = match original.jiggle() > 0.0 {
            true => original.lumps(),
            false => Vec::new(),
        };
        for lump in lumps {
            let name = original.name(lump.joint);
            let Some(joint) = armature.find(name) else {
                continue;
            };
            let mut bones = vec![joint];
            let mut start = armature.parent_of(joint);
            while let Some(belly) = start.filter(|start| armature.is_belly(*start)) {
                bones.push(belly);
                start = armature.parent_of(belly);
            }
            let Some(start) = start else {
                continue;
            };
            let mover = self.mover(armature, name);
            // On a limb that wrings it goes along with what wrings the most like its middle.
            let limb = self.limbs.iter().find(|limb| limb.bones.contains(&joint));
            let parent = limb.map_or(mover, |limb| {
                let ends = original
                    .wrung_before(limb.id)
                    .map_or(limb.ends, |(_, from)| {
                        [from, original.joint_at_rest(limb.id).position]
                    });
                let way = ends[1] - ends[0];
                let t = (lump.at - ends[0]).dot(way) / way.length_squared().max(1e-12);
                match (t.clamp(0.0, 1.0) * TWISTS as f32).round() as usize {
                    0 => mover,
                    i => limb.first + i - 1,
                }
            });
            let ends = [start, joint].map(|id| armature.joint_at_rest(id).position);
            self.soft.push(Soft {
                bones,
                joint: self.joints.len(),
                parent,
            });
            self.joints.push(Joint {
                name: format!("{name}{JIGGLE}"),
                role: Role::Jiggle,
                parent: Some(parent),
                position: 0.5 * (ends[0] + ends[1]),
                turn: self.joints[parent].turn,
            });
        }
        self.jiggles = jiggles(&self.soft, armature, field);
    }

    /// Adds the joints that spread a twist along long limbs, after all others.
    fn add_twists(
        &mut self,
        [armature, original]: [&Armature; 2],
        field: &Field,
        secondary: &[JointId],
    ) {
        // Of the original, or some variants would have more joints.
        let joints = original.joints(&flesh_kernel::Pose::default());
        let middle = joints.iter().map(|(_, p)| *p).sum::<Vec3>() / joints.len() as f32;
        let size = joints.iter().map(|(_, p)| p.distance(middle));
        let size = size.fold(0.0, f32::max);
        for (id, own) in self.places.clone() {
            // What nothing hangs on shows no twist.
            let goes_on = self.joints.iter().any(|joint| joint.parent == Some(own));
            if armature.is_belly(id) || secondary.contains(&id) || !goes_on {
                continue;
            }
            let long = |armature: &Armature| {
                let (bones, start) = armature.wrung_before(id)?;
                let end = armature.joint_at_rest(id);
                let first = armature.parent_of(*bones.last()?);
                let near = first.map_or(end.radius, |first| armature.joint_at_rest(first).radius);
                let thick = end.radius.max(near.min(2.0 * end.radius));
                Some((bones, [start, end.position], thick))
            };
            let is_long =
                |([a, b], thick): ([Vec3; 2], f32)| a.distance(b) > (LONG * thick).max(BIG * size);
            let is_long = long(original).is_some_and(|(_, ends, thick)| is_long((ends, thick)));
            let Some((bones, ends, thick)) = long(armature).filter(|_| is_long) else {
                continue;
            };
            let movers = bones
                .iter()
                .map(|bone| self.mover(armature, armature.name(*bone)));
            let movers: Vec<usize> = movers.collect();
            let parent = movers[movers.len() - 1];
            let part = field.parts().iter().find(|part| {
                let is_first = armature.find(&part.name) == bones.last().copied();
                is_first && !part.is_muscle
            });
            let turn = part.map_or(self.joints[parent].turn, |part| {
                let [side, axis, front] = part.rest.frame();
                Quat::from_mat3(&glam::Mat3::from_cols(side, axis, front)).normalize()
            });
            let first = self.joints.len();
            let name = armature.name(id);
            // Other tools find the other side by the end of a name.
            let (name, side) = ["_left", "_right"]
                .iter()
                .find_map(|side| Some((name.strip_suffix(side)?, *side)))
                .unwrap_or((name, ""));
            for i in 1..=TWISTS {
                self.joints.push(Joint {
                    name: format!("{name}_twist{i}{side}"),
                    role: Role::Twist,
                    parent: Some(parent),
                    position: ends[0].lerp(ends[1], i as f32 / TWISTS as f32),
                    turn,
                });
            }
            self.limbs.push(Wrung {
                id,
                bones,
                movers,
                ends,
                thick,
                first,
            });
        }
        self.wrings = wrings(&self.limbs, armature, field);
    }

    /// The limbs that wring, for whoever moves the skeleton.
    fn twists(&self, armature: &Armature) -> Vec<Twist> {
        let twists = self.limbs.iter().map(|limb| {
            let way = (limb.ends[1] - limb.ends[0]).normalize_or(Vec3::Y);
            // As far as the joint goes, up to a quarter turn.
            let turns = [1.0, -1.0]
                .map(|side| side * std::f32::consts::FRAC_PI_2)
                .map(|angle| {
                    let mut pose = flesh_kernel::Pose::default();
                    pose.bend(limb.id, Quat::from_axis_angle(way, angle));
                    armature.settled(&pose).rotation(limb.id)
                });
            let far = |turn: &Quat| turn.angle_between(Quat::IDENTITY);
            let turn = turns
                .into_iter()
                .reduce(|a, b| if far(&b) > 1.01 * far(&a) { b } else { a });
            let wring = armature.joint_at_rest(limb.id).wring;
            Twist {
                joint: place(&self.places, limb.id),
                along: limb.along_joints(wring).collect(),
                turn: turn.unwrap_or_default(),
            }
        });
        twists.collect()
    }

    /// What moves a stiff thing that sits on a limb, if the limb wrings there.
    fn wrung(&self, shares: Vec<(usize, f32)>, at: Vec3) -> Vec<(usize, f32)> {
        let mut all = Vec::new();
        for (joint, share) in shares {
            let on = self
                .limbs
                .iter()
                .filter(|limb| limb.movers.contains(&joint));
            let away = |limb: &&Wrung| {
                let [a, b] = limb.ends;
                at.distance(a.lerp(b, limb.along(at)))
            };
            let on = on.min_by(|a, b| away(a).total_cmp(&away(b)));
            match on.filter(|limb| away(limb) < NEAR * limb.thick) {
                Some(limb) => all.extend(limb.split(joint, share, limb.along(at))),
                None => all.push((joint, share)),
            }
        }
        strongest(all)
    }

    /// The joint that moves a bone: the one it starts from, not the one it is named after.
    fn mover(&self, armature: &Armature, bone: &str) -> usize {
        let Some(joint) = armature.find(bone) else {
            return 0;
        };
        place(&self.places, armature.parent_of(joint).unwrap_or(joint))
    }

    /// What moves a point of the solid piece that starts with the bone called `first`. The
    /// joints in it share, as they can bend a little if it is not all solid.
    pub(crate) fn on_solid(&self, armature: &Armature, first: &str, p: Vec3) -> Vec<(usize, f32)> {
        let Some(first) = armature.find(first) else {
            return vec![(0, 1.0)];
        };
        let at = |joint: JointId| armature.joint_at_rest(joint).position;
        let mover = |bone: JointId| self.mover(armature, armature.name(bone));
        let mut bones = armature.solid_piece(first);
        // The first bone of one that sprouts turns together with the next.
        if armature.is_sprout(first) && bones.len() > 1 {
            bones.remove(0);
        }
        let place = |bone: &JointId| {
            let start = armature.parent_of(*bone).map_or(Vec3::ZERO, at);
            let along = at(*bone) - start;
            let t = (p - start).dot(along) / along.length_squared().max(1e-12);
            let t = t.clamp(0.0, 1.0);
            (t, p.distance(start + along * t))
        };
        let places: Vec<(f32, f32)> = bones.iter().map(place).collect();
        let nearest = (0..bones.len()).min_by(|a, b| places[*a].1.total_cmp(&places[*b].1));
        let nearest = nearest.expect("a piece has a bone");
        let (t, _) = places[nearest];
        // Halfway between both at a joint, as in the kernel.
        let (other, share) = match t < 0.5 {
            true => (nearest.checked_sub(1), 0.5 - t),
            false => (Some(nearest + 1), t - 0.5),
        };
        let own = mover(bones[nearest]);
        // It sits on the limb that it grows from with its root.
        let root = armature.parent_of(first).filter(|_| nearest == 0);
        let root = root.map(|_| armature.start_of(first));
        let on = |shares: Vec<(usize, f32)>| match root {
            Some(root) => self.wrung(shares, root),
            None => shares,
        };
        match other.and_then(|other| bones.get(other)) {
            Some(other) if share > 1e-3 => {
                let mut all = on(vec![(own, 1.0 - share)]);
                all.iter_mut().for_each(|(_, own)| *own *= 1.0 - share);
                all.push((mover(*other), share));
                all
            }
            _ => on(vec![(own, 1.0)]),
        }
    }

    /// The joints of the limbs that move a point of the skin, with their shares, and how thick
    /// the nearest limb is.
    pub(crate) fn limb_shares(&self, field: &Field, p: Vec3) -> (Shares, f32) {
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
            let index = index.expect("a part of this field");
            let mut add = |joint: usize, share: f32| match shares
                .iter_mut()
                .find(|(other, _)| *other == joint)
            {
                Some((_, sum)) => *sum += share,
                None => shares.push((joint, share)),
            };
            let own = self.movers[index];
            let split = match self.wrings[index].map(|limb| &self.limbs[limb]) {
                Some(limb) => limb.split(own, share, limb.along(p)),
                None => [(own, share), (own, 0.0)],
            };
            let soft = self.jiggles[index].map(|soft| &self.soft[soft]);
            for (joint, own) in split {
                let soft = soft.filter(|soft| soft.parent == joint);
                add(soft.map_or(joint, |soft| soft.joint), own);
            }
        }
        (shares, thick)
    }

    /// What jaws, lids and solid clay add to the shares of the limbs. All of a patch of solid
    /// clay gets those of its middle.
    pub(crate) fn with_details(&self, field: &Field, p: Vec3, limbs: Shares) -> Shares {
        let held = held(field, p);
        let own = self.with_openings(field, p, limbs);
        if held.is_empty() {
            return own;
        }
        let total: f32 = held.iter().map(|(_, share)| share).sum();
        let mut all = Shares::new();
        mix(&mut all, &own, (1.0 - total).max(0.0));
        for (place, part) in held {
            let limbs = self.limb_shares(field, place).0;
            mix(&mut all, &self.with_openings(field, place, limbs), part);
        }
        all
    }

    /// Spreads the pull of the jaws evenly over cheeks and throat, along the skin and with the
    /// mouths shut. Lips only follow close to their corners. `open` is where the
    /// points were with the mouths `ajar`: what is squashed to a line since then would
    /// otherwise tear along it.
    fn stretch_cheeks(&self, shape: &mut Shape, open: &[Vec3], ajar: &Field) {
        let is_outside = outside_mouths(&shape.mesh, open, ajar);
        let is_outside = |i: usize| is_outside[i];
        let near = shape.mesh.neighbors();
        let points = &shape.mesh.points;
        for (head, jaw) in ajar.heads().iter().zip(&self.jaws) {
            let Some(jaw) = *jaw else {
                continue;
            };
            let share = |shares: &Shares| {
                let own = shares.iter().find(|(joint, _)| *joint == jaw);
                own.map_or(0.0, |(_, share)| *share)
            };
            let was: Vec<f32> = shape.weights.iter().map(share).collect();
            // Around all skin that goes along only partly. The cheeks of a snout are long, and
            // bend with its jaw as they are.
            let far = CHEEK_FAR * head.posed.length * head.flat();
            if far == 0.0 {
                continue;
            }
            let mut away = vec![f32::INFINITY; points.len()];
            let mut edge: Vec<usize> = (0..points.len())
                .filter(|i| {
                    let differs = |n: &u32| (was[*n as usize] - was[*i]).abs() > 0.02;
                    near[*i].iter().any(differs)
                })
                .collect();
            edge.iter().for_each(|i| away[*i] = 0.0);
            while !edge.is_empty() {
                let mut next = Vec::new();
                for i in edge {
                    for n in near[i].iter().map(|n| *n as usize) {
                        let slow = if is_outside(n) { 1.0 } else { LIP_FAR };
                        let to = away[i] + slow * points[i].distance(points[n]);
                        if to < far && to < away[n] - 1e-6 {
                            away[n] = to;
                            next.push(n);
                        }
                    }
                }
                edge = next;
            }
            let loose: Vec<usize> = (0..points.len()).filter(|i| away[*i] < far).collect();
            let mut now = was.clone();
            for _ in 0..CHEEK_ROUNDS {
                let evened = loose.par_iter().map(|i| {
                    let [mut sum, mut total] = [0.0; 2];
                    for n in near[*i].iter().map(|n| *n as usize) {
                        let part = 1.0 / points[*i].distance(points[n]).max(1e-3 * far);
                        sum += part * now[n];
                        total += part;
                    }
                    0.1 * now[*i] + 0.9 * sum / total.max(1e-12)
                });
                let evened: Vec<f32> = evened.collect();
                loose.iter().zip(evened).for_each(|(i, to)| now[*i] = to);
            }
            for i in loose {
                let shares = &mut shape.weights[i];
                shares.retain(|(joint, _)| *joint != jaw);
                if was[i] > 0.99 {
                    *shares = vec![(self.joints[jaw].parent.unwrap_or(jaw), 1.0)];
                }
                let others: f32 = shares.iter().map(|(_, share)| share).sum();
                let less = (1.0 - now[i]) / others.max(1e-6);
                shares.iter_mut().for_each(|(_, other)| *other *= less);
                shares.push((jaw, now[i]));
                *shares = strongest(std::mem::take(shares));
            }
        }
    }

    fn with_openings(&self, field: &Field, p: Vec3, mut shares: Shares) -> Shares {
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
        for (eye, joints) in field.eyes().iter().zip(&self.eyes) {
            let lids = eye.lid_shares(p);
            for (joint, share) in joints.lids.iter().copied().zip(lids) {
                if share > 0.0 {
                    shares
                        .iter_mut()
                        .for_each(|(_, other)| *other *= 1.0 - share);
                    shares.push((joint, share));
                }
            }
        }
        shares
    }
}

/// Which soft flesh is around each part of a field.
fn jiggles(soft: &[Soft], armature: &Armature, field: &Field) -> Vec<Option<usize>> {
    let parts = field.parts().iter().map(|part| {
        let bone = armature.find(&part.name)?;
        soft.iter().position(|soft| soft.bones.contains(&bone))
    });
    parts.collect()
}

/// Which of the limbs that wring each part of a field is in.
fn wrings(limbs: &[Wrung], armature: &Armature, field: &Field) -> Vec<Option<usize>> {
    let parts = field.parts().iter().map(|part| {
        let bone = armature.find(&part.name)?;
        limbs.iter().position(|limb| limb.bones.contains(&bone))
    });
    parts.collect()
}

fn place(places: &[(JointId, usize)], joint: JointId) -> usize {
    let found = places.iter().find(|(id, _)| *id == joint);
    found.map_or(0, |(_, place)| *place)
}
