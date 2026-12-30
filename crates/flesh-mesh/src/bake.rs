//! Paints textures from the real surface and what lies under it.

use std::ops::Range;

use bevy_mikktspace::{Geometry, TangentSpace, generate_tangents};
use flesh_kernel::{
    Cuts, Detail, Field, Finish, Mask, PaintBlend, Places, PosedCuts, PosedEye, PosedMask,
    PosedPlate, Pupil, Scar, ScarRelief, Shades, Site, Spread, Strand, Stuff, TaperedCapsule, Vec3,
    Within,
    noise::{cellular, fbm, perlin},
};
use glam::Vec2;
use rayon::prelude::*;

use crate::{
    Kind, Model, Piece, Shape, Undercoat,
    model::limbs,
    through::{Layers, Through},
    tint::{Corner, Relief, Stain},
    unwrap::cells,
};

/// A square picture that goes on all pieces of one [`Kind`].
#[derive(Clone, Debug)]
pub struct Texture {
    pub kind: Kind,
    /// What it shows, for the name of its file.
    pub shows: String,
    /// How many pixels are along each side.
    pub side: usize,
    /// 3 for colors, 1 for shades of gray.
    pub channels: usize,
    /// Row by row from the top.
    pub pixels: Vec<u8>,
}

impl Texture {
    /// What its file is called.
    pub fn file(&self) -> String {
        file(self.kind, &self.shows)
    }
}

pub(crate) fn file(kind: Kind, shows: &str) -> String {
    let kind = match kind {
        Kind::Skin => "skin",
        Kind::Plate => "plate",
        Kind::Eye => "eye",
        Kind::Tooth => "tooth",
        Kind::Hair => "hair",
    };
    format!("{kind}_{shows}.png")
}

/// What one pixel shows. Colors are as the screen takes them.
#[derive(Clone, Copy, Default)]
struct Look {
    color: [u8; 3],
    normal: [u8; 3],
    /// How open it is, how rough, and whether it is metal.
    surface: [u8; 3],
    limb: [u8; 3],
    muscle: u8,
    bone: u8,
    scar: u8,
    thickness: u8,
    /// The color of light that comes through from behind.
    translucency: [u8; 3],
    /// How much light goes in and comes out again nearby.
    subsurface: u8,
    /// How high what is on the skin stands, relative to the highest.
    height: u8,
}

/// How far a look stands out of the surface at most, next to the size of the creature.
const RAISED: f32 = 0.006;
/// The same colors as in the window.
const WOUND: Vec3 = Vec3::new(0.10, 0.002, 0.004);
/// Far down in an empty opening.
const HOLLOW: Vec3 = Vec3::new(0.006, 0.003, 0.003);
const IRIS_EDGE: Vec3 = Vec3::new(0.333, 0.183, 0.229);
const PUPIL: Vec3 = Vec3::splat(0.003);
/// What blood does to a color where it gathers.
const BLOOD: Vec3 = Vec3::new(1.0, 0.72, 0.74);
/// What is left of anything that burnt.
const CHAR: Vec3 = Vec3::new(0.012, 0.009, 0.008);

/// How near skin lies to other skin in a cleft that the mesh goes straight over, for the size of
/// the creature. That is about as wide as the finest quads.
const CLEFT: f32 = 0.012;
/// From where to where a mouth fades out around itself, in lips.
const ON_LIPS: [f32; 2] = [0.4, 1.2];
/// How much of a texture the pixels around each island cover that take the color of its edge.
/// Seen from afar, engines blend many pixels into one, and that must not mix in what is
/// between the islands.
const BLEED: f32 = 1.0 / 256.0;
/// Rows of pixels that are worked out together.
const BAND: usize = 32;
/// How far around a point other flesh can shade it, relative to the size of the creature.
const SHADE: f32 = 0.16;
/// How far out it looks for the other side of a small fold, relative to the same.
const CREASES: [f32; 2] = [0.0012, 0.004];
/// How thick flesh has to be to let no light through, relative to the same.
const OPAQUE: f32 = 0.2;
/// Where a seam ends, from the plate that makes it, in parts of the size.
const SEAM: f32 = 0.008;
/// How far apart pores are, relative to the same. It is 2 to 3 mm on a grown man.
const PORES: f32 = 0.0028;
/// How much of the skin is in a pore, see [`pore`].
const PORED: f32 = 0.135;
/// The breadth of oily and dry patches of skin, relative to the same.
const PATCHES: f32 = 0.12;

/// Paints all textures of a creature with these scars. Those of the skin and the plates
/// have `side` pixels along each side, and small things have fewer. Every one of the `masks`
/// becomes a texture of the skin and one of the plates. Each goes to `done` as soon as it is
/// ready, because large ones do not all fit in memory.
pub fn bake<'a, E>(
    model: &Model,
    scars: impl IntoIterator<Item = &'a Scar>,
    masks: &[Mask],
    coats: &Coats,
    side: usize,
    mut done: impl FnMut(Texture) -> Result<(), E>,
) -> Result<(), E> {
    // Somebody may take the eyeballs out, and then the sockets show.
    let mut field = model.open.without_balls();
    field.set_shades(coats.shades);
    let field = &field;
    // What was sculpted is in the clay already.
    let scars = scars.into_iter().filter(|scar| scar.brush().is_none());
    let scars: Vec<_> = scars.collect();
    let strands = |field| -> Vec<_> { scars.iter().map(|scar| scar.strand(field)).collect() };
    let limbs = limbs(&model.joints).into_iter();
    let limbs = limbs.map(|limb| hue(&model.joints[limb].name)).collect();
    let mut ground = Ground::new(field, &strands(field), coats, limbs);
    if !field.heads().is_empty() {
        let shut = &model.shut;
        ground.shut = Some((shut, ScarRelief::new(&strands(shut))));
    }
    let kinds = [
        (Kind::Skin, side),
        (Kind::Plate, side),
        (Kind::Eye, side / 4),
        (Kind::Tooth, side / 4),
    ];
    for (kind, side) in kinds {
        let pieces = model.pieces.iter().filter(|piece| piece.kind == kind);
        let pieces: Vec<(&Piece, Piece)> = pieces.map(|piece| (piece, opened(piece))).collect();
        let pieces = pieces.iter();
        let pieces: Vec<Patch> = pieces
            .map(|(shut, piece)| Patch::new(&ground, piece, &shut.versions[0]))
            .collect();
        if pieces.is_empty() {
            continue;
        }
        let who = who(&pieces, side);
        let look = |piece: &Patch, spot: &Spot, uv| {
            let mut look = ground.look(piece, spot, uv);
            if matches!(kind, Kind::Skin | Kind::Plate)
                && let Some((fur, hides)) = coats.under.over(spot.p)
            {
                look.color = shades(linear(look.color).lerp(fur, hides));
            }
            look
        };
        let sheet = Sheet {
            who: &who,
            pieces: &pieces,
            side,
        };
        let is_real = matches!(kind, Kind::Skin | Kind::Plate);
        let real = is_real.then_some(&ground);
        let looks = paint(&sheet, real, empty(&pieces[0], ground.field.shades()), look);
        let mut add = |shows: &str, channels, pick: &dyn Fn(&Look) -> [u8; 3]| {
            let mut pixels = Vec::with_capacity(channels * looks.len());
            for look in &looks {
                pixels.extend_from_slice(&pick(look)[..channels]);
            }
            done(Texture {
                kind,
                shows: shows.to_owned(),
                side,
                channels,
                pixels,
            })
        };
        add("color", 3, &|look| look.color)?;
        add("orm", 3, &|look| look.surface)?;
        if matches!(kind, Kind::Skin | Kind::Plate) {
            add("normal", 3, &|look| look.normal)?;
        }
        if kind == Kind::Skin {
            add("id", 3, &|look| look.limb)?;
            add("muscle", 1, &|look| [look.muscle; 3])?;
            add("bone", 1, &|look| [look.bone; 3])?;
            add("scar", 1, &|look| [look.scar; 3])?;
            add("thickness", 1, &|look| [look.thickness; 3])?;
            add("subsurface", 1, &|look| [look.subsurface; 3])?;
            add("translucency", 3, &|look| look.translucency)?;
            if field.hide().is_some() || coats.painted.iter().any(|layer| layer.finish.raised != 0)
            {
                add("height", 1, &|look| [look.height; 3])?;
            }
        }
        if !matches!(kind, Kind::Skin | Kind::Plate) {
            continue;
        }
        drop(looks);
        for mask in masks {
            let posed = mask.on(field);
            let amount = |piece: &Patch, spot: &Spot, _| bits(posed.at(spot.p, piece.plate));
            done(Texture {
                kind,
                shows: format!("mask_{}", mask.name()),
                side,
                channels: 1,
                pixels: paint(&sheet, None, 0, amount),
            })?;
        }
    }
    Ok(())
}

/// Paint that changes what the skin and the plates look like.
#[derive(Clone, Debug, Default)]
pub struct Coats {
    /// The last one is on top.
    pub painted: Vec<Layer>,
    /// Scars that healed and cuts that are still open, see [`Mask::of_scars`].
    pub sculpted: [Option<Mask>; 2],
    /// What shows in cuts, and where those are.
    pub inside: Inside,
    /// The clay under all of that.
    pub shades: Shades,
    /// Thick fur over all of that, which only a texture needs to know about.
    pub under: Undercoat,
}

impl Coats {
    /// Balls around everything on a plate or on the skin that may look different, see
    /// [`Mask::spots`]. `None` if that can be anywhere.
    pub(crate) fn spots(&self, plate: Option<&str>) -> Option<Vec<(Vec3, f32)>> {
        let mut painted = self.painted.iter();
        if painted.any(|layer| !layer.finish.places.is_nowhere()) {
            return None;
        }
        let painted = self.painted.iter().map(|layer| &layer.paint);
        let cuts = self.inside.cuts.iter().flat_map(Cuts::masks);
        let all = painted.chain(self.sculpted.iter().flatten()).chain(cuts);
        let all = all.flat_map(|mask| {
            let (middles, reach) = mask.spots(plate);
            middles.into_iter().map(move |middle| (middle, reach))
        });
        Some(all.collect())
    }

    /// Whether nothing looks any different with them.
    pub fn is_blank(&self) -> bool {
        let is_there = |layer: &Layer| !layer.finish.places.is_nowhere() || !layer.paint.is_blank();
        let has_paint = self.painted.iter().any(is_there);
        let has_scars = self.sculpted.iter().any(Option::is_some);
        !has_paint && !has_scars && self.inside.cuts.is_none()
    }
}

/// What is known about a brick, and where a point is in it.
#[derive(Clone, Copy)]
pub(crate) struct Near<'a> {
    /// The sizes of folds and edges that looks ask for.
    pub sizes: &'a [u8],
    pub corners: Option<&'a [Corner; 8]>,
    pub seams: &'a Seams,
    /// From 0 to 1 along each axis.
    pub part: Vec3,
}

/// What can come close enough to a brick to make a seam in it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Seams {
    plates: Vec<usize>,
    skin: bool,
}

impl Near<'_> {
    fn relief(&self, size: u8) -> [f32; 2] {
        let which = self.sizes.iter().position(|known| *known == size);
        which.map_or([0.0; 2], |which| self.mixed(|corner| corner.relief[which]))
    }

    /// Something that is known at the corners.
    fn mixed(&self, known: impl Fn(&Corner) -> [f32; 2]) -> [f32; 2] {
        self.corners.map_or([0.0; 2], |corners| {
            mixed(corners.each_ref().map(known), self.part)
        })
    }
}

/// What is between the corners of a cube.
fn mixed(corners: [[f32; 2]; 8], part: Vec3) -> [f32; 2] {
    let mut sum = [0.0; 2];
    for (i, corner) in corners.iter().enumerate() {
        let side = |axis: usize| {
            if i >> axis & 1 == 1 {
                part[axis]
            } else {
                1.0 - part[axis]
            }
        };
        let share = side(0) * side(1) * side(2);
        for (sum, value) in sum.iter_mut().zip(corner) {
            *sum += share * value;
        }
    }
    sum
}

/// How large a creature is for its looks, whose patterns must not grow with every bit of clay.
pub fn size_of(field: &Field) -> f32 {
    let clay = field.coat().map_or(0.0, |coat| coat.clay().high());
    field.bounding_sphere().1 - clay
}

/// What a creature is made of below its surface.
#[derive(Clone, Debug, Default)]
pub struct Inside {
    /// Where each layer is and what it looks like, from the surface down. The last one that goes
    /// by its thickness has no end. A bone or muscle shows below all that is over it here.
    pub layers: Vec<(Within, Finish)>,
    pub cuts: Option<Cuts>,
}

/// One material on the creature.
#[derive(Clone, Debug)]
pub struct Layer {
    pub paint: Mask,
    /// Where it was wiped off, see [`Mask::of_wiped`]. That only matters if it goes places by
    /// itself.
    pub wiped: Option<Mask>,
    pub finish: Finish,
    /// How much of it shows, from 0 to 1.
    pub strength: f32,
    /// How its color mixes with what is below.
    pub blend: PaintBlend,
    /// Whether it only shows where the one below it is.
    pub clings: bool,
}

/// The same on a creature in some pose.
struct PosedLayer<'a> {
    paint: PosedMask<'a>,
    wiped: Option<PosedMask<'a>>,
    finish: Finish,
    strength: f32,
    blend: PaintBlend,
    clings: bool,
}

/// How much light gets to a point and how thick the flesh is there, then how much red, green and
/// blue light gets through from behind and how dense it is close below.
type Light = [f32; 6];

/// What is looked at.
pub(crate) struct Ground<'a> {
    field: &'a Field,
    relief: ScarRelief,
    /// The same with shut mouths, if there are any.
    shut: Option<(&'a Field, ScarRelief)>,
    coats: Vec<PosedLayer<'a>>,
    /// Sculpted scars that healed, and open cuts.
    sculpted: [Option<PosedMask<'a>>; 2],
    inside: &'a [(Within, Finish)],
    cuts: Option<PosedCuts<'a>>,
    size: f32,
    /// Every muscle, and how far around which point it still shows.
    muscles: Vec<(Vec3, f32, &'a TaperedCapsule)>,
    /// The lowest and the highest that scales and looks stand out of the skin.
    heights: [f32; 2],
    /// A color for the limb of every joint.
    limbs: Vec<[u8; 3]>,
}

/// What materials change at a point.
#[derive(Clone, Copy)]
struct Coated {
    color: Vec3,
    rough: f32,
    metal: f32,
    /// How much of the pores is left.
    pores: f32,
    /// How much of what was there before still shows.
    keep: f32,
    /// About what color that has, as far as it is not in `color` yet.
    under: Vec3,
    /// The same for how rough it is.
    under_rough: f32,
    /// How far it stands out of the surface.
    raised: f32,
    /// From letting no light in at -1 to all of it at 1.
    light: f32,
}

impl Coated {
    /// Where nothing is known yet about what looks go on.
    const NOTHING: Self = Self {
        color: Vec3::ZERO,
        rough: 0.0,
        metal: 0.0,
        pores: 1.0,
        keep: 1.0,
        under: Vec3::ZERO,
        under_rough: 0.0,
        raised: 0.0,
        light: 0.0,
    };

    fn stain(self) -> Stain {
        (self.color, self.keep, self.rough, self.metal)
    }
}

/// A piece of the creature that is painted.
struct Patch<'a> {
    kind: Kind,
    shape: &'a Shape,
    /// Which plate it is.
    plate: Option<usize>,
    eye: Option<&'a PosedEye>,
    tangents: Tangents<'a>,
    /// The skin with its mouths shut, if they were opened for this.
    shut: Option<Tangents<'a>>,
    /// For every point, see [`Ground::light`].
    light: Vec<Light>,
}

/// A point of the mesh somewhere in a quad.
struct Spot {
    p: Vec3,
    normal: Vec3,
    /// The way right in the texture, and whether up is turned over.
    tangent: Vec3,
    hand: f32,
    light: Light,
    quad: usize,
    /// Which half of it.
    half: usize,
    /// How large a pixel is in the texture, and on the creature.
    step: f32,
    pixel: f32,
    /// The point of the real surface next to it and which way is out there, if that is known.
    real: Option<(Vec3, Vec3)>,
}

/// A piece as it is with its mouths open, which is how it gets its textures.
fn opened(piece: &Piece) -> Piece {
    let mut piece = piece.clone();
    for shape in &mut piece.versions {
        if !shape.open.is_empty() {
            shape.mesh.points = std::mem::take(&mut shape.open);
            shape.normals = std::mem::take(&mut shape.open_normals);
        }
    }
    piece
}

impl<'a> Patch<'a> {
    fn new(ground: &Ground<'a>, piece: &'a Piece, shut: &'a Shape) -> Self {
        let (kind, name, shape) = (piece.kind, &piece.name, &piece.versions[0]);
        let points = &shape.mesh.points;
        // Light changes slowly, so that at the points of the next lighter version is enough.
        let lighter = piece.versions.get(1).map(|shape| &shape.mesh);
        let lighter = lighter.filter(|mesh| shape.mesh.quads.len() == 4 * mesh.quads.len());
        let known = lighter.map_or(points.len(), |mesh| mesh.points.len());
        let all = points[..known].par_iter().zip(&shape.normals);
        let light = all.map(|(p, out)| ground.light(*p, *out, kind == Kind::Skin));
        let mut light: Vec<Light> = light.collect();
        light.resize(points.len(), Light::default());
        for (i, quad) in lighter.iter().flat_map(|mesh| &mesh.quads).enumerate() {
            // Its four parts all have a corner of it first and the middle of it third.
            let around = quad.map(|i| light[i as usize]);
            let mean = |of: &[usize]| {
                let sum = |which: usize| of.iter().map(|k| around[*k][which]).sum::<f32>();
                std::array::from_fn(|which| sum(which) / of.len() as f32)
            };
            for k in 0..4 {
                let side = shape.mesh.quads[4 * i + k][1] as usize;
                light[side] = mean(&[k, (k + 1) % 4]);
            }
            light[shape.mesh.quads[4 * i][2] as usize] = mean(&[0, 1, 2, 3]);
        }
        let mut plates = ground.field.plates().iter();
        let mut eyes = ground.field.eyes().iter();
        Self {
            kind,
            plate: plates
                .position(|plate| *plate.name == *name)
                .filter(|_| kind == Kind::Plate),
            eye: eyes.find(|eye| *eye.name == *name),
            light,
            tangents: Tangents::new(shape),
            shut: (!shut.open.is_empty()).then(|| Tangents::new(shut)),
            shape,
        }
    }

    /// What is at a place in the texture, which is in this half of a quad or next to it.
    fn spot(&self, quad: usize, half: usize, uv: Vec2, pixel: f32) -> Spot {
        self.spot_on(&self.tangents, quad, half, uv, pixel)
    }

    /// The same on the skin with its mouths shut, if it is another one.
    fn shut_spot(&self, spot: &Spot, uv: Vec2) -> Option<Spot> {
        let shut = self.shut.as_ref()?;
        Some(self.spot_on(shut, spot.quad, spot.half, uv, spot.step))
    }

    fn spot_on(&self, tangents: &Tangents, quad: usize, half: usize, uv: Vec2, pixel: f32) -> Spot {
        let shape = tangents.shape;
        let corners = [[0, 1, 2], [0, 2, 3]][half];
        let [a, b, c] = corners.map(|k| shape.uvs[quad][k]);
        let whole = (b - a).perp_dot(c - a);
        let whole = if whole.abs() < 1e-14 { 1e-14 } else { whole };
        let parts = [
            (b - uv).perp_dot(c - uv),
            (c - uv).perp_dot(a - uv),
            (a - uv).perp_dot(b - uv),
        ];
        let parts = parts.map(|part| (part / whole).clamp(0.0, 1.0));
        let sum: f32 = parts.iter().sum();
        let parts = parts.map(|part| part / sum.max(1e-6));
        let points = corners.map(|k| shape.mesh.quads[quad][k] as usize);
        let mix = |values: [Vec3; 3]| -> Vec3 {
            values.iter().zip(parts).map(|(v, part)| *v * part).sum()
        };
        let places = points.map(|i| shape.mesh.points[i]);
        let area = (places[1] - places[0])
            .cross(places[2] - places[0])
            .length();
        let light = |which: usize| -> f32 {
            let all = points.iter().zip(parts);
            all.map(|(i, part)| self.light[*i][which] * part).sum()
        };
        let tangents = corners.map(|k| tangents.corners[quad][k]);
        Spot {
            p: mix(places),
            normal: mix(corners.map(|k| shape.normal(quad, k))),
            tangent: mix(tangents.map(|(way, _)| way)),
            hand: tangents[0].1,
            light: std::array::from_fn(light),
            quad,
            half,
            step: pixel,
            pixel: pixel * (area / whole.abs()).sqrt(),
            real: None,
        }
    }
}

/// The ways right and up in the texture for every corner, worked out in the same way as in
/// all other tools (MikkTSpace), or light would show the seams.
pub(crate) struct Tangents<'a> {
    shape: &'a Shape,
    pub(crate) corners: Vec<[(Vec3, f32); 4]>,
}

impl<'a> Tangents<'a> {
    pub(crate) fn new(shape: &'a Shape) -> Self {
        let mut tangents = Self {
            shape,
            corners: vec![[(Vec3::X, 1.0); 4]; shape.mesh.quads.len()],
        };
        // It only fails if there is nothing.
        let _ = generate_tangents(&mut tangents);
        tangents
    }
}

impl<'a> Tangents<'a> {}

impl Geometry for Tangents<'_> {
    fn num_faces(&self) -> usize {
        self.shape.mesh.quads.len()
    }

    fn num_vertices_of_face(&self, _: usize) -> usize {
        4
    }

    fn position(&self, face: usize, corner: usize) -> [f32; 3] {
        let i = self.shape.mesh.quads[face][corner] as usize;
        // In centimeters, as in the file.
        (self.shape.mesh.points[i] * 100.0).to_array()
    }

    fn normal(&self, face: usize, corner: usize) -> [f32; 3] {
        self.shape.normal(face, corner).to_array()
    }

    fn tex_coord(&self, face: usize, corner: usize) -> [f32; 2] {
        self.shape.uvs[face][corner].to_array()
    }

    fn set_tangent(&mut self, found: Option<TangentSpace>, face: usize, corner: usize) {
        if let Some(found) = found {
            let [x, y, z, hand] = found.tangent_encoded();
            self.corners[face][corner] = (Vec3::new(x, y, z), hand);
        }
    }
}

const NOBODY: (u32, u32) = (u32::MAX, 0);

/// Which piece and which half of a quad every pixel shows. Those next to an edge show it too,
/// unless something else is there.
fn who(pieces: &[Patch], side: usize) -> Vec<(u32, u32)> {
    let mut who = vec![NOBODY; side * side];
    for margin in [0.0, 0.75] {
        for (which, piece) in pieces.iter().enumerate() {
            for (quad, corners) in piece.shape.uvs.iter().enumerate() {
                for half in 0..2 {
                    let [a, b, c] = [[0, 1, 2], [0, 2, 3]][half].map(|k| corners[k] * side as f32);
                    cells([a, b, c, c], margin, |x, y| {
                        if x < 0 || y < 0 || x >= side as i32 || y >= side as i32 {
                            return;
                        }
                        // The first row is at the top.
                        let at = (side - 1 - y as usize) * side + x as usize;
                        if who[at] == NOBODY {
                            who[at] = (which as u32, (2 * quad + half) as u32);
                        }
                    });
                }
            }
        }
    }
    who
}

/// Which pixels show what.
struct Sheet<'a> {
    who: &'a [(u32, u32)],
    pieces: &'a [Patch<'a>],
    side: usize,
}

impl Sheet<'_> {
    fn spot(&self, at: usize) -> Option<(&Patch<'_>, Spot, Vec2)> {
        let (which, half) = self.who[at];
        let piece = self.pieces.get(which as usize)?;
        let side = self.side;
        let (x, y) = (at % side, side - 1 - at / side);
        let uv = (Vec2::new(x as f32, y as f32) + 0.5) / side as f32;
        let half = half as usize;
        let spot = piece.spot(half / 2, half % 2, uv, 1.0 / side as f32);
        Some((piece, spot, uv))
    }

    /// The points of the real surface that some rows show. Measuring is slow, and next to a
    /// pixel that is done, once is mostly enough.
    fn places(&self, rows: Range<usize>, ground: &Ground) -> Vec<Option<Vec3>> {
        let mut places = Vec::with_capacity(rows.len() * self.side);
        for row in rows {
            let mut slide = Slide::default();
            for at in row * self.side..(row + 1) * self.side {
                places.push(self.spot(at).and_then(|(piece, spot, _)| {
                    if at % self.side > 0 && self.who[at].0 != self.who[at - 1].0 {
                        slide = Slide::default();
                    }
                    slide.settle(&spot, |p| ground.surface(piece, p))
                }));
            }
        }
        places
    }
}

/// How far the real surface is from the mesh along a row of pixels.
struct Slide {
    away: f32,
    /// How much the distance changes per unit travelled.
    slope: f32,
}

impl Default for Slide {
    fn default() -> Self {
        Self {
            away: 0.0,
            slope: 1.0,
        }
    }
}

impl Slide {
    /// The point of the real surface next to one of the mesh, if there is one.
    fn settle(&mut self, spot: &Spot, distance: impl Fn(Vec3) -> f32) -> Option<Vec3> {
        let out = spot.normal.normalize_or(Vec3::Y);
        let most = 40.0 * spot.pixel;
        let mut away = self.away.clamp(-most, most);
        let mut last: Option<(f32, f32)> = None;
        for _ in 0..4 {
            let off = distance(spot.p + out * away);
            if let Some((before, then)) = last
                && (away - before).abs() > 1e-7
            {
                self.slope = ((off - then) / (away - before)).clamp(0.4, 1.6);
            }
            last = Some((away, off));
            away = (away - off / self.slope).clamp(-most, most);
            // What is left is a small part of this.
            if off.abs() < 0.04 * spot.pixel {
                self.away = away;
                return Some(spot.p + out * away);
            }
        }
        *self = Self::default();
        None
    }
}

/// Which way is out at a pixel, from the places that those around it show. `None` if they do
/// not belong together.
fn outward(
    spot: &Spot,
    here: Vec3,
    across: [Option<Vec3>; 2],
    along: [Option<Vec3>; 2],
) -> Option<Vec3> {
    let way = |[a, b]: [Option<Vec3>; 2]| {
        let (a, b) = (a?, b?);
        let most = 3.0 * spot.pixel;
        let is_near = a.distance(here) < most && b.distance(here) < most;
        // Where the texture is squeezed, they are too close together to tell.
        (is_near && a.distance(b) > spot.pixel).then_some(b - a)
    };
    let normal = way(across)?.cross(way(along)?);
    if normal.length() < 0.5 * spot.pixel * spot.pixel {
        return None;
    }
    let normal = normal.normalize();
    let facing = normal.dot(spot.normal.normalize_or(Vec3::Y));
    // The islands of a mirrored half may be turned over.
    (facing.abs() > 0.2).then_some(normal * facing.signum())
}

/// Works out every pixel that shows something, and spreads that a little over the edges.
/// With some `ground`, spots know the real surface.
fn paint<T: Copy + Send>(
    sheet: &Sheet,
    ground: Option<&Ground>,
    empty: T,
    look: impl Fn(&Patch, &Spot, Vec2) -> T + Sync,
) -> Vec<T> {
    let side = sheet.side;
    let mut looks: Vec<Option<T>> = vec![None; side * side];
    let bands = looks.par_chunks_mut(BAND * side).enumerate();
    bands.for_each(|(band, looks)| {
        let first = band * BAND;
        let rows = first.saturating_sub(1)..(first + BAND + 1).min(side);
        let start = rows.start * side;
        let places = ground.map(|ground| sheet.places(rows, ground));
        for (i, to) in looks.iter_mut().enumerate() {
            let at = first * side + i;
            let Some((piece, mut spot, uv)) = sheet.spot(at) else {
                continue;
            };
            if let Some(places) = &places {
                let own = sheet.who[at].0;
                let place = |at: Option<usize>| {
                    let at = at.filter(|at| sheet.who.get(*at).is_some_and(|who| who.0 == own))?;
                    places[at - start]
                };
                let x = at % side;
                let across = [
                    place((x > 0).then(|| at - 1)),
                    place((x + 1 < side).then_some(at + 1)),
                ];
                let along = [place(at.checked_sub(side)), place(Some(at + side))];
                spot.real = place(Some(at)).and_then(|here| {
                    let normal = outward(&spot, here, across, along)?;
                    Some((here, normal))
                });
            }
            *to = Some(look(piece, &spot, uv));
        }
    });
    let mut edge: Vec<usize> = (0..looks.len()).filter(|i| looks[*i].is_some()).collect();
    for _ in 0..(BLEED * side as f32).ceil() as usize {
        let mut next = Vec::new();
        for i in edge {
            let look = looks[i];
            let (x, y) = (i % side, i / side);
            let near = [
                (x > 0).then(|| i - 1),
                (x + 1 < side).then_some(i + 1),
                (y > 0).then(|| i.wrapping_sub(side)),
                (y + 1 < side).then_some(i + side),
            ];
            for i in near.into_iter().flatten() {
                if looks[i].is_none() {
                    looks[i] = look;
                    next.push(i);
                }
            }
        }
        edge = next;
    }
    looks
        .into_iter()
        .map(|look| look.unwrap_or(empty))
        .collect()
}

/// How rough a plate is, or a solid limb, for how much it shines.
fn dullness(plate: &PosedPlate) -> f32 {
    let dull = if plate.is_limb { 0.65 } else { 0.5 };
    dull + (0.15 - dull) * plate.shine
}

/// What is between the pieces.
fn empty(piece: &Patch, clay: &Shades) -> Look {
    Look {
        color: shades(match piece.kind {
            Kind::Skin => clay.of_kind(Stuff::Flesh),
            Kind::Plate => clay.of_kind(Stuff::Plate),
            Kind::Eye => piece.eye.map_or(PUPIL, |eye| eye.colors(clay).0[1]),
            Kind::Tooth => clay.of_kind(Stuff::Tooth),
            // Whoever makes it brings its pictures.
            Kind::Hair => clay.of_kind(Stuff::HairTip),
        }),
        normal: [128, 128, 255],
        surface: [255, 128, 0],
        // Neither thin nor thick, since it runs into the edges where a texture is drawn small.
        thickness: 128,
        subsurface: bits(glow(0.0, 0.0)),
        ..Look::default()
    }
}

/// How far a point is from skin with all that is on it.
fn skin_at(field: &Field, relief: &ScarRelief, p: Vec3) -> f32 {
    let worn = field.worn(p).map_or(0.0, |worn| worn.height);
    field.whole_skin(p) - relief.relief(p) - worn
}

impl<'a> Ground<'a> {
    pub(crate) fn new(
        field: &'a Field,
        strands: &[Strand],
        coats: &'a Coats,
        limbs: Vec<[u8; 3]>,
    ) -> Self {
        let on = |mask: &Mask| mask.on(field);
        let painted = coats.painted.iter().map(|layer| PosedLayer {
            paint: on(&layer.paint),
            wiped: layer.wiped.as_ref().map(on),
            finish: layer.finish,
            strength: layer.strength,
            blend: layer.blend,
            clings: layer.clings,
        });
        let muscles = field.parts().iter().filter(|part| part.is_muscle);
        let muscles = muscles.map(|part| {
            let (center, radius) = part.posed.bounding_sphere();
            let [a, b] = part.posed.radii();
            (center, radius + 0.5 * a.max(b), &part.posed)
        });
        Self {
            field,
            coats: painted.collect(),
            sculpted: coats.sculpted.each_ref().map(|mask| mask.as_ref().map(on)),
            inside: &coats.inside.layers,
            cuts: coats.inside.cuts.as_ref().map(|cuts| cuts.on(field)),
            relief: ScarRelief::new(strands),
            shut: None,
            size: size_of(field),
            muscles: muscles.collect(),
            heights: heights(field, coats),
            limbs,
        }
    }

    /// How far a point is from the skin.
    pub(crate) fn skin_distance(&self, p: Vec3) -> f32 {
        skin_at(self.field, &self.relief, p)
    }

    pub(crate) fn plate_distance(&self, plate: usize, p: Vec3) -> f32 {
        self.field.plate_distance(plate, p) - self.relief.plate_relief(p)
    }

    /// What all looks and sculpted scars come to at a point of the skin, where `out` is the way
    /// out.
    pub(crate) fn skin_tint(&self, p: Vec3, out: Vec3, near: Near) -> Stain {
        let flesh = self.field.shades().of_kind(Stuff::Flesh);
        let asks_under = self.coats.iter().any(|coat| {
            let places = &coat.finish.places;
            places.muscle > 0 || places.bone > 0
        });
        let (muscle, bone, _) = if asks_under {
            self.under(p)
        } else {
            (0.0, 0.0, 0.0)
        };
        let [thin, below] = near.mixed(|corner| corner.depth);
        let site = Site {
            bone: bone.max(below),
            thin,
            muscle,
            ..Site::default()
        };
        let look = self.coated(
            p,
            out,
            (None, Some(near.seams)),
            site,
            |size| near.relief(size),
            Coated {
                under: self
                    .field
                    .worn(p)
                    .map_or(flesh, |worn| flesh.lerp(worn.color, worn.cover)),
                under_rough: 0.52,
                ..Coated::NOTHING
            },
        );
        let paint = |mask: &Option<PosedMask>| mask.as_ref().map_or(0.0, |mask| mask.at(p, None));
        let [healed, cut] = self.sculpted.each_ref().map(paint);
        let scar = 1.0 - 0.01 * f32::from(Finish::SCAR.shine);
        let over = |look: Coated, color: Vec3, rough: f32, there: f32| Coated {
            color: look.color.lerp(color, there),
            rough: look.rough + (rough - look.rough) * there,
            metal: look.metal * (1.0 - there),
            keep: look.keep * (1.0 - there),
            ..look
        };
        let look = over(look, Finish::SCAR.light(), scar, healed);
        over(look, WOUND * (1.0 - 0.4 * cut), 0.2, cut).stain()
    }

    /// The same for a plate.
    pub(crate) fn plate_tint(&self, plate: usize, p: Vec3, out: Vec3, near: Near) -> Stain {
        let hard = |size| near.relief(size);
        let site = Site::default();
        let limb = &self.field.plates()[plate];
        let bare = Coated {
            under: limb.light_at(p, self.field.shades()),
            under_rough: dullness(limb),
            ..Coated::NOTHING
        };
        let seams = Some(near.seams);
        self.coated(p, out, (Some(plate), seams), site, hard, bare)
            .stain()
    }

    /// The sizes of folds and edges that looks ask for.
    pub(crate) fn relief_sizes(&self) -> Vec<u8> {
        let asks = |coat: &&PosedLayer| {
            let places = &coat.finish.places;
            places.folds > 0 || places.edges > 0
        };
        let sizes = self.coats.iter().filter(asks);
        let mut sizes: Vec<u8> = sizes.map(|coat| coat.finish.spread.size).collect();
        sizes.sort_unstable();
        sizes.dedup();
        sizes
    }

    /// Whether any look asks how thin the skin is, and whether any asks how close bone is.
    pub(crate) fn asks_depth(&self) -> [bool; 2] {
        let asks =
            |place: fn(&Places) -> u8| self.coats.iter().any(|coat| place(&coat.finish.places) > 0);
        [asks(|places| places.thin), asks(|places| places.bone)]
    }

    /// How thin the flesh is at a point of the skin, and how much bone is close below, both from
    /// 0 to 1, or 0 if nothing `asks` for it.
    pub(crate) fn depth(&self, p: Vec3, out: Vec3, asks: [bool; 2]) -> [f32; 2] {
        let thin = if asks[0] {
            1.0 - smoothstep(0.1, 0.6, self.thickness(p, out))
        } else {
            0.0
        };
        let bone = if asks[1] {
            self.below(p, out).dense
        } else {
            0.0
        };
        [thin, bone]
    }

    /// What can make a seam within `radius` of a point, on the skin or on this `plate`.
    pub(crate) fn seams_near(&self, p: Vec3, radius: f32, plate: Option<usize>) -> Seams {
        let asks = self.coats.iter().map(|coat| &coat.finish);
        let asks = asks.filter(|finish| finish.places.seams > 0);
        let widest = asks.map(|finish| Spread::scale(finish.spread.size));
        let Some(widest) = widest.reduce(f32::max) else {
            return Seams::default();
        };
        // Distances are not exact everywhere.
        let far = 1.6 * (radius + SEAM * widest * self.size);
        let is_near = |i: &usize| {
            let other = &self.field.plates()[*i];
            Some(*i) != plate
                && (plate.is_some() || other.peel > 0.0)
                && p.distance(other.center) < other.radius + other.thickness + far
                && self.field.plate_distance(*i, p).abs() < far
        };
        Seams {
            plates: (0..self.field.plates().len()).filter(is_near).collect(),
            skin: plate.is_some() && self.field.whole_skin(p).abs() < far,
        }
    }

    /// [`relief_at`](Self::relief_at) for each of these sizes, close to a point near the surface.
    pub(crate) fn reliefs(
        &self,
        p: Vec3,
        out: Vec3,
        sizes: &[u8],
        distance: impl Fn(Vec3) -> f32,
    ) -> Relief {
        // The smallest folds are not much larger than how far off the surface `p` may be.
        let p = p - out * distance(p);
        let off = distance(p);
        let level = |p: Vec3| distance(p) - off;
        let at = |size: &u8| self.relief_at(p, out, Spread::scale(*size), level);
        sizes.iter().map(at).collect()
    }

    /// How much muscle and how much of a covered plate is close below a point of the skin, and how
    /// raw a plate that came through made it.
    fn under(&self, p: Vec3) -> (f32, f32, f32) {
        let muscles = self.muscles.iter();
        let muscles = muscles.filter(|(center, reach, _)| p.distance(*center) < *reach);
        let muscle = muscles.map(|(.., posed)| {
            let [a, b] = posed.radii();
            let near = posed.distance(p).value / a.max(b);
            1.0 - smoothstep(0.0, 0.5, near)
        });
        let muscle = muscle.fold(0.0, f32::max);
        let (mut bone, mut raw): (f32, f32) = (0.0, 0.0);
        for plate in self.field.plates() {
            if p.distance(plate.center) > plate.radius + 4.0 * plate.thickness {
                continue;
            }
            let near = plate.distance(p) / plate.thickness;
            if plate.peel > 0.0 {
                raw = raw.max(plate.torn * (1.0 - smoothstep(0.3, 2.6, near)));
            } else {
                bone = bone.max(1.0 - smoothstep(0.4, 3.0, near));
            }
        }
        (muscle, bone, raw)
    }

    /// How far a point is from the surface that a piece stands for.
    fn surface(&self, piece: &Patch, p: Vec3) -> f32 {
        match piece.plate {
            Some(plate) => self.plate_distance(plate, p),
            None => self.skin_distance(p),
        }
    }

    /// Which way is out where skin lies against skin. The mesh goes straight over such a cleft, and
    /// it opens when the creature moves, so the walls down there must not show on it.
    fn opened_up(&self, field: &Field, spot: &Spot, p: Vec3, normal: Vec3) -> Vec3 {
        let out = spot.normal.normalize_or(Vec3::Y);
        let steep = 1.0 - smoothstep(0.8, 0.98, normal.dot(out));
        if steep <= 0.0 {
            return normal;
        }
        let far = CLEFT * self.size;
        // Without what is sculpted, or wrinkles would be taken for clefts.
        let skin = |p| field.bare_skin(p);
        let start = skin(p);
        let away = uphill(p, (0.75 * spot.pixel).max(5e-5), skin).normalize_or(out);
        let room = (skin(p + away * far) - start) / far;
        normal
            .lerp(out, steep * (1.0 - smoothstep(0.4, 0.95, room)))
            .normalize_or(out)
    }

    /// Which way is out on the shut mouth, as the mesh sees it, and how much that counts. The
    /// open jaw folds the cheeks, and that must not show on a shut one. Only what is on the lips
    /// and between them has to be looked at while they are open.
    fn shut_normal(&self, piece: &Patch, spot: &Spot, uv: Vec2) -> Option<(Vec3, f32)> {
        let (field, relief) = self.shut.as_ref()?;
        let heads = self.field.heads().iter().filter(|head| {
            let (middle, reach) = head.bounding_sphere();
            spot.p.distance(middle) < reach
        });
        let part = heads.map(|head| {
            let away = head.from_mouth(spot.p) * head.posed.length / head.lip().max(1e-6);
            smoothstep(ON_LIPS[0], ON_LIPS[1], away)
        });
        let part = part.reduce(f32::min).filter(|part| *part > 0.0)?;
        let spot = piece.shut_spot(spot, uv)?;
        let (p, normal) = settled(&spot, |p| skin_at(field, relief, p));
        let normal = self.opened_up(field, &spot, p, normal);
        Some((seen(&spot, normal), part))
    }

    /// How much light gets into the small folds at a point, which are too small for the
    /// [light](Self::light) at the points of the mesh.
    fn creased(&self, p: Vec3, out: Vec3, pixel: f32, distance: impl Fn(Vec3) -> f32) -> f32 {
        let folds = CREASES.map(|far| {
            let far = (far * self.size).max(2.0 * pixel);
            1.0 - distance(p + out * far) / far
        });
        1.0 - 0.6 * smoothstep(0.06, 0.9, folds[0].max(folds[1]))
    }

    fn light(&self, p: Vec3, out: Vec3, is_skin: bool) -> Light {
        const RAYS: usize = 16;
        const STEPS: usize = 7;
        let side = out.any_orthonormal_vector();
        let front = out.cross(side);
        let far = SHADE * self.size;
        let open = (0..RAYS).map(|i| {
            // Spread evenly, and more of them straight out, where more light comes from.
            let part = (i as f32 + 0.5) / RAYS as f32;
            let (sin, cos) = (i as f32 * 2.399_963).sin_cos();
            let aside = part.sqrt();
            let way = out * (1.0 - part).sqrt() + (side * cos + front * sin) * aside;
            let mut free: f32 = 1.0;
            let mut t = 0.02 * far;
            for _ in 0..STEPS {
                let away = self.field.distance(p + way * t).value;
                free = free.min(0.5 + 3.0 * away / t);
                t += away.max(0.08 * far);
                if free <= 0.0 || t > far {
                    break;
                }
            }
            free.clamp(0.0, 1.0)
        });
        let open = open.sum::<f32>() / RAYS as f32;
        if !is_skin {
            return [open, 1.0, 0.0, 0.0, 0.0, 0.0];
        }
        let below = self.below(p, out);
        let [red, green, blue] = below.color.to_array();
        [open, self.thickness(p, out), red, green, blue, below.dense]
    }

    /// How thick the flesh is under a point of the skin, up to 1 where no light gets through.
    fn thickness(&self, p: Vec3, out: Vec3) -> f32 {
        let deep = OPAQUE * self.size;
        let mut t = 0.03 * deep;
        while t < deep {
            let inside = -self.field.whole_skin(p - out * t);
            if inside < 0.0 {
                break;
            }
            t += inside.max(0.03 * deep);
        }
        (t / deep).min(1.0)
    }

    /// What light meets under a point of the skin.
    fn below(&self, p: Vec3, out: Vec3) -> Through {
        let layers = Layers {
            field: self.field,
            muscles: &self.muscles,
            size: self.size,
        };
        layers.below(p, out)
    }

    fn look(&self, piece: &Patch, spot: &Spot, uv: Vec2) -> Look {
        match (piece.kind, piece.eye, piece.plate) {
            (Kind::Skin, ..) => self.skin(piece, spot, uv),
            (Kind::Plate, _, Some(plate)) => self.plate(plate, spot),
            (Kind::Eye, Some(eye), _) => {
                let (color, rough) = eyeball(eye, spot.p, self.field.shades());
                Look {
                    color: shades(color),
                    surface: [255, bits(rough), 0],
                    ..Look::default()
                }
            }
            _ => {
                let along = (uv.y * 37.0).sin() * 0.04;
                Look {
                    color: shades(self.field.ivory_at(spot.p) * (0.95 + along)),
                    surface: [bits(spot.light[0]), bits(0.3), 0],
                    ..Look::default()
                }
            }
        }
    }

    /// How dry the skin is, from 0 to 1, in patches that run into each other.
    fn patches(&self, p: Vec3) -> f32 {
        let q = p / (PATCHES * self.size);
        fbm(q.to_array(), 6, 1, perlin)
    }

    /// How much of a pixel of this size is in pores. Those too small for it blur into one.
    fn pores(&self, p: Vec3, pixel: f32) -> f32 {
        let apart = PORES * self.size;
        let clear = smoothstep(2.0, 4.0, apart / pixel);
        if clear == 0.0 {
            return PORED;
        }
        PORED + (pore((p / apart).to_array()) - PORED) * clear
    }

    /// How far down in a fold a point of the surface is, and how far out on an edge, both from 0
    /// to 1. `distance` is how far things are from the surface, and `scale` how much larger than
    /// usual the folds and edges are.
    fn relief_at(
        &self,
        p: Vec3,
        out: Vec3,
        scale: f32,
        distance: impl Fn(Vec3) -> f32,
    ) -> [f32; 2] {
        // Broad folds count as well as small ones. A whole finger is not an edge, though.
        let bends = |side: f32, sizes: [f32; 2]| {
            let bends = sizes.map(|size| {
                let far = size * scale * self.size;
                1.0 - side * distance(p + out * (side * far)) / far
            });
            bends[0].max(bends[1])
        };
        let (fold, edge) = (bends(1.0, [0.006, 0.02]), bends(-1.0, [0.003, 0.008]));
        [smoothstep(0.05, 0.3, fold), smoothstep(0.05, 0.3, edge)]
    }

    /// How close a point of the skin is to a plate that shows, or one of this `plate` to the skin
    /// or to another plate: 1 where they touch, and 0 from `scale` times the usual gap on. `near`
    /// is all that can matter, if that is known.
    fn seam_at(&self, p: Vec3, plate: Option<usize>, scale: f32, near: Option<&Seams>) -> f32 {
        let far = SEAM * scale * self.size;
        let mut gap = far;
        if plate.is_some() && near.is_none_or(|near| near.skin) {
            gap = self.field.whole_skin(p).abs();
        }
        let (all, some) = match near {
            Some(near) => (0..0, near.plates.as_slice()),
            None => (0..self.field.plates().len(), [].as_slice()),
        };
        for i in all.chain(some.iter().copied()) {
            let other = &self.field.plates()[i];
            let is_shown = plate.is_some() || other.peel > 0.0;
            let reach = other.radius + other.thickness + far;
            if Some(i) != plate && is_shown && p.distance(other.center) < reach {
                gap = gap.min(self.field.plate_distance(i, p).abs());
            }
        }
        1.0 - smoothstep(0.1 * far, far, gap)
    }

    /// The numbers from 0 to 1 that tell the blotches of a material apart.
    fn blotch(&self, p: Vec3, spread: &Spread) -> f32 {
        let q = p / (0.03 * Spread::scale(spread.blotches) * self.size);
        smoothstep(
            0.25,
            0.75,
            fbm(q.to_array(), 5, 1 + u32::from(spread.seed), perlin),
        )
    }

    /// Whether a point is in a plate or in a solid limb, or on it.
    fn is_in_bone(&self, p: Vec3) -> bool {
        let near = 0.0005 * self.size;
        let mut plates = self.field.plates().iter();
        plates.any(|plate| {
            p.distance(plate.center) < plate.radius + plate.thickness + near
                && plate.distance(p) < near
        })
    }

    fn is_in_muscle(&self, p: Vec3) -> bool {
        let mut muscles = self.muscles.iter();
        muscles.any(|(center, reach, posed)| {
            p.distance(*center) < *reach && posed.distance(p).value < 0.0
        })
    }

    /// The layers inside that go by their thickness, from the surface down.
    fn even(&self) -> impl DoubleEndedIterator<Item = (f32, Finish)> {
        self.inside
            .iter()
            .filter_map(|(within, finish)| match within {
                Within::Depth(thick) => Some((*thick, *finish)),
                _ => None,
            })
    }

    /// The look of what is inside the creature this deep below its surface.
    fn layer_at(&self, p: Vec3, depth: f32) -> Option<Finish> {
        // No layer is as thick everywhere.
        let q = p / (0.012 * self.size);
        let depth = depth * (0.85 + 0.3 * fbm(q.to_array(), 7, 1, perlin));
        let mut top = 0.0;
        let mut layers = self.inside.iter();
        let look = layers.find_map(|(within, finish)| {
            let is_here = match within {
                Within::Depth(thick) => {
                    top += thick;
                    depth < top
                }
                Within::Bones => self.is_in_bone(p),
                Within::Muscles => self.is_in_muscle(p),
            };
            is_here.then_some(*finish)
        });
        look.or_else(|| Some(self.even().next_back()?.1))
    }

    /// How deep something can wear before the last layer inside shows.
    fn worn_through(&self) -> f32 {
        let thick: f32 = self.even().map(|(thick, _)| thick).sum();
        let last = self.even().next_back().map_or(0.0, |(thick, _)| thick);
        1.3 * (thick - last)
    }

    /// What shows at a point if something was cut there: the layer that the cut is in. Also how
    /// much of it is open, from 0 to 1.
    fn opened(&self, p: Vec3, plate: Option<usize>, old: Coated) -> (Coated, f32) {
        let Some(cuts) = &self.cuts else {
            return (old, 0.0);
        };
        let deep = cuts.depth(p, plate);
        let [ragged, wet, burnt] = cuts.gash(p, plate);
        // Torn skin hangs into the cut in some places and is missing around it in others.
        let mut depth = deep;
        if ragged > 0.0 {
            let shreds = |size: f32, seed| {
                let q = p / (size * self.size);
                fbm(q.to_array(), 4, seed, perlin) - 0.5
            };
            let torn = 1.6 * shreds(0.012, 11) + 0.8 * shreds(0.003, 12);
            depth += ragged * torn * (0.8 * self.worn_through()).min(0.008 * self.size);
        }
        let singed = |look: Coated, deep: f32| {
            if burnt <= 0.0 {
                return look;
            }
            // The rim is burnt most, and it gets less further in and further out.
            let far = 0.012 * self.size;
            let patchy = 0.6 + 0.8 * self.patches(p);
            let much = (burnt * patchy * (0.45 + 0.55 * (-deep / far).exp())).min(1.0);
            let much = smoothstep(0.1, 0.8, much);
            Coated {
                color: look.color.lerp(CHAR, much),
                rough: look.rough + (0.92 - look.rough) * much,
                metal: look.metal * (1.0 - much),
                keep: look.keep * (1.0 - much),
                ..look
            }
        };
        // The rim, where the surface ends.
        let first = self.even().next().map_or(f32::INFINITY, |(thick, _)| thick);
        let rim = (0.25 * first).min(0.002 * self.size);
        if depth <= 0.2 * rim {
            return (singed(old, 0.0), 0.0);
        }
        let Some(look) = self.layer_at(p, depth) else {
            return (singed(old, deep), 0.0);
        };
        let there = smoothstep(0.2 * rim, rim, depth);
        let own = look.light() * (0.8 + 0.4 * self.patches(p));
        let part = |of: u8| 0.01 * f32::from(of);
        let look = Coated {
            color: old.color.lerp(own, there),
            rough: old.rough + (1.0 - part(look.shine) - old.rough) * there,
            metal: old.metal + (part(look.metal) - old.metal) * there,
            pores: old.pores + (part(look.pores) - old.pores) * there,
            keep: old.keep * (1.0 - there),
            ..old
        };
        // Blood fills the pits, so it is dark and even there.
        let soaked = wet * there;
        let look = Coated {
            color: look.color.lerp(look.color * BLOOD * 0.8, soaked),
            rough: look.rough + (0.06 - look.rough) * soaked,
            pores: look.pores * (1.0 - soaked),
            ..look
        };
        (singed(look, deep), there)
    }

    /// Puts all materials on what is at a point of the skin or of a plate, where `out` is the
    /// way out. `seams` is all that can make one there,
    /// if that is known, and `site` what is known about the point already.
    fn coated(
        &self,
        p: Vec3,
        out: Vec3,
        (plate, seams): (Option<usize>, Option<&Seams>),
        mut site: Site,
        relief: impl Fn(u8) -> [f32; 2],
        old: Coated,
    ) -> Coated {
        let (mut look, open) = self.opened(p, plate, old);
        site.top = smoothstep(0.1, 0.9, out.y);
        // Most materials look at folds of the same size.
        let mut known = None;
        // How much there is of the one below, however faint it is.
        let mut below = 0.0;
        for coat in &self.coats {
            let finish = &coat.finish;
            let (places, spread) = (&finish.places, &finish.spread);
            let mut there = coat.paint.at(p, plate);
            site.below = below;
            site.around = 4.0 * below * (1.0 - below);
            if !places.is_nowhere() {
                let scale = Spread::scale(spread.size);
                if places.folds > 0 || places.edges > 0 {
                    if known != Some(spread.size) {
                        [site.folds, site.edges] = relief(spread.size);
                    }
                    known = Some(spread.size);
                }
                if places.seams > 0 {
                    site.seams = self.seam_at(p, plate, scale, seams);
                }
                if places.patchy > 0 {
                    site.blotch = self.blotch(p, spread);
                }
                let wiped = coat.wiped.as_ref().map_or(0.0, |wiped| wiped.at(p, plate));
                // A cut is newer than what has settled on the skin.
                let settled = spread.contrasted(places.at(&site)) * (1.0 - wiped) * (1.0 - open);
                there = there.max(settled);
            }
            if coat.clings {
                there *= below;
            }
            below = there;
            there *= coat.strength;
            let (mut finish, mut blend) = (*finish, coat.blend);
            if finish.wears > 0 && there > 0.0 {
                let depth = there * 0.01 * f32::from(finish.wears) * self.worn_through();
                // The surface stays where it is, so what shows is what lies that far in.
                if let Some(layer) = self.layer_at(p - out * depth, depth) {
                    (finish, blend) = (layer, PaintBlend::Normal);
                    // What is worn is gone, and does not fade.
                    there = smoothstep(0.02, 0.1, there);
                }
            }
            if there > 0.0 {
                // Nothing alive has the same color all over.
                let own = finish.light() * (0.85 + 0.3 * self.patches(p));
                let below = look.color + look.under * look.keep;
                let color = if finish.keeps_color {
                    below
                } else {
                    blend.mix(below, own)
                };
                look.color = look.color.lerp(color, there);
                let shine = 1.0 - 0.01 * f32::from(finish.shine);
                if finish.keeps_shine {
                    look.rough += look.under_rough * look.keep * there;
                } else {
                    look.rough += (shine - look.rough) * there;
                    look.metal += (0.01 * f32::from(finish.metal) - look.metal) * there;
                    look.pores *= 1.0 - there * (1.0 - 0.01 * f32::from(finish.pores));
                }
                look.raised += 0.01 * f32::from(finish.raised) * RAISED * self.size * there;
                if finish.light != 0 {
                    look.light += (0.01 * f32::from(finish.light) - look.light) * there;
                }
                look.keep *= 1.0 - there;
            }
        }
        look
    }

    /// The way out of the surface where looks stand out of it. `here` is how far they do at `p`,
    /// and `raised` tells it for places next to that, from which way is out there.
    fn bumped(
        &self,
        (p, pixel): (Vec3, f32),
        normal: Vec3,
        here: f32,
        distance: impl Fn(Vec3) -> f32,
        raised: impl Fn(Vec3, Vec3) -> f32,
    ) -> Vec3 {
        if self.coats.iter().all(|coat| coat.finish.raised == 0) {
            return normal;
        }
        // Paint has no finer details than that.
        let far = pixel.max(self.size / 1500.0);
        let (a, b) = normal.any_orthonormal_pair();
        // Some looks go by which way the surface faces.
        let turns = self.coats.iter().any(|coat| coat.finish.places.top > 0);
        let slope = |along: Vec3| {
            let q = p + along * far;
            let out = match turns {
                true => uphill(q, 0.75 * far, &distance).normalize_or(normal),
                false => normal,
            };
            (raised(q, out) - here) / far
        };
        (normal - a * slope(a) - b * slope(b)).normalize_or(normal)
    }

    fn skin(&self, piece: &Patch, spot: &Spot, uv: Vec2) -> Look {
        let field = self.field;
        let (p, normal) = settled(spot, |p| self.surface(piece, p));
        let normal = self.opened_up(field, spot, p, normal);
        let worn = field.worn(p);
        let [healed, open] = self.relief.marks(p);
        let healed = smoothstep(0.05, 1.0, healed);
        let cut = smoothstep(0.25, 0.75, open);
        let paint = |mask: &Option<PosedMask>| mask.as_ref().map_or(0.0, |mask| mask.at(p, None));
        let [tissue, gash] = self.sculpted.each_ref().map(paint);
        let healed = healed.max(tissue);
        let cut = cut.max(gash);

        let (muscle, bone, raw) = self.under(p);
        let clay = field.shades();
        let [flesh, gums] = [Stuff::Flesh, Stuff::Mouth].map(|stuff| clay.of_kind(stuff));
        let mouths = field.heads().iter().map(|head| {
            let color = head
                .mouth
                .map_or(gums, |mouth| clay.worn(Stuff::Mouth, mouth.color));
            (head.in_mouth(p), color * head.mouth_light(p))
        });
        let deepest = mouths.max_by(|a, b| a.0.total_cmp(&b.0));
        let (inside, gum) = deepest.unwrap_or((0.0, gums));
        let sockets = field.eyes().iter().map(|eye| eye.in_socket(p));
        let socket = sockets.fold(0.0, f32::max);

        let [open, thick, red, green, blue, below] = spot.light;
        let out = spot.normal.normalize_or(Vec3::Y);
        let open = open * self.creased(p, out, spot.pixel, |p| self.surface(piece, p));
        // What lies under it is in masks of its own, and does not show in the window.
        let color = worn.map_or(flesh, |worn| flesh.lerp(worn.color, worn.cover));
        let rough = 0.52 - 0.08 * muscle - 0.1 * bone + 0.14 * (1.0 - open);
        // Taut skin shines, and dry folds do not.
        let rough = rough + 0.36 * (self.patches(p) - 0.5);
        let site = Site {
            bone: bone.max(below),
            thin: 1.0 - smoothstep(0.1, 0.6, thick),
            muscle,
            ..Site::default()
        };
        // Whatever the artist lets settle there lies on the raw rim around a plate.
        let old = Coated {
            color: color.lerp(clay.of_kind(Stuff::Raw), raw),
            rough: rough + (0.2 - rough) * raw,
            metal: 0.0,
            pores: 1.0 - raw,
            ..Coated::NOTHING
        };
        let folds =
            |size| self.relief_at(p, normal, Spread::scale(size), |p| self.surface(piece, p));
        let coated = self.coated(p, normal, (None, None), site, folds, old);
        let skin = |p| self.surface(piece, p);
        let raised = |q, out| {
            let folds = |size| self.relief_at(q, out, Spread::scale(size), skin);
            self.coated(q, out, (None, None), site, folds, old).raised
        };
        let bumped = self.bumped((p, spot.pixel), normal, coated.raised, skin, raised);
        let (plain, bumped) = (seen(spot, normal), seen(spot, bumped));
        let normal = self
            .shut_normal(piece, spot, uv)
            .map_or(bumped, |(shut, part)| {
                let shut = shut + bumped - plain;
                bumped.lerp(shut, part).normalize_or(bumped)
            });
        let (color, rough, left) = (coated.color, coated.rough, coated.pores);
        let metal = coated.metal * (1.0 - inside.max(socket).max(cut).max(healed));
        let color = color.lerp(HOLLOW, field.in_hollow(p));
        let color = color.lerp(gum, inside).lerp(gums, socket);
        let color = color.lerp(Finish::SCAR.light(), healed).lerp(WOUND, cut) * (1.0 - 0.4 * cut);
        let wet = inside.max(socket).max(cut);
        // Scales and the like have neither pores nor blood.
        let bare = worn.map_or(1.0, |worn| 1.0 - worn.cover);
        let rough = rough + 0.16 * bare * left * self.pores(p, spot.pixel);
        // Scars have neither pores nor oil.
        let rough = rough + (1.0 - 0.01 * f32::from(Finish::SCAR.shine) - rough) * healed;
        let limb = piece.shape.mesh.quads[spot.quad].map(|i| {
            let shares = &piece.shape.weights[i as usize];
            shares.first().map_or(0, |(joint, _)| *joint)
        });
        let [low, high] = self.heights;
        Look {
            // Blood gathers where skin folds. The shade there is for the light to make, and
            // for `surface`.
            color: shades(color.lerp(color * BLOOD, bare * (1.0 - open))),
            normal: coded(normal, spot.p),
            surface: [bits(open), bits(rough + (0.2 - rough) * wet), bits(metal)],
            limb: self.limbs[limb[0]],
            muscle: bits(muscle * (1.0 - inside)),
            bone: bits(bone),
            scar: bits(healed.max(cut)),
            thickness: bits(thick),
            translucency: shades(Vec3::new(red, green, blue).map(|v| lit(v, coated.light))),
            subsurface: bits(lit(glow(red, below), coated.light)),
            height: bits(
                (worn.map_or(0.0, |worn| worn.height) + coated.raised - low) / (high - low),
            ),
        }
    }

    fn plate(&self, plate: usize, spot: &Spot) -> Look {
        let field = self.field;
        let hard = |p: Vec3| field.plate_distance(plate, p) - self.relief.plate_relief(p);
        let (p, normal) = settled(spot, hard);
        let over = field.whole_skin(p);
        let torn = field.plates()[plate].torn;
        let edge = torn * (1.0 - smoothstep(0.0, 0.004, over));
        let stain = edge
            .max(-180.0 * self.relief.plate_relief(p))
            .clamp(0.0, 1.0);
        let out = spot.normal.normalize_or(Vec3::Y);
        let open = spot.light[0] * self.creased(p, out, spot.pixel, hard);
        let clay = field.shades();
        let limb = &field.plates()[plate];
        let (bare, rough) = (limb.light_at(p, clay), dullness(limb));
        let color = bare.lerp(clay.of_kind(Stuff::Stain), 0.85 * stain);
        let rough = rough + 0.2 * (self.patches(p) - 0.5);
        let old = Coated {
            color,
            rough: rough + (0.3 - rough) * stain,
            metal: 0.0,
            pores: 1.0,
            ..Coated::NOTHING
        };
        let folds = |size| self.relief_at(p, normal, Spread::scale(size), hard);
        let coated = self.coated(p, normal, (Some(plate), None), Site::default(), folds, old);
        let raised = |q, out| {
            let folds = |size| self.relief_at(q, out, Spread::scale(size), hard);
            self.coated(q, out, (Some(plate), None), Site::default(), folds, old)
                .raised
        };
        let normal = self.bumped((p, spot.pixel), normal, coated.raised, hard, raised);
        Look {
            color: shades(coated.color),
            normal: coded(seen(spot, normal), spot.p),
            surface: [bits(open), bits(coated.rough), bits(coated.metal)],
            ..Look::default()
        }
    }
}

/// The point of the real surface next to one of the mesh, and which way is out there.
fn settled(spot: &Spot, distance: impl Fn(Vec3) -> f32) -> (Vec3, Vec3) {
    if let Some(real) = spot.real {
        return real;
    }
    let out = spot.normal.normalize_or(Vec3::Y);
    let most = 40.0 * spot.pixel;
    let mut away = 0.0f32;
    for _ in 0..3 {
        let off = distance(spot.p + out * away);
        away = (away - 0.9 * off).clamp(-most, most);
        // Much closer than a pixel.
        if off.abs() < 0.02 * spot.pixel {
            break;
        }
    }
    let p = spot.p + out * away;
    let h = (0.75 * spot.pixel).max(5e-5);
    let slope = uphill(p, h, distance);
    let normal = slope.normalize_or(out);
    // In a narrow crease it may have ended up on the other side.
    if normal.dot(out) < 0.2 {
        return (spot.p, out);
    }
    (p, normal)
}

/// Which way a distance grows most.
fn uphill(p: Vec3, h: f32, distance: impl Fn(Vec3) -> f32) -> Vec3 {
    // Four corners of a cube say as much as six points along the axes.
    let corners = [
        Vec3::new(1.0, -1.0, -1.0),
        Vec3::new(-1.0, -1.0, 1.0),
        Vec3::new(-1.0, 1.0, -1.0),
        Vec3::ONE,
    ];
    let slope = corners.iter().map(|way| *way * distance(p + *way * h));
    slope.sum()
}

/// A way out as it is seen from the mesh, for a normal map whose green points up.
fn seen(spot: &Spot, normal: Vec3) -> Vec3 {
    let up = spot.normal.cross(spot.tangent) * spot.hand;
    let frame = glam::Mat3::from_cols(spot.tangent, up, spot.normal);
    if frame.determinant().abs() > 1e-4 {
        (frame.inverse() * normal).normalize_or(Vec3::Z)
    } else {
        Vec3::Z
    }
}

/// The same as a color, for the point `at`.
fn coded(normal: Vec3, at: Vec3) -> [u8; 3] {
    // With 256 steps, broad shiny skin would show bands. Noise of up to one step hides them.
    let mut seed = at.to_array().iter().fold(0x9e37_79b9_u32, |seed, v| {
        (seed ^ v.to_bits())
            .wrapping_mul(0x85eb_ca6b)
            .rotate_left(13)
    });
    normal.to_array().map(|v| {
        seed = (seed ^ (seed >> 15)).wrapping_mul(0x2c1b_3c6d);
        let part = (seed >> 8) as f32 / (1 << 24) as f32;
        ((0.5 + 0.5 * v).clamp(0.0, 1.0) * 255.0 + part) as u8
    })
}

/// What an eyeball looks like, as in the window: its color, and how rough it is.
fn eyeball(eye: &PosedEye, p: Vec3, clay: &Shades) -> (Vec3, f32) {
    let ([iris, white], is_clay) = eye.colors(clay);
    if is_clay {
        return (carved([iris, white], eye, p), 0.6);
    }
    (painted_eye([iris, white], eye, p), 0.08)
}

/// How far a place is from the middle of the pupil, which ends at 1.
fn from_pupil(pupil: Pupil, q: Vec3) -> f32 {
    match pupil {
        Pupil::Round => q.truncate().length() / 0.3,
        Pupil::Slit => Vec2::new(q.x / 0.11, q.y / 0.52).length(),
        Pupil::Bar => ((q.x / 0.42).powi(4) + (q.y / 0.16).powi(4)).powf(0.25),
    }
}

/// How large the iris of a carved eye is, for that of a wet one, where its edge is, and how deep
/// the pupil goes.
const CARVED_IRIS: f32 = 0.72;
const IRIS_CUT: f32 = 0.68;
const PUPIL_CUT: f32 = 0.45;

/// How deep the front of a carved eye is cut. Keep it the same as `eye_cut` in `viewport.wgsl`.
fn eye_cut(place: Vec2, pupil: Pupil) -> f32 {
    let at = place / CARVED_IRIS;
    let from_middle = at.length();
    let dish =
        0.05 * (1.0 - smoothstep(0.62, IRIS_CUT, from_middle)) * smoothstep(0.1, 0.6, from_middle);
    let mut hole = 1.0 - smoothstep(0.9, 1.05, from_pupil(pupil, at.extend(0.0)));
    if pupil == Pupil::Round {
        let hangs = Vec2::new(at.x + 0.05, (at.y - 0.18).min(0.0)).length();
        hole *= smoothstep(0.065, 0.095, hangs);
    }
    dish.max(PUPIL_CUT * hole)
}

/// The iris and the pupil are cut into a ball of clay. The mesh stays round, so what little light
/// gets into the cuts is part of the color.
fn carved([iris, white]: [Vec3; 2], eye: &PosedEye, p: Vec3) -> Vec3 {
    let q = eye.gaze.inverse() * (p - eye.center) / eye.size;
    if q.z <= 0.0 {
        return white;
    }
    let edge = IRIS_CUT * CARVED_IRIS;
    let share = 1.0 - smoothstep(0.9 * edge, edge, q.truncate().length());
    let deep = eye_cut(q.truncate(), eye.pupil);
    white.lerp(iris, share) * (1.0 - 0.9 * smoothstep(0.02, 0.5 * PUPIL_CUT, deep))
}

fn painted_eye([iris, white]: [Vec3; 2], eye: &PosedEye, p: Vec3) -> Vec3 {
    let q = eye.gaze.inverse() * (p - eye.center) / eye.size;
    let from_middle = q.truncate().length();
    if q.z < 0.0 {
        return white;
    }
    let dark = from_pupil(eye.pupil, q);
    let around = q.y.atan2(q.x);
    let fibers = 0.75 + 0.25 * (around * 37.0 + 3.0 * (around * 11.0).sin()).sin();
    let iris = iris.lerp(iris * IRIS_EDGE, smoothstep(0.25, 0.68, from_middle)) * fibers;
    let color = iris.lerp(white, smoothstep(0.66, 0.74, from_middle));
    PUPIL.lerp(color, smoothstep(0.92, 1.08, dark))
}

/// A strong color that always is the same for the same name.
fn hue(name: &str) -> [u8; 3] {
    let hash = name.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    let turn = (hash >> 24) as f32 / (1u64 << 40) as f32;
    let light = [0.55, 0.8, 1.0][(hash % 3) as usize];
    let color = [0.0, 1.0 / 3.0, 2.0 / 3.0].map(|shift: f32| {
        let away = ((turn + shift).fract() * 6.0 - 3.0).abs() - 1.0;
        light * (0.15 + 0.85 * away.clamp(0.0, 1.0))
    });
    color.map(bits)
}

/// How much light gets through where a look lets in more of it, or less below 0.
fn lit(through: f32, light: f32) -> f32 {
    through + light.abs() * (light.max(0.0).ceil() - through)
}

/// The lowest and the highest that anything on the skin gets.
fn heights(field: &Field, coats: &Coats) -> [f32; 2] {
    let mut heights = [0.0, field.hide().map_or(0.0, |hide| hide.high())];
    for layer in &coats.painted {
        let raised = 0.01 * f32::from(layer.finish.raised) * RAISED * size_of(field);
        heights[usize::from(raised > 0.0)] += raised * layer.strength;
    }
    heights[1] = heights[1].max(heights[0] + 1e-6);
    heights
}

/// How much of the light that falls on skin goes in and comes out again nearby. All flesh lets
/// some in, thin flesh lets it through, and bone stops it.
fn glow(through: f32, dense: f32) -> f32 {
    (0.6 + 0.4 * through) * (1.0 - 0.6 * dense)
}

/// 1 in the middle of a pore and 0 between them. They are about 1 apart.
fn pore(p: [f32; 3]) -> f32 {
    1.0 - smoothstep(0.1, 0.5, cellular(p, 2).0)
}

fn smoothstep(from: f32, to: f32, v: f32) -> f32 {
    let t = ((v - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn bits(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// The other way around than [`shades`].
fn linear(color: [u8; 3]) -> Vec3 {
    Vec3::from(color.map(|v| {
        let v = f32::from(v) / 255.0;
        match v <= 0.040_45 {
            true => v / 12.92,
            false => ((v + 0.055) / 1.055).powf(2.4),
        }
    }))
}

/// An amount of light as the screen takes it (sRGB).
fn shades(color: Vec3) -> [u8; 3] {
    let curve = |v: f32| {
        if v <= 0.003_130_8 {
            12.92 * v
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        }
    };
    color.to_array().map(|v| bits(curve(v.max(0.0))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blurred_pores_are_as_rough_as_sharp_ones() {
        let spots = (0..40_000).map(|i| {
            let i = i as f32;
            pore([
                0.618_034 * i % 91.0,
                0.414_214 * i % 83.0,
                0.324_718 * i % 97.0,
            ])
        });
        let mean = spots.sum::<f32>() / 40_000.0;
        assert!((mean - PORED).abs() < 0.01, "{mean}");
    }
}
