//! Turns a creature into one closed solid that a resin printer can take.
//!
//! Everything that shows is one shape here: flesh, plates, teeth, eyeballs, sculpting and
//! scars, in the pose that it is in. It is cut out of a fine grid of cubes, and its points
//! only ever move along the edges of those, so the result has no holes and never runs
//! through itself. The hollow inside and the holes that drain it are carved out of the same
//! shape before that, and not added as another mesh.

use crate::maps::{HashMap, HashSet};
use std::{
    collections::VecDeque,
    io::{self, Write},
};

use flesh_kernel::{Field, Vec3};
use rayon::prelude::*;

use crate::{
    MeshError,
    pieces::{Cell, Cuts},
    strands::{Strand, Strands},
};

/// How to print a creature. All lengths are in millimeters.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Print {
    /// How long its longest side gets.
    pub size: f32,
    /// How thick the walls are if it is hollow.
    pub wall: Option<f32>,
    /// How wide the holes are that resin drains through.
    pub drain: f32,
    /// Bones and plates that would be thinner than this get this thick.
    pub least: f32,
    /// How long a piece may get. What is longer is cut into several that peg together.
    pub most: Option<f32>,
    /// How much room there is around those pegs, on each side.
    pub gap: f32,
}

impl Default for Print {
    fn default() -> Self {
        Self {
            size: 100.0,
            wall: None,
            drain: 3.0,
            least: 0.8,
            most: None,
            gap: Self::GAP,
        }
    }
}

impl Print {
    /// How thick walls are unless the artist wants something else.
    pub const WALL: f32 = 2.0;
    /// Enough for resin that swells a little as it cures.
    pub const GAP: f32 = 0.2;
    /// The longest piece unless the artist wants something else. Most small printers take it.
    pub const MOST: f32 = 120.0;

    /// How far apart its points are. No finer than printers are, or than fits in a file that
    /// slicers can take.
    fn detail(&self) -> f32 {
        let steps = match self.most.filter(|most| *most < self.size) {
            // Pieces are fuller than whole creatures.
            Some(most) => most / 500.0,
            None => self.size / 650.0,
        };
        steps.max(0.05)
    }
}

/// A closed solid of triangles, in millimeters. It stands on the ground, with z up.
#[derive(Clone, Debug, Default)]
pub struct Solid {
    pub points: Vec<Vec3>,
    /// Counterclockwise from outside.
    pub faces: Vec<[u32; 3]>,
    /// How many holes there are for resin to drain through.
    pub drains: usize,
    /// How much resin it takes, in milliliters.
    pub volume: f32,
    /// What the artist should know.
    pub notices: Vec<String>,
}

/// Whatever a cut leaves of this size is lost, in millimeters.
const FLAKE: f32 = 2.0;
/// And a piece up to this size is easy to lose, in millimeters.
const SPLINTER: f32 = 10.0;
/// Cubes along each side of a block.
const BLOCK: i32 = 8;
/// Blocks are left out if they are further from the surface than their size times this.
const STEEP: f32 = 2.0;
/// How many steps to take along the edge of a cube to where the surface is.
const STEPS: usize = 3;
/// The hollow is measured on a grid this fine, next to the wall.
const COARSE: f32 = 0.4;
/// A hollow smaller than this is not worth a hole, in milliliters.
const WORTH: f32 = 0.6;

impl Solid {
    /// The whole creature as one, however large that is. `flesh` has to have its scars as
    /// [detail](Field::set_joint_detail).
    pub fn new(flesh: &Field, print: &Print) -> Result<Self, MeshError> {
        let print = Print {
            most: None,
            ..*print
        };
        let mut all = Self::pieces(flesh, &print)?;
        Ok(all.swap_remove(0))
    }

    /// The same in as many pieces as it takes, from the ground up. The first one has the
    /// notices for all.
    pub fn pieces(flesh: &Field, print: &Print) -> Result<Vec<Self>, MeshError> {
        Self::with_strands(flesh, &[], print)
    }

    /// The same with hair and feathers on it.
    pub fn with_strands(
        flesh: &Field,
        strands: &[Strand],
        print: &Print,
    ) -> Result<Vec<Self>, MeshError> {
        let shape = Shape {
            strands: Strands::new(strands, 0.0),
            ..Shape::new(flesh)
        };
        // First roughly, for the size and for the walls.
        let radius = flesh.bounding_sphere().1;
        let rough = Skin::new(&shape, radius / 120.0);
        let mut bounds = rough.bounds()?;
        // Hair is finer than this look.
        if let Some([low, high]) = shape.strands.bounds() {
            bounds = [bounds[0].min(low), bounds[1].max(high)];
        }
        let scale = print.size / (bounds[1] - bounds[0]).max_element();
        let least = 0.5 * print.least / scale;
        let shape = Shape {
            least,
            strands: Strands::new(strands, least),
            ..shape
        };
        let cell = print.detail() / scale;
        let mut notices = Vec::new();
        let deep = |p: Vec3| -shape.outside(p);
        let cuts = print.most.filter(|most| *most < print.size);
        let cuts = cuts.map(|most| Cuts::new(&deep, bounds, scale, most, print.gap));
        let hollow = print.wall.map(|wall| {
            Hollow::new(
                &shape,
                wall / scale,
                0.5 * print.drain / scale,
                scale,
                radius,
                cuts.as_ref(),
            )
        });
        let hollow = hollow.filter(|hollow| {
            if hollow.drains.is_empty() {
                notices.push("It has no room for a hollow at this size, so it is solid".into());
            }
            !hollow.drains.is_empty()
        });
        let drains = hollow.as_ref().map_or(0, |hollow| hollow.drains.len());
        let mut shape = Shape { hollow, ..shape };
        let mut solids = Vec::new();
        if let Some(cuts) = cuts {
            if cuts.bare > 0 {
                let faces = if cuts.bare == 1 { "cut is" } else { "cuts are" };
                notices.push(format!(
                    "{} {faces} too thin for a peg, so those pieces only have glue",
                    cuts.bare
                ));
            }
            let mut flakes = 0;
            let mut splinters = Vec::new();
            let cells = cuts.cells();
            let mut cuts = Some(cuts);
            for own in cells {
                cuts = cuts.or_else(|| shape.cuts.take().map(|(cuts, _)| cuts));
                shape.cuts = cuts.take().map(|cuts| (cuts, own));
                for skin in Skin::new(&shape, cell).shells() {
                    let Ok([low, high]) = skin.bounds() else {
                        continue;
                    };
                    if (high - low).max_element() * scale < FLAKE {
                        flakes += 1;
                        continue;
                    }
                    solids.push(skin.placed(scale)?);
                    if (high - low).max_element() * scale < SPLINTER {
                        splinters.push(solids.len().to_string());
                    }
                }
            }
            if !splinters.is_empty() {
                let which = splinters.join(", ");
                notices.push(format!(
                    "Under {SPLINTER:.0} mm and easy to lose: piece {which}. Another length may cut better"
                ));
            }
            if flakes > 0 {
                notices.push(format!(
                    "{flakes} crumbs under {FLAKE:.0} mm at the cuts are left out"
                ));
            }
        } else {
            let (skin, loose) = Skin::new(&shape, cell).whole();
            if loose > 0 {
                let parts = if loose == 1 { "part" } else { "parts" };
                notices.push(format!(
                    "{loose} {parts} touch nothing else, and will come off the printer loose"
                ));
            }
            solids.push(skin.placed(scale)?);
        }
        let Some(first) = solids.first_mut() else {
            return Err(MeshError("there is nothing".into()));
        };
        first.notices = notices;
        first.drains = drains;
        Ok(solids)
    }

    /// Writes a binary STL file, which every slicer reads and takes for millimeters.
    pub fn write_stl(&self, mut to: impl Write) -> io::Result<()> {
        let mut head = [0u8; 80];
        let text = b"FleshCarver, in millimeters";
        head[..text.len()].copy_from_slice(text);
        to.write_all(&head)?;
        to.write_all(&(self.faces.len() as u32).to_le_bytes())?;
        for face in &self.faces {
            let [a, b, c] = face.map(|i| self.points[i as usize]);
            let normal = (b - a).cross(c - a).normalize_or_zero();
            for v in [normal, a, b, c].into_iter().flat_map(|p| p.to_array()) {
                to.write_all(&v.to_le_bytes())?;
            }
            to.write_all(&[0, 0])?;
        }
        to.flush()
    }
}

/// What gets printed.
struct Shape<'a> {
    flesh: &'a Field,
    strands: Strands,
    /// Bones are at least this thick, in radius.
    least: f32,
    hollow: Option<Hollow>,
    /// Where it is cut, and which piece this is.
    cuts: Option<(Cuts, Cell)>,
}

impl<'a> Shape<'a> {
    fn new(flesh: &'a Field) -> Self {
        Self {
            flesh,
            strands: Strands::default(),
            least: 0.0,
            hollow: None,
            cuts: None,
        }
    }

    /// How far a point is from the outside, below zero if it is in there.
    fn outside(&self, p: Vec3) -> f32 {
        let away = self.flesh.distance(p).value;
        let away = self.strands.distance(p, away);
        if self.least == 0.0 {
            return away;
        }
        let bones = self.flesh.parts().iter().filter(|part| !part.is_muscle);
        let away = bones.fold(away, |away, part| {
            let bone = &part.posed;
            let (start, way) = (bone.start(), bone.end() - bone.start());
            let t = (p - start).dot(way) / way.length_squared().max(1e-12);
            let t = t.clamp(0.0, 1.0);
            let [a, b] = bone.radii();
            match a + (b - a) * t < self.least {
                true => away.min(p.distance(start + way * t) - self.least),
                false => away,
            }
        });
        // A plate this thin gets a coat all around.
        let plates = self.flesh.plates().iter().enumerate();
        plates.fold(away, |away, (i, plate)| {
            let thin = self.least - 0.5 * plate.thickness;
            match thin > 0.0 && !plate.is_limb {
                true => away.min(self.flesh.plate_distance(i, p) - thin),
                false => away,
            }
        })
    }

    fn distance(&self, p: Vec3) -> f32 {
        let away = self.outside(p);
        let own = self.cuts.as_ref().map(|(_, own)| *own);
        let away = match &self.hollow {
            Some(hollow) => away.max(hollow.inside(p, own)),
            None => away,
        };
        match &self.cuts {
            Some((cuts, own)) => cuts.distance(*own, p, away),
            None => away,
        }
    }

    /// The corners of a box with all of it.
    fn room(&self) -> [Vec3; 2] {
        let (center, radius) = self.flesh.bounding_sphere();
        let radius = radius + self.least;
        let mut all = [center - radius, center + radius];
        if let Some([low, high]) = self.strands.bounds() {
            all = [all[0].min(low), all[1].max(high)];
        }
        let Some((cuts, own)) = &self.cuts else {
            return all;
        };
        let [low, high] = cuts.room(*own);
        [
            all[0].max(low),
            all[1].min(high + cuts.reach()).max(all[0].max(low)),
        ]
    }
}

/// A room inside, with walls that are as thick everywhere.
struct Hollow {
    low: Vec3,
    cell: f32,
    count: [usize; 3],
    /// How far every corner of a grid is in the hollow.
    deep: Vec<f32>,
    drains: Vec<Drain>,
}

/// A round hole from the outside into the hollow.
#[derive(Clone, Copy, Debug)]
struct Drain {
    from: Vec3,
    to: Vec3,
    radius: f32,
    /// The only piece that it is in, if it starts on a cut.
    own: Option<Cell>,
}

impl Drain {
    fn distance(&self, p: Vec3) -> f32 {
        let way = self.to - self.from;
        let t = (p - self.from).dot(way) / way.length_squared().max(1e-12);
        p.distance(self.from + way * t.clamp(0.0, 1.0)) - self.radius
    }
}

impl Hollow {
    fn new(
        shape: &Shape,
        wall: f32,
        hole: f32,
        scale: f32,
        radius: f32,
        cuts: Option<&Cuts>,
    ) -> Self {
        // A large creature with thin walls would take forever otherwise.
        let cell = (COARSE * wall).max(radius / 200.0);
        let skin = Skin::new(shape, cell);
        let [low, high] = skin.bounds().unwrap_or([Vec3::ZERO; 2]);
        let low = low - 2.0 * cell;
        let count = ((high - low) / cell + 3.0).to_array().map(|v| v as usize);
        // Which points of the surface are where, in cubes as large as the wall is thick.
        let cube = |p: Vec3| ((p - low) / wall).floor().as_ivec3().to_array();
        let mut near: HashMap<[i32; 3], Vec<Vec3>> = HashMap::default();
        for p in &skin.points {
            near.entry(cube(*p)).or_default().push(*p);
        }
        let at = |i: usize| {
            let [x, y, _] = count;
            let place = [i % x, i / x % y, i / x / y].map(|v| v as f32);
            low + Vec3::from_array(place) * cell
        };
        let all = count.iter().product::<usize>();
        let deep = (0..all).into_par_iter().map(|i| {
            let p = at(i);
            if shape.outside(p) >= 0.0 {
                return -wall;
            }
            let [x, y, z] = cube(p);
            let mut least = (2.0 * wall).powi(2);
            for i in 0..125 {
                let beside = [x + i % 5 - 2, y + i / 5 % 5 - 2, z + i / 25 - 2];
                for q in near.get(&beside).into_iter().flatten() {
                    least = least.min(p.distance_squared(*q));
                }
            }
            let free = cuts.map_or(f32::INFINITY, |cuts| cuts.free(p, wall));
            (least.sqrt() - wall).min(free)
        });
        let mut hollow = Self {
            low,
            cell,
            count,
            deep: deep.collect(),
            drains: Vec::new(),
        };
        let worth = WORTH * 1000.0 / (scale * cell).powi(3);
        for room in hollow.rooms() {
            let drains = if room.len() as f32 > worth {
                let hidden = cuts.map(|cuts| hollow.drains_in(cuts, shape, &room, [wall, hole]));
                let hidden = hidden.filter(|drains| !drains.is_empty());
                hidden.unwrap_or_else(|| hollow.drains_of(shape, &room, &skin, [wall, hole]))
            } else {
                Vec::new()
            };
            // Resin that cannot get out would crack it open some day.
            if drains.is_empty() {
                for i in &room {
                    hollow.deep[*i] = -0.1 * wall;
                }
            }
            hollow.drains.extend(drains);
        }
        hollow
    }

    /// The parts of the grid that hang together inside, which are separate rooms.
    fn rooms(&self) -> Vec<Vec<usize>> {
        let [x, y, _] = self.count;
        let steps = [1, x, x * y];
        let mut seen: Vec<bool> = self.deep.iter().map(|deep| *deep <= 0.0).collect();
        let mut rooms = Vec::new();
        for start in 0..seen.len() {
            if std::mem::replace(&mut seen[start], true) {
                continue;
            }
            let mut room = vec![start];
            let mut next = 0;
            while let Some(i) = room.get(next).copied() {
                next += 1;
                // The outermost corners are never inside, so this stays in the grid.
                for j in steps.into_iter().flat_map(|step| [i - step, i + step]) {
                    if !std::mem::replace(&mut seen[j], true) {
                        room.push(j);
                    }
                }
            }
            rooms.push(room);
        }
        rooms
    }

    fn place(&self, i: usize) -> Vec3 {
        let [x, y, _] = self.count;
        let place = [i % x, i / x % y, i / x / y].map(|v| v as f32);
        self.low + Vec3::from_array(place) * self.cell
    }

    /// Two holes for a room on the cuts next to it, where nobody sees them.
    fn drains_in(
        &self,
        cuts: &Cuts,
        shape: &Shape,
        room: &[usize],
        [wall, hole]: [f32; 2],
    ) -> Vec<Drain> {
        let own = cuts.cell(self.place(room[0]));
        let edge = hole + 0.5 * wall;
        let far = cuts.reach() + 2.0 * wall + 2.0 * self.cell;
        let ways = room.par_iter().flat_map_iter(|i| {
            let p = self.place(*i);
            let near = cuts
                .faces(own, p)
                .filter(move |(on, _)| on.distance(p) < far);
            near.filter_map(move |(on, into)| {
                let deep = (-shape.outside(on)).min(-shape.outside(p));
                let is_free = deep > edge && cuts.off_pegs(on) > edge;
                let drain = Drain {
                    from: on - into * hole,
                    to: p + into * self.cell,
                    radius: hole,
                    own: Some(own),
                };
                is_free.then_some((deep, drain))
            })
        });
        let ways: Vec<(f32, Drain)> = ways.collect();
        let Some((_, first)) = ways.iter().max_by(|a, b| a.0.total_cmp(&b.0)) else {
            return Vec::new();
        };
        let away = |drain: &Drain| drain.from.distance(first.from);
        let second = ways.iter().map(|(_, drain)| drain);
        let second = second.max_by(|a, b| away(a).total_cmp(&away(b)));
        let second = second.filter(|drain| away(drain) > 4.0 * hole);
        std::iter::once(first).chain(second).copied().collect()
    }

    /// Two holes for a room: one below, where they show least, and another far from it, or
    /// the air could not get in.
    fn drains_of(
        &self,
        shape: &Shape,
        room: &[usize],
        skin: &Skin,
        [wall, hole]: [f32; 2],
    ) -> Vec<Drain> {
        let [x, y, z] = self.count;
        let own: HashSet<usize> = room.iter().copied().collect();
        let is_own = |p: Vec3| {
            let at = ((p - self.low) / self.cell).round().as_ivec3().to_array();
            let [a, b, c] = at.map(|v| v.max(0) as usize);
            a < x && b < y && c < z && own.contains(&((c * y + b) * x + a))
        };
        // Where a hole straight in ends in the middle of the room.
        let normals = skin.normals();
        let ways: Vec<Drain> = skin
            .points
            .iter()
            .zip(&normals)
            .filter(|(p, out)| is_own(**p - **out * (1.8 * wall)))
            .map(|(p, out)| Drain {
                from: *p + *out * (1.5 * hole),
                to: *p - *out * (1.8 * wall),
                radius: hole,
                own: None,
            })
            // A drill would run into something else there.
            .filter(|drain| shape.outside(drain.from) > 0.9 * hole)
            .collect();
        let [low, high] = [f32::min, f32::max].map(|pick| {
            let heights = ways.iter().map(|drain| drain.to.y);
            heights.reduce(pick).unwrap_or(0.0)
        });
        let tall = (high - low).max(wall);
        let depths = ways.iter().map(|drain| drain.to.z);
        let front = depths.clone().fold(f32::NEG_INFINITY, f32::max);
        let back = depths.fold(f32::INFINITY, f32::min);
        let hidden = |drain: &Drain| {
            let out = (drain.from - drain.to).normalize_or_zero();
            // Nobody looks at the back and from below, but a chin is still in the face.
            let ahead = (drain.to.z - back) / (front - back).max(wall);
            (-out.y).max(-out.z) - ahead
        };
        let best = |score: &dyn Fn(&Drain) -> f32| {
            let best = ways.iter().max_by(|a, b| score(a).total_cmp(&score(b)));
            best.copied()
        };
        let below = |drain: &Drain| hidden(drain) - 2.0 * (drain.to.y - low) / tall;
        let Some(first) = best(&below) else {
            return Vec::new();
        };
        let away = |drain: &Drain| drain.to.distance(first.to) / tall;
        let second = best(&|drain: &Drain| away(drain) + hidden(drain));
        let second = second.filter(|drain| drain.to.distance(first.to) > 6.0 * hole);
        std::iter::once(first).chain(second).collect()
    }

    /// How far a point is in the hollow or in one of its holes.
    fn inside(&self, p: Vec3, own: Option<Cell>) -> f32 {
        let holes = self.drains.iter();
        let holes = holes.filter(|drain| drain.own.is_none() || drain.own == own);
        let holes = holes.map(|drain| -drain.distance(p));
        holes.fold(self.room(p), f32::max)
    }

    fn room(&self, p: Vec3) -> f32 {
        let at = (p - self.low) / self.cell;
        let first = at.floor();
        let part = at - first;
        let [x, y, z] = self.count;
        let first = first.as_ivec3().to_array();
        let is_in = |(v, count): (i32, usize)| v >= 0 && v + 1 < count as i32;
        if !first.into_iter().zip([x, y, z]).all(is_in) {
            return -self.cell;
        }
        let [a, b, c] = first.map(|v| v as usize);
        let deep = |i: usize| {
            let (a, b, c) = (a + (i & 1), b + (i >> 1 & 1), c + (i >> 2));
            self.deep[(c * y + b) * x + a]
        };
        let blend = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let row = |i: usize| blend(deep(i), deep(i + 1), part.x);
        blend(
            blend(row(0), row(2), part.y),
            blend(row(4), row(6), part.y),
            part.z,
        )
    }
}

/// Triangles around a shape.
#[derive(Default)]
struct Skin {
    points: Vec<Vec3>,
    faces: Vec<[u32; 3]>,
}

/// An edge of a cube, by the numbers of its ends.
type Edge = (i64, i64);

/// The corners of each side of a cube, counterclockwise from outside. Bit 0 of a corner
/// goes along x, bit 1 along y and bit 2 along z.
const SIDES: [[usize; 4]; 6] = [
    [0, 4, 6, 2],
    [1, 3, 7, 5],
    [0, 1, 5, 4],
    [2, 6, 7, 3],
    [0, 2, 3, 1],
    [4, 5, 7, 6],
];

/// The loops in which a surface runs through a cube, by the edges that it crosses, for
/// corners that are inside or not. Counterclockwise from outside of the shape.
fn loops(is_in: [bool; 8]) -> Vec<Vec<(usize, usize)>> {
    let edge = |a: usize, b: usize| (a.min(b), a.max(b));
    // On each side, a line goes from where the shape starts to where it ends. Where two
    // corners across from each other are inside, both are cut off by themselves. The cube
    // next to this one does the same, so that they always fit together.
    let mut next = HashMap::default();
    for side in SIDES {
        for k in 0..4 {
            let (before, at) = (side[(k + 3) % 4], side[k]);
            if !is_in[at] || is_in[before] {
                continue;
            }
            // The first corner outside after this one.
            let end = (1..4).find(|n| !is_in[side[(k + n) % 4]]);
            let end = k + end.expect("the one before is outside");
            let last = edge(side[(end + 3) % 4], side[end % 4]);
            next.insert(edge(before, at), last);
        }
    }
    let mut loops = Vec::new();
    while let Some(first) = next.keys().min().copied() {
        let mut path = vec![first];
        while let Some(to) = next.remove(&path[path.len() - 1]).filter(|to| *to != first) {
            path.push(to);
        }
        loops.push(path);
    }
    loops
}

/// A corner of the grid as one number.
fn number(corner: [i32; 3]) -> i64 {
    let [x, y, z] = corner.map(|c| i64::from(c) + (1 << 19));
    ((z << 20 | y) << 20) | x
}

impl Skin {
    /// Looks everywhere, so that it finds every part of the shape, attached or not.
    fn new(shape: &Shape, cell: f32) -> Self {
        let [from, to] = shape.room();
        let block = BLOCK as f32 * cell;
        let sides = ((to - from) / block).ceil().as_ivec3() + 2;
        // Off the middle, or a creature that is the same on both sides would have corners
        // right on its surface.
        let low = 0.5 * (from + to - sides.as_vec3() * block) + 0.37 * cell;
        let [wide, tall, _] = sides.to_array();
        let at = |corner: [i32; 3]| low + Vec3::from_array(corner.map(|v| v as f32)) * cell;
        let table = (0..256).map(|bits| loops(std::array::from_fn(|k| bits >> k & 1 == 1)));
        let table: Vec<_> = table.collect();
        let blocks = (0..sides.element_product()).into_par_iter();
        let found = blocks.flat_map_iter(|i| {
            let first = [i % wide, i / wide % tall, i / wide / tall].map(|v| v * BLOCK);
            let middle = at(first) + 0.5 * block;
            let mut found: Vec<[(Edge, Vec3); 3]> = Vec::new();
            if shape.distance(middle).abs() > STEEP * block {
                return found;
            }
            let count = BLOCK + 1;
            let place = |c: [i32; 3]| ((c[2] * count + c[1]) * count + c[0]) as usize;
            let own = (0..count.pow(3)).map(|i| [i % count, i / count % count, i / count / count]);
            let values: Vec<f32> = own
                .map(|own| shape.distance(at(std::array::from_fn(|k| first[k] + own[k]))))
                .collect();
            let mut cuts: HashMap<Edge, Vec3> = HashMap::default();
            for i in 0..BLOCK.pow(3) {
                let cube = [i % BLOCK, i / BLOCK % BLOCK, i / BLOCK / BLOCK];
                let own: [[i32; 3]; 8] = std::array::from_fn(|k| {
                    std::array::from_fn(|axis| cube[axis] + (k as i32 >> axis & 1))
                });
                let value = own.map(|c| values[place(c)]);
                let bits = (0..8).filter(|k| value[*k] < 0.0).map(|k| 1 << k);
                let paths = &table[bits.sum::<usize>()];
                if paths.is_empty() {
                    continue;
                }
                let all = own.map(|own| std::array::from_fn(|k| first[k] + own[k]));
                for (which, path) in paths.iter().enumerate() {
                    let path = path.iter().map(|(a, b)| {
                        let edge = (number(all[*a]), number(all[*b]));
                        let p = cuts.entry(edge).or_insert_with(|| {
                            let ends = [at(all[*a]), at(all[*b])];
                            crossing(shape, ends, [value[*a], value[*b]])
                        });
                        (edge, *p)
                    });
                    let path: Vec<(Edge, Vec3)> = path.collect();
                    if path.len() < 6 {
                        let rest = path[1..].windows(2);
                        found.extend(rest.map(|pair| [path[0], pair[0], pair[1]]));
                        continue;
                    }
                    // A long one may touch a side of the cube twice, and then no line may
                    // go straight across, or the cube next to this could have it too.
                    let middle = path.iter().map(|(_, p)| *p).sum::<Vec3>() / path.len() as f32;
                    let middle = ((number(all[0]), -1 - which as i64), middle);
                    let sides = (0..path.len()).map(|k| [path[k], path[(k + 1) % path.len()]]);
                    found.extend(sides.map(|[a, b]| [middle, a, b]));
                }
            }
            found
        });
        let found: Vec<[(Edge, Vec3); 3]> = found.collect();
        let mut ids = HashMap::default();
        let mut skin = Self::default();
        for corners in found {
            skin.faces.push(corners.map(|(edge, p)| {
                *ids.entry(edge).or_insert_with(|| {
                    skin.points.push(p);
                    skin.points.len() as u32 - 1
                })
            }));
        }
        skin
    }

    fn bounds(&self) -> Result<[Vec3; 2], MeshError> {
        if self.points.is_empty() {
            return Err(MeshError("there is nothing".into()));
        }
        let points = || self.points.iter().copied();
        let low = points().fold(Vec3::INFINITY, Vec3::min);
        Ok([low, points().fold(Vec3::NEG_INFINITY, Vec3::max)])
    }

    /// The way out at every point.
    fn normals(&self) -> Vec<Vec3> {
        let mut normals = vec![Vec3::ZERO; self.points.len()];
        for face in &self.faces {
            let [a, b, c] = face.map(|i| self.points[i as usize]);
            let out = (b - a).cross(c - a);
            face.iter().for_each(|i| normals[*i as usize] += out);
        }
        normals.into_iter().map(Vec3::normalize_or_zero).collect()
    }

    /// As it comes out of the printer, on the ground, with z up.
    fn placed(self, scale: f32) -> Result<Solid, MeshError> {
        let [low, high] = self.bounds()?;
        let middle = 0.5 * (low + high);
        let place = |p: &Vec3| {
            let p = Vec3::new(p.x - middle.x, p.y - low.y, p.z - middle.z) * scale;
            Vec3::new(p.x, -p.z, p.y)
        };
        let mut solid = Solid {
            points: self.points.iter().map(place).collect(),
            faces: self.faces,
            ..Solid::default()
        };
        let cubic = solid.faces.iter().map(|face| {
            let [a, b, c] = face.map(|i| solid.points[i as usize].as_dvec3());
            a.cross(b).dot(c) / 6.0
        });
        solid.volume = (cubic.sum::<f64>() / 1000.0) as f32;
        Ok(solid)
    }

    /// Which part each point belongs to, and how much is in every part. A bubble is inside
    /// out, and less than nothing.
    fn parts(&self) -> (Vec<u32>, Vec<f64>) {
        let mut near: Vec<Vec<u32>> = vec![Vec::new(); self.points.len()];
        for [a, b, c] in &self.faces {
            near[*a as usize].push(*b);
            near[*b as usize].push(*c);
            near[*c as usize].push(*a);
        }
        let mut shell = vec![u32::MAX; self.points.len()];
        let mut count = 0;
        for start in 0..shell.len() {
            if shell[start] != u32::MAX {
                continue;
            }
            shell[start] = count;
            let mut open = VecDeque::from([start as u32]);
            while let Some(i) = open.pop_front() {
                for n in &near[i as usize] {
                    if shell[*n as usize] == u32::MAX {
                        shell[*n as usize] = count;
                        open.push_back(*n);
                    }
                }
            }
            count += 1;
        }
        let mut sizes = vec![0.0f64; count as usize];
        for face in &self.faces {
            let [a, b, c] = face.map(|i| self.points[i as usize].as_dvec3());
            sizes[shell[face[0] as usize] as usize] += a.cross(b).dot(c) / 6.0;
        }
        (shell, sizes)
    }

    /// Only the parts that are wanted.
    fn only(&self, shell: &[u32], is_kept: impl Fn(u32) -> bool) -> Self {
        let mut whole = Self::default();
        let mut index = vec![u32::MAX; self.points.len()];
        for (i, p) in self.points.iter().enumerate() {
            if is_kept(shell[i]) {
                index[i] = whole.points.len() as u32;
                whole.points.push(*p);
            }
        }
        let faces = self.faces.iter();
        let faces = faces.filter(|face| is_kept(shell[face[0] as usize]));
        whole.faces = faces.map(|face| face.map(|i| index[i as usize])).collect();
        whole
    }

    /// The same without bubbles that are closed in and without crumbs, and how many parts
    /// there are besides the largest.
    fn whole(self) -> (Self, usize) {
        let (shell, sizes) = self.parts();
        let most = sizes.iter().copied().fold(0.0, f64::max);
        let is_kept = |shell: u32| sizes[shell as usize] > 1e-7 * most;
        let loose = (0..sizes.len() as u32).filter(|shell| is_kept(*shell));
        let loose = loose.count();
        (self.only(&shell, is_kept), loose.saturating_sub(1))
    }

    /// Every part for itself, without bubbles.
    fn shells(self) -> Vec<Self> {
        let (shell, sizes) = self.parts();
        let most = sizes.iter().copied().fold(0.0, f64::max);
        let kept = (0..sizes.len()).filter(|part| sizes[*part] > 1e-7 * most);
        kept.map(|part| self.only(&shell, |own| own as usize == part))
            .collect()
    }
}

/// Where the surface is between two corners, one on each side of it.
fn crossing(shape: &Shape, [a, b]: [Vec3; 2], [mut u, mut v]: [f32; 2]) -> Vec3 {
    let (mut from, mut to) = (0.0f32, 1.0f32);
    let mut t = 0.5;
    for _ in 0..STEPS {
        t = from + (to - from) * (u / (u - v)).clamp(0.05, 0.95);
        let value = shape.distance(a.lerp(b, t));
        if (value < 0.0) == (u < 0.0) {
            (from, u) = (t, value);
        } else {
            (to, v) = (t, value);
        }
    }
    // Never quite at a corner, where other edges end too.
    a.lerp(b, t.clamp(0.02, 0.98))
}
