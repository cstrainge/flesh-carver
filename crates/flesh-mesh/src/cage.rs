use crate::maps::HashMap;
use std::f32::consts::TAU;

use flesh_kernel::{PosedPlate, Vec3};
use glam::IVec3;
use rayon::prelude::*;

use crate::{
    Surface,
    dense::Dense,
    finer,
    flow::{Flow, Loop, distances},
    iron::{iron, round_off, stretch},
    lids::{self, Lid},
    limbs::{Kind, Limbs, Tube},
    lips::{self, Lip},
    ribs,
    sheet::sheet,
    twins::{Meets, Place, Sides},
    unwrap::Flat,
    webs,
};

/// Quads, counterclockwise from outside.
#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub points: Vec<Vec3>,
    pub quads: Vec<[u32; 4]>,
    /// Points that stay where they were put, which keeps tips from shrinking back.
    pub(crate) fixed: Vec<u32>,
    /// The same point on the other side of the creature. Empty if it has no sides.
    pub(crate) twin: Vec<u32>,
    /// Points on the lids of eyes, which stay where they were put as well.
    pub(crate) lids: Vec<Lid>,
    /// The same on the lips of mouths.
    pub(crate) lips: Vec<Lip>,
    pub(crate) middle: f32,
    /// Where every quad lies when it is laid flat, if that is known from how it was made.
    pub(crate) flats: Vec<Flat>,
    /// Points on the rims of thin skin, in order. Light falls on its two sides separately.
    pub(crate) rims: Vec<u32>,
    /// Points of thin skin, which move with the limbs on either side of it.
    pub(crate) hung: Vec<Hung>,
}

/// A point of thin skin between two limbs.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Hung {
    pub point: u32,
    /// Places in the limbs at the same height.
    pub between: [Vec3; 2],
    /// How far it is from the first to the second, from 0 to 1.
    pub across: f32,
}

/// Why there are no quads yet.
pub(crate) enum Trouble {
    /// These tips are on things too small to have quads of their own.
    Short(Vec<u32>),
    /// Too many limbs start at this one point.
    Crowded(u32),
    Other(String),
}

impl From<String> for Trouble {
    fn from(why: String) -> Self {
        Self::Other(why)
    }
}

/// Where a point is on the other side.
pub(crate) fn across(middle: f32, p: Vec3) -> Vec3 {
    Vec3::new(2.0 * middle - p.x, p.y, p.z)
}

/// How fine a mesh is.
#[derive(Clone, Copy, Debug)]
pub struct Density {
    /// How long the edges of the coarsest version are around a limb, in meters.
    pub edge: f32,
    /// How often that is cut in four to get the finest one.
    pub cuts: usize,
}

/// Why there is no mesh.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeshError(pub String);

impl std::fmt::Display for MeshError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "cannot make a mesh of this creature: {}", self.0)
    }
}

impl std::error::Error for MeshError {}

/// The fewest and the most edges around a limb of the coarsest mesh.
const AROUND: [i32; 2] = [4, 40];
/// How long quads are along a limb, next to how wide they are, away from joints and near
/// them.
const LONG: f32 = 1.7;
const SHORT: f32 = 0.85;
/// How far from the mesh a part of the body may be before it gets a tip of its own,
/// relative to the length of the edges.
const MISSED: f32 = 1.2;
/// How many edges should go around a thin limb. With fewer, there is no gentle way for it to
/// leave another one.
const THIN: f32 = 6.0;
/// How much longer edges may be than those of a limb next to it, if the limb is short, and
/// for how many limbs in a row that counts.
const GRADE: f32 = 1.6;
const GRADES: usize = 3;
/// Shorter than this, relative to the way around it.
const SHORT_TUBE: f32 = 0.75;
/// Corners at least this good, as the sine of their angle, may still get a bit worse.
const SQUARE_ENOUGH: f32 = 0.6;
/// Limbs shorter than this, relative to the edges, are left to the loops around them.
const STUB: f32 = 0.8;
/// The same for thin limbs, relative to the way around them.
const STUMP: f32 = 0.3;
/// How far the finest mesh may stay from the end of a bone, relative to how thick that is.
const LOST: f32 = 1.5;
/// Rounds of looking for places where no quad is folded over.
const UNFOLD: i32 = 8;
/// Rounds of evening out the quads of a sculpted plate.
const SPREAD: usize = 40;
/// How far a limb may turn from one row to the next, in radians.
const TURN: f32 = 0.5;

/// Meshes from the coarsest to the finest. Every one has four times the quads of the one
/// before it.
pub fn mesh(surface: Surface, density: Density) -> Result<Vec<Mesh>, MeshError> {
    let tiles = surface.as_plate().and_then(|plate| sheet(plate, density));
    if let Some(mut meshes) = tiles {
        if let (Some(high), Some(plate)) = (surface.relief(), surface.as_plate()) {
            // Up onto what was sculpted, and spread out over its flanks.
            // The finest one finds the peaks, or points as far apart as those of the coarsest
            // would slide off them.
            let mut peaks: Option<Vec<Vec3>> = None;
            for mesh in meshes.iter_mut().rev() {
                let points = mesh.points.par_iter_mut();
                points.for_each(|p| *p = lifted(surface, plate, high, *p));
                let tips = peaks.as_ref().map(|peaks| mesh.apart(peaks));
                ease(surface, mesh, &tips.unwrap_or_default(), SPREAD);
                let points = mesh.points.par_iter_mut();
                points.for_each(|p| *p = surface.settle(*p));
                peaks.get_or_insert_with(|| mesh.peaks(plate, 0.5 * high));
            }
        }
        return Ok(meshes);
    }
    if let Some(plain) = surface.without_webs() {
        // Ribs that only carry a web would tangle up where many of them start.
        let ribs = ribs::find(surface);
        let bare = match ribs.is_empty() {
            true => None,
            false => ribs::without(&plain, &ribs),
        };
        let mut meshes = mesh(surface.on(bare.as_ref().unwrap_or(&plain)), density)?;
        if bare.is_some() {
            ribs::add(&plain, &ribs, &mut meshes, density);
        }
        webs::add(surface, &mut meshes, density);
        return Ok(meshes);
    }
    // Eyes and mouths are sewn into the smooth skin later.
    if let Some(smooth) = surface.without_openings() {
        let whole = surface.beside(&smooth);
        if let Some(meshes) = grow(whole.smooth(), whole, density)? {
            return Ok(meshes);
        }
        // There was no room for a mouth, so the loops have to find their way through it.
        let smooth = surface.without_eyes();
        let whole = surface.beside(&smooth);
        let meshes = grow(whole.smooth(), whole, density)?;
        return meshes.ok_or_else(|| MeshError("a mouth is in the way".into()));
    }
    let meshes = grow(surface, surface, density)?;
    Ok(meshes.unwrap_or_default())
}

/// How hard to look for a cage.
#[derive(Clone, Copy)]
struct Effort {
    /// How large the triangles of the dense mesh are, relative to the thinnest limb.
    cell: f32,
    /// How many of them fit in the creature at the most.
    most: f32,
    /// How long the edges are, relative to what was asked for.
    edge: f32,
}

/// Most creatures need no more than the first. Fingers side by side grow together if the
/// triangles are too large, and need more quads to come apart.
const EFFORTS: [Effort; 3] = [
    Effort {
        cell: 0.45,
        most: 260.0,
        edge: 1.0,
    },
    Effort {
        cell: 0.25,
        most: 400.0,
        edge: 0.8,
    },
    Effort {
        cell: 0.25,
        most: 400.0,
        edge: 0.64,
    },
];
/// Which of the points on the skin are looked at to find holes, one in so many.
const SPARSE: usize = 16;
/// How far the skin around a limb may bulge out over a single edge, relative to its length.
const BULGE: f32 = 0.25;
/// How bad it is if a limb has only one edge around its outer side where it starts, next to
/// having more or fewer edges around than it should.
const CRAMPED: f32 = 4.0;
/// The part of all quads that may be folded over.
const FOLDED: f32 = 0.015;
/// How far skin has to be from all quads to count as bare, in edges, and how much of it may be, in
/// quads of the cage. Blunt tips always leave a bit. A thumb that was cut in two leaves about ten.
const HOLE: f32 = 0.35;
const BARE: f32 = 2.0;
/// How far even a single point of the skin sticks out where a part is gone, in edges. Blunt tips
/// stay below that.
const GONE: f32 = 0.6;

/// The meshes of a creature whose cage is that of a smoother `surface`. `None` if one of its
/// mouths does not fit in.
fn grow(
    surface: Surface,
    whole: Surface,
    density: Density,
) -> Result<Option<Vec<Mesh>>, MeshError> {
    let notes = surface.notes();
    let quick = surface.quickly(&notes);
    let mut best: Option<(usize, f32, Mesh, Vec<Vec3>)> = None;
    let mut trouble = None;
    for effort in EFFORTS {
        let (cage, [pins, skin]) = match cage(surface, quick, density, effort) {
            Ok(found) => found,
            Err(why) => {
                trouble.get_or_insert(why);
                continue;
            }
        };
        // Some folds only show once it is cut.
        let mut finer = cage.cut();
        ease(quick, &mut finer, &pins, 10);
        iron(quick, &mut finer, &pins);
        let folded = finer.folded(quick) as f32 / finer.quads.len().max(1) as f32;
        let edge = density.edge * effort.edge;
        let bare = finer.bare(&skin, HOLE * edge);
        // A small part can be gone and leave little of the skin bare.
        let lost = missing(surface, &finer).len() + finer.gaps(&bare, GONE * edge);
        let bare = bare.len() as f32 / skin.len().max(1) as f32;

        let wrong = folded + bare;
        let is_better = |(least, then, ..): &(usize, f32, Mesh, Vec<Vec3>)| {
            lost < *least || lost == *least && wrong < *then
        };
        if best.as_ref().is_none_or(is_better) {
            best = Some((lost, wrong, cage, pins));
        }
        let quads = bare * finer.area() / edge.powi(2);
        if lost == 0 && folded <= FOLDED && quads <= BARE {
            break;
        }
    }
    let Some((_, _, mut cage, pins)) = best else {
        return Err(trouble.unwrap_or_else(|| MeshError("there is nothing".into())));
    };
    let all_cut = |cage: &Mesh| {
        let mut finest = cage.clone();
        for _ in 0..density.cuts {
            finest = finest.cut();
            ease(quick, &mut finest, &pins, 10);
            iron(quick, &mut finest, &pins);
        }
        finest
    };
    let mut finest = all_cut(&cage);
    for round in 1..=finer::ROUNDS {
        let refined = |spared: &[bool]| {
            let mut finer = cage.clone();
            let from = finer.refine(quick, &finest, density.cuts, spared, whole)?;
            ease(quick, &mut finer, &[], 4);
            iron(quick, &mut finer, &[]);
            let all = all_cut(&finer);
            Some((finer, all, from))
        };
        let Some(mut found) = refined(&vec![false; cage.points.len()]) else {
            break;
        };
        // Some places only get worse from it, and those stay as they were. What is wrong
        // before the last round often is just too coarse still.
        let spared = match round {
            finer::ROUNDS => cage.crumpled(quick, [&finest, &found.1], density.cuts, &found.2),
            _ => Vec::new(),
        };
        if spared.iter().any(|is| *is) {
            let Some(again) = refined(&spared) else {
                break;
            };
            found = again;
        }
        (cage, finest) = (found.0, found.1);
    }
    let needs_mouths = surface.is_filled();
    let surface = whole;
    let full = needs_mouths.then(|| surface.with_full_mouths());
    if needs_mouths && !lips::sew(surface, &mut cage) {
        return Ok(None);
    }
    // All that is inside a mouth stays there from here on, and nothing else gets in.
    let surface = full.as_ref().map_or(surface, |full| surface.full(full));
    if needs_mouths {
        // The corners of a mouth pull the cheeks along, which has to spread out.
        let eyeless = surface.without_eyes();
        let eyeless = surface.on(&eyeless);
        for _ in 0..3 {
            ease(eyeless, &mut cage, &[], 20);
            iron(eyeless, &mut cage, &[]);
        }
    }
    if !surface.eyes().is_empty() {
        lids::sew(surface, &mut cage);
    }
    if !cage.lids.is_empty() || !cage.lips.is_empty() {
        for _ in 0..3 {
            ease(surface, &mut cage, &[], 20);
            iron(surface, &mut cage, &[]);
        }
    }
    let notes = surface.notes();
    let quick = surface.quickly(&notes);
    let mut meshes = vec![cage];
    for _ in 0..density.cuts {
        let mut finer = meshes[meshes.len() - 1].cut();
        let smooth = finer.points.clone();
        ease(quick, &mut finer, &pins, 10);
        iron(quick, &mut finer, &pins);
        lids::even_beside(&mut finer, &smooth);
        meshes.push(finer);
    }
    let finest = meshes.len() - 1;
    for (i, mesh) in meshes.iter_mut().enumerate() {
        let smooth = (!mesh.lids.is_empty()).then(|| mesh.points.clone());
        let is_lip = mesh.lips();
        let points = mesh.points.par_iter_mut().zip(is_lip);
        let points = points.filter(|(_, is_lip)| !is_lip);
        points.for_each(|(p, _)| *p = surface.settle(*p));
        lids::place(surface, mesh);
        if let Some(smooth) = smooth {
            lids::even_beside(mesh, &smooth);
        }
        lips::place(surface, mesh);
        mesh.even_out();
        iron(quick, mesh, &pins);
        stretch(quick, mesh, &pins);
        round_off(quick, mesh, &pins, finest - i);
    }

    Ok(Some(meshes))
}

/// The coarsest quads of a creature without eyes and mouths, where its limbs end, and some
/// points all over its skin.
fn cage(
    surface: Surface,
    quick: Surface,
    density: Density,
    effort: Effort,
) -> Result<(Mesh, [Vec<Vec3>; 2]), MeshError> {
    let edge = density.edge * effort.edge;
    let thinnest = surface.thinnest();
    let (_, size) = surface.bounds();
    let cell = (effort.cell * thinnest).clamp(size / effort.most, size / 60.0);
    let mut cage = Mesh::default();
    let mut pins = Vec::new();
    let shells = |surface: Surface| {
        let shells = Dense::new(surface.thickened(1.2 * cell), cell).shells();
        let handles: i64 = shells.iter().map(Dense::handles).sum();
        (handles, shells)
    };
    let (mut handles, mut found) = shells(surface);
    // Flesh grew together where it only touches, which makes a cup's handle of it. The small
    // hole in it is closed, or if that makes it no better, what touches is pulled apart. A thumb
    // that lies against the palm would be cut in two otherwise.
    for swell in [0.8, 1.6, -0.4, -0.8] {
        if handles == 0 {
            break;
        }
        let (fewer, better) = shells(surface.swollen(swell * cell));
        if fewer < handles && better.len() <= found.len() {
            (handles, found) = (fewer, better);
        }
    }

    // Some points all over the skin, to see later whether the quads cover it.
    let all = found.iter().flat_map(|dense| &dense.points);
    let skin: Vec<Vec3> = all.step_by(SPARSE).copied().collect();
    for (which, mut dense) in found.into_iter().enumerate() {
        let mut tips = tips(surface, &mut dense, cell);

        let mut attempt = 0;
        let mut dropped: Vec<u32> = Vec::new();
        let mut kept: Vec<u32> = Vec::new();
        let mut given_up: Vec<u32> = Vec::new();
        let shell = loop {
            attempt += 1;
            let flow = Flow::new(&dense, &tips);
            let shell = match Weaver::weave(&flow, surface, edge, cell, &kept) {
                Ok(shell) => shell,
                Err(Trouble::Short(short)) => {
                    tips.retain(|tip| !short.contains(tip));
                    // Two teeth side by side may be all that marks the end of a head. One
                    // tip between them does as well.
                    let place = |tip: u32| dense.points[tip as usize];
                    let pairs = short.iter().filter(|tip| dense.twin(**tip) > **tip);
                    let between = pairs.filter_map(|tip| {
                        let p = place(*tip);
                        let near = |i: &u32| place(*i).distance(p);
                        let middle = (0..dense.points.len() as u32)
                            .filter(|i| dense.twin(*i) == *i)
                            .min_by(|a, b| near(a).total_cmp(&near(b)))?;
                        let is_marked = tips.iter().any(|tip| near(tip) < 3.0 * edge);
                        (near(&middle) < edge && !is_marked).then_some(middle)
                    });
                    let between: Vec<u32> = between.collect();
                    tips.extend(between);
                    dropped.extend(short);
                    continue;
                }
                Err(Trouble::Crowded(point)) => {
                    let place = dense.points[point as usize];
                    let away = |tip: &u32| dense.points[*tip as usize].distance_squared(place);
                    let others = tips.iter().skip(1).copied();
                    let nearest = others.min_by(|a, b| away(a).total_cmp(&away(b)));
                    let Some(nearest) = nearest.filter(|_| tips.len() > 2) else {
                        if which > 0 {
                            break Mesh::default();
                        }
                        return Err(MeshError("too many limbs start in one place".into()));
                    };
                    let gone = [nearest, dense.twin(nearest)];
                    tips.retain(|tip| !gone.contains(tip));
                    given_up.extend(gone);
                    continue;
                }
                // Whatever small thing it is, the creature is better off with the rest.
                Err(Trouble::Other(_)) if which > 0 => break Mesh::default(),
                Err(Trouble::Other(why)) => return Err(MeshError(why)),
            };
            // Nothing pulls the loops into a horn that is no bone, so it has to be found.
            let (missed, away) = shell.farthest(&dense);
            let is_hopeless = tips.contains(&missed) || given_up.contains(&missed);

            // The middle of a chest can be far from any point too, but it is no tip.
            let is_horn = || {
                let p = surface.settle(dense.points[missed as usize]);
                let out = surface.gradient(p).normalize_or_zero();
                sticks_out(surface, p - out * (0.5 * away), p)
            };
            if away < MISSED * edge || attempt > 40 || is_hopeless || !is_horn() {
                break shell;
            }
            let twin = dense.twin(missed);
            tips.push(missed);
            if twin != missed {
                tips.push(twin);
            }
            // Something was too short next to others that are gone now too.
            if dropped.contains(&missed) {
                kept.extend([missed, twin]);
            }
        };
        pins.extend(tips.iter().map(|tip| dense.points[*tip as usize]));
        let mut shell = shell;
        if let (true, Some(middle)) = (dense.is_one_of_two, surface.middle()) {
            let there = |tip: &u32| across(middle, dense.points[*tip as usize]);
            pins.extend(tips.iter().map(there));
            let count = shell.points.len() as u32;
            shell.append(&shell.mirrored(middle));
            shell.twin = (count..2 * count).chain(0..count).collect();
        }
        cage.append(&shell);
    }
    cage.middle = surface.middle().unwrap_or(0.0);
    ease(quick, &mut cage, &[], 12);
    iron(quick, &mut cage, &[]);
    Ok((cage, [pins, skin]))
}

/// Where a point on a bare plate comes out of what was sculpted over it.
fn lifted(surface: Surface, plate: &PosedPlate, high: f32, p: Vec3) -> Vec3 {
    const STEPS: usize = 32;
    const HALVINGS: usize = 16;
    if surface.distance(p) >= 0.0 {
        return p;
    }
    const H: f32 = 1e-4;
    let slope = [Vec3::X, Vec3::Y, Vec3::Z]
        .map(|way| plate.distance(p + way * H) - plate.distance(p - way * H));
    let out = Vec3::from(slope).normalize_or_zero();
    let step = 1.1 * high / STEPS as f32;
    let far = (1..=STEPS).map(|i| i as f32 * step);
    let Some(mut to) = far
        .into_iter()
        .find(|t| surface.distance(p + out * *t) > 0.0)
    else {
        return p;
    };
    let mut from = to - step;
    for _ in 0..HALVINGS {
        let half = 0.5 * (from + to);
        if surface.distance(p + out * half) > 0.0 {
            to = half;
        } else {
            from = half;
        }
    }
    p + out * to
}

/// Whether a limb that ends at `tip`, around a bone that ends at `end`, stands free there. A
/// bone can also end under the smooth top of a head.
fn sticks_out(surface: Surface, end: Vec3, tip: Vec3) -> bool {
    const WAYS: usize = 8;
    let out = tip - end;
    let side = out.any_orthogonal_vector().normalize_or_zero() * out.length();
    let other = out.normalize_or_zero().cross(side);
    let is_free = |k: &usize| {
        let (sin, cos) = (*k as f32 * TAU / WAYS as f32).sin_cos();
        surface.distance(end - out * 0.5 + (side * cos + other * sin) * 1.6) > 0.0
    };
    2 * (0..WAYS).filter(is_free).count() >= WAYS
}

/// The bones whose ends the mesh does not reach, though they stand free.
pub(crate) fn missing(surface: Surface, mesh: &Mesh) -> Vec<String> {
    let bones: Vec<_> = surface.parts().iter().filter(|p| !p.is_muscle).collect();
    let is_missing = |(i, part): &(usize, &&flesh_kernel::Part)| {
        let bone = &part.posed;
        let [_, radius] = bone.radii();
        let end = bone.end();
        let p = end + bone.frame()[1] * radius;
        let others = bones.iter().enumerate().filter(|(j, _)| j != i);
        let covered = others.map(|(_, other)| other.posed.distance(p).value);
        if covered.fold(f32::INFINITY, f32::min) < 0.35 * radius {
            return false;
        }
        let tip = surface.settle(p);
        if tip.distance(p) > radius || !sticks_out(surface, end, tip) {
            return false;
        }
        let away = mesh.points.iter().map(|q| q.distance_squared(tip));
        away.fold(f32::INFINITY, f32::min).sqrt() > LOST * radius
    };
    let missing = bones.par_iter().enumerate().filter(is_missing);
    missing.map(|(_, part)| part.name.to_string()).collect()
}

/// Points of the mesh where limbs end. The flow starts at the first. Claws are thinner
/// than the mesh can show, so these points are put right on their tips. With two sides,
/// the flow starts in the middle, and every tip has its twin.
fn tips(surface: Surface, dense: &mut Dense, cell: f32) -> Vec<u32> {
    let bones: Vec<_> = surface.parts().iter().filter(|p| !p.is_muscle).collect();
    let middle = surface.middle().filter(|_| !dense.twin.is_empty());
    let mut tips: Vec<(u32, f32, Vec3)> = Vec::new();
    for (i, bone) in bones.iter().enumerate() {
        let bone = &bone.posed;
        let [r0, r1] = bone.radii();
        let axis = bone.frame()[1];
        for (end, out, radius) in [(bone.start(), -axis, r0), (bone.end(), axis, r1)] {
            let mut p = end + out * radius;
            // It is no tip if other flesh goes on from there.
            let others = bones.iter().enumerate().filter(|(j, _)| *j != i);
            let covered = others.map(|(_, other)| other.posed.distance(p).value);
            if covered.fold(f32::INFINITY, f32::min) < 0.35 * radius {
                continue;
            }
            let tip = surface.settle(p);
            if tip.distance(p) > radius || !sticks_out(surface, end, tip) {
                continue;
            }
            let (point, away) = match middle {
                Some(middle) if (p.x - middle).abs() < 0.5 * radius => {
                    p.x = middle;
                    dense.nearest_of(p, |i| dense.twin(i) == i)
                }
                Some(middle) if p.x < middle => continue,
                Some(middle) => dense.nearest_of(p, |i| dense.points[i as usize].x > middle),
                None => dense.nearest(p),
            };
            if away < radius + 6.0 * cell && tips.iter().all(|tip| tip.0 != point) {
                tips.push((point, radius, surface.settle(p)));
            }
        }
    }
    // Two in one lump are one.
    let mut kept: Vec<(u32, f32)> = Vec::new();
    tips.sort_by(|a, b| b.1.total_cmp(&a.1));
    for (tip, radius, mut p) in tips {
        if kept
            .iter()
            .all(|(other, r)| dense.points[*other as usize].distance(p) > 0.9 * radius.max(*r))
        {
            let twin = dense.twin(tip);
            if let Some(middle) = middle {
                if twin == tip {
                    p.x = middle;
                } else {
                    dense.points[twin as usize] = across(middle, p);
                    kept.push((twin, radius));
                }
            }
            dense.points[tip as usize] = p;
            kept.push((tip, radius));
        }
    }
    let mut kept: Vec<u32> = kept.into_iter().map(|(tip, _)| tip).collect();
    let start = kept.iter().position(|tip| dense.twin(*tip) == *tip);
    match start {
        Some(start) => kept.swap(0, start),
        None => {
            // The place in the middle that is furthest from any limb.
            let far: Vec<Vec<f64>> = kept.iter().map(|tip| distances(dense, *tip)).collect();
            let away = |i: u32| {
                let far = far.iter().map(|far| far[i as usize]);
                far.fold(f64::INFINITY, f64::min)
            };
            let points = 0..dense.points.len() as u32;
            let inside = points.filter(|i| dense.twin(*i) == *i);
            let start = inside.max_by(|a, b| away(*a).total_cmp(&away(*b)));
            kept.insert(0, start.unwrap_or(0));
        }
    }
    if kept.len() < 2 {
        // A lump without limbs goes from one end to the other.
        let far = |from: u32| {
            let far = distances(dense, from);
            let points = 0..far.len() as u32;
            points
                .filter(|i| dense.twin(*i) == *i)
                .max_by(|a, b| far[*a as usize].total_cmp(&far[*b as usize]))
                .expect("not empty")
        };
        let start = far(kept[0]);
        return vec![start, far(start)];
    }
    kept
}

/// Builds the coarsest mesh, tube by tube.
pub(crate) struct Weaver<'a> {
    pub flow: &'a Flow<'a>,
    pub points: Vec<Vec3>,
    pub quads: Vec<[u32; 4]>,
    pub fixed: Vec<u32>,
    /// The loop of points at each end of each tube, in the direction of a [`Loop`].
    pub rims: Vec<[Option<Vec<u32>>; 2]>,
    /// Loops along each tube, at even steps, with how far along they are.
    pub slices: Vec<Vec<(f32, Loop)>>,
    pub around: Vec<i32>,
    pub edge: f32,
    /// How large the triangles of the dense mesh are.
    pub cell: f32,
    /// Where each tube is, if the creature has two sides that are the same.
    pub sides: Option<Sides>,
}

impl<'a> Weaver<'a> {
    fn weave(
        flow: &'a Flow<'a>,
        surface: Surface,
        edge: f32,
        cell: f32,
        kept: &[u32],
    ) -> Result<Mesh, Trouble> {
        let limbs = Limbs::new(flow)?;
        let sides = surface.middle().filter(|_| !flow.dense.twin.is_empty());
        let sides = sides.map(|middle| Sides::new(&limbs, flow, middle));
        let is_needed = |tube: usize| sides.as_ref().is_none_or(|sides| sides.is_needed(tube));
        let slices: Vec<_> = limbs
            .tubes
            .par_iter()
            .enumerate()
            .map(|(i, tube)| {
                if is_needed(i) {
                    slices(flow, tube, 0.4 * edge)
                } else {
                    Vec::new()
                }
            })
            .collect();
        let mut short: Vec<(f32, u32)> = Vec::new();
        for (tube, slices) in limbs.tubes.iter().zip(&slices) {
            let tips = tube.ends.map(|end| &limbs.ends[end]);
            let tip = tips.iter().find(|end| end.kind == Kind::Tip);
            // Both ends are tips only if there is nothing else.
            let is_limb = tips.iter().any(|end| end.kind != Kind::Tip);
            if let (Some(tip), Some((long, _)), true) = (tip, slices.last(), is_limb)
                && *long < (STUMP * widest(slices)).max(2.5 * cell).min(STUB * edge)
                && tip.point != flow.order[0]
                && !kept.contains(&tip.point)
            {
                short.push((*long, tip.point));
            }
        }
        // Next to each other only the shortest goes at a time, or a head would lose all its
        // tips with its teeth.
        short.sort_by(|a, b| a.0.total_cmp(&b.0));
        let place = |tip: u32| flow.dense.points[tip as usize];
        let mut gone: Vec<u32> = Vec::new();
        for (_, tip) in short {
            let twin = flow.dense.twin(tip);
            let is_near = |other: &u32| place(*other).distance(place(tip)) < 3.0 * edge;
            if !gone.iter().any(is_near) {
                gone.extend([tip, twin]);
            }
        }
        if !gone.is_empty() {
            return Err(Trouble::Short(gone));
        }
        let around = around(&limbs, &slices, edge, sides.as_ref())?;
        let mut weaver = Self {
            flow,
            points: Vec::new(),
            quads: Vec::new(),
            fixed: Vec::new(),
            rims: limbs.tubes.iter().map(|_| [None, None]).collect(),
            slices,
            around,
            edge,
            cell,
            sides,
        };
        let reversed = flow.reversed();
        for (i, end) in limbs.ends.iter().enumerate() {
            let (flow, up) = match end.kind {
                Kind::Tip => continue,
                Kind::Split => (flow, 1.0),
                Kind::Join => (&reversed, -1.0),
            };
            match weaver.sides.as_ref().map(|sides| sides.meets(&limbs, i)) {
                None | Some(Meets::Aside) => weaver.fork(&limbs, i, flow, up)?,
                Some(Meets::Nowhere) => {}
                Some(Meets::Middle) => weaver.even_fork(&limbs, i, flow, up)?,
            }
        }
        let joints = joints(surface);
        for (i, tube) in limbs.tubes.iter().enumerate() {
            match weaver.sides.as_ref().map(|sides| sides.places[i]) {
                None | Some(Place::Left) => weaver.sleeve(i, tube, &limbs, &joints),
                Some(Place::Middle) => weaver.even_sleeve(i, tube, &limbs, &joints)?,
                Some(Place::Right | Place::Between) => {}
            }
        }
        let mut mesh = Mesh {
            points: weaver.points,
            quads: weaver.quads,
            fixed: weaver.fixed,
            ..Mesh::default()
        };
        if let Some(sides) = weaver.sides {
            mesh.add_other_side(sides.middle);
        }
        Ok(mesh)
    }

    pub fn add(&mut self, p: Vec3) -> u32 {
        self.points.push(p);
        self.points.len() as u32 - 1
    }

    /// Lays out the seam where one tube becomes two. `up` is -1 if two become one, and
    /// then `flow` is upside down.
    fn fork(&mut self, limbs: &Limbs, end: usize, flow: &Flow, up: f64) -> Result<(), String> {
        if !self.fork_as(limbs, end, flow, up, true)? {
            self.fork_as(limbs, end, flow, up, false)?;
        }
        Ok(())
    }

    /// The same with or without a patch. `false` if it cannot have one, and then nothing was
    /// done.
    fn fork_as(
        &mut self,
        limbs: &Limbs,
        end: usize,
        flow: &Flow,
        up: f64,
        may_patch: bool,
    ) -> Result<bool, String> {
        let saddle = limbs.ends[end].point;
        // Which end of a tube is its lower one, in this flow.
        let (low, high) = if up > 0.0 { (0, 1) } else { (1, 0) };
        let tubes = 0..limbs.tubes.len();
        let trunk = tubes
            .clone()
            .find(|t| limbs.tubes[*t].ends[high] == end)
            .ok_or("a fork has no trunk")?;
        let branches: Vec<_> = tubes.filter(|t| limbs.tubes[*t].ends[low] == end).collect();
        let [mut a, mut b] = branches[..] else {
            return Err("a fork has no branches".into());
        };
        if self.around[a] > self.around[b] {
            (a, b) = (b, a);
        }
        let [x, na, nb] = [trunk, a, b].map(|t| self.around[t]);
        // A patch cut out of the trunk has four gentle corners. If it does not fit, the
        // two branches just meet in a seam, with two sharper corners. It takes one edge of the
        // near side.
        let (seam, near) = ((na + nb - x) / 2, (na + x - nb) / 2);
        let is_patch = may_patch && seam >= 2 && near >= 2 && na > AROUND[0];
        let (seam, near) = if is_patch {
            (seam - 1, near - 1)
        } else {
            (seam, near)
        };
        let far = x - near;

        // How far down the trunk the seam may start.
        let height = flow.level(saddle);
        let steps = &self.slices[trunk];
        let long = steps[steps.len() - 1].0;
        let spot = if up > 0.0 { 0.45 * long } else { 0.55 * long };
        let nearest = steps
            .iter()
            .min_by(|a, b| (a.0 - spot).abs().total_cmp(&(b.0 - spot).abs()));
        let turned = |level: f64| if up > 0.0 { level } else { flow.flipped(level) };
        let floor = turned(nearest.expect("a tube has slices").1.level);
        // Quads as large as those of the thinner branch, or it would get a wide skirt.
        let steps = &self.slices[a];
        let wide = nearest_slice(steps, 0.5 * steps[steps.len() - 1].0).length / na as f32;
        let reach = 0.5 * wide.min(self.edge) * (seam + 2 * i32::from(is_patch)) as f32;
        let ways = flow.sides(saddle, false);
        let drop = |way: u32| {
            let path = flow.descend(saddle, way, floor);
            let mut length = 0.0;
            for step in path.windows(2) {
                length += step[0].distance(step[1]);
                if length > reach {
                    let at = flow.dense.nearest(step[0]).0;
                    return flow.level(at).clamp(floor, height);
                }
            }
            floor
        };
        let level = flow.between(drop(ways[0]), drop(ways[1]));
        let level = (level.floor() + 0.5).min(height - 0.5);
        let paths = [ways[0], ways[1]].map(|way| flow.descend(saddle, way, level));

        let tube = &limbs.tubes[trunk];
        let line = {
            let slice = tube.slice(self.flow, turned(level));
            if up > 0.0 {
                slice
            } else {
                let back = |c: &(u32, u32)| (c.1, c.0);
                let crossings = slice.crossings.iter().rev().map(back).collect();
                Loop::new(level, crossings, slice.points.into_iter().rev().collect())
            }
        };
        let foot = |path: &Vec<Vec3>| line.nearest(path[path.len() - 1]);
        let feet = [foot(&paths[0]), foot(&paths[1])];
        // From one foot to the other, on the side that flows into branch `a`.
        let into_a = {
            let inside = &limbs.tubes[a].inside;
            let (start, edge) = if up > 0.0 {
                inside[0]
            } else {
                inside[inside.len() - 1]
            };
            let edge = if up > 0.0 { edge } else { (edge.1, edge.0) };
            let rim = flow.trace(turned(start), edge);
            let votes = |from: f32, to: f32| {
                let span = (to - from).rem_euclid(line.length);
                let votes = (1..8).filter(|k| {
                    let along = from + span * *k as f32 / 8.0;
                    let p = line.at(along);
                    let away = |c: &(u32, u32)| flow.dense.points[c.1 as usize].distance_squared(p);
                    let edge = line
                        .crossings
                        .iter()
                        .min_by(|a, b| away(a).total_cmp(&away(b)));
                    let edge = *edge.expect("a loop has crossings");
                    flow.climb(edge, turned(start))
                        .is_some_and(|edge| rim.holds(edge))
                });
                votes.count()
            };
            votes(feet[0], feet[1]) >= votes(feet[1], feet[0])
        };
        let [j, k] = if into_a { [0, 1] } else { [1, 0] };
        let arc = |from: f32, to: f32, count: i32| -> Vec<Vec3> {
            let span = (to - from).rem_euclid(line.length);
            (0..=count)
                .map(|i| line.at(from + span * i as f32 / count as f32))
                .collect()
        };
        let near_arc = arc(feet[j], feet[k], near);
        if is_patch && near == 1 {
            // A single edge must not cut through a thin limb instead of going around it.
            let around = arc(feet[j], feet[k], 2);
            let off = around[1].distance(0.5 * (around[0] + around[2]));
            if off > BULGE * around[0].distance(around[2]) {
                return Ok(false);
            }
        }
        let far_arc = arc(feet[k], feet[j], far);
        // Over the saddle, from the end of the near arc back to its start.
        let mut over: Vec<Vec3> = paths[k].iter().rev().copied().collect();
        over.extend(&paths[j][1..]);
        let over = spread(&over, seam + 2 * i32::from(is_patch));

        let near_ids: Vec<u32> = near_arc.iter().map(|p| self.add(*p)).collect();
        let (first, last) = (near_ids[0], near_ids[near as usize]);
        let mut far_ids = vec![last];
        far_ids.extend(far_arc[1..far as usize].iter().map(|p| self.add(*p)));
        far_ids.push(first);
        let over_ids: Vec<u32> = over[1..over.len() - 1]
            .iter()
            .map(|p| self.add(*p))
            .collect();

        let trunk_rim = [&near_ids[..near as usize], &far_ids[..far as usize]].concat();
        let mut rim_a = near_ids.clone();
        rim_a.extend(&over_ids);
        let mut rim_b;
        if is_patch {
            // One more row on the far side, level with the patch.
            let (from, to) = (over_ids[0], over_ids[over_ids.len() - 1]);
            let mut row = vec![from];
            for (i, from) in far_arc.iter().enumerate().take(far as usize).skip(1) {
                let t = i as f32 / far as f32;
                let lift = (over[1] - over[0]).lerp(over[over.len() - 2] - over[over.len() - 1], t);
                row.push(self.add(*from + lift));
            }
            row.push(to);
            for i in 0..far as usize {
                self.quads
                    .push([far_ids[i], row[i], row[i + 1], far_ids[i + 1]]);
            }
            rim_b = row;
            rim_b.extend(over_ids[1..over_ids.len() - 1].iter().rev());
        } else {
            rim_b = far_ids.clone();
            rim_b.extend(over_ids.iter().rev());
        }
        for (tube, side, mut rim) in [(trunk, high, trunk_rim), (a, low, rim_a), (b, low, rim_b)] {
            if rim.len() as i32 != self.around[tube] {
                return Err(format!(
                    "{} points around a limb of {}",
                    rim.len(),
                    self.around[tube]
                ));
            }
            if up < 0.0 {
                rim.reverse();
            }
            self.rims[tube][side] = Some(rim);
        }
        Ok(true)
    }

    /// Levels for the rows of a tube, from its lower rim or cap to the upper one. They are
    /// closer together where it bends.
    pub fn rows(
        &self,
        which: usize,
        rims: &[Option<Vec<u32>>; 2],
        slices: &[(f32, Loop)],
        joints: &[(Vec3, f32)],
    ) -> Vec<f64> {
        let n = self.around[which];
        let long = slices[slices.len() - 1].0;
        // Where the ends are along the tube.
        let place = |rim: &Option<Vec<u32>>, is_top: bool| match rim {
            Some(rim) => {
                let at = rim.iter().map(|i| {
                    let p = self.points[*i as usize];
                    let away = |l: &Loop| l.at(l.nearest(p)).distance_squared(p);
                    let near = slices
                        .iter()
                        .min_by(|a, b| away(&a.1).total_cmp(&away(&b.1)));
                    near.expect("a tube has slices").0
                });
                at.sum::<f32>() / rim.len() as f32
            }
            // Caps start about as far from the tip as they are wide.
            None => {
                let from_tip = |at: f32| if is_top { long - at } else { at };
                let fits = |s: &&(f32, Loop)| from_tip(s.0) >= 0.8 * s.1.length / TAU;
                let found = if is_top {
                    slices.iter().rev().find(fits)
                } else {
                    slices.iter().find(fits)
                };
                // Closer in, the loops are smaller than the triangles they come from.
                let least = (1.8 * self.cell).min(0.3 * long);
                let at = found
                    .map_or(0.3 * long, |s| from_tip(s.0))
                    .clamp(least, 0.45 * long);
                if is_top { long - at } else { at }
            }
        };
        let (low, high) = (place(&rims[0], false), place(&rims[1], true));
        let high = high.max(low);

        // Steps of a length that suits the limb there.
        let step = |at: f32| {
            let slice = nearest_slice(slices, at);
            let wide = slice.length / n as f32;
            let middle = slice.middle();
            let radius = slice.length / TAU;
            let bends = joints
                .iter()
                .any(|(joint, r)| joint.distance(middle) < 0.75 * r.max(radius));
            let wanted = wide * if bends { SHORT } else { LONG };
            // Where the limb itself is bent, no row turns by more than so much.
            let [before, after] =
                [at - radius, at + radius].map(|at| nearest_slice(slices, at).middle());
            let turn = (middle - before).angle_between(after - middle);
            let most = TURN * radius / turn.max(1e-3);
            let wanted = if turn.is_finite() {
                wanted.min(most.max(0.3 * wide))
            } else {
                wanted
            };
            // Claws would get endless little rows otherwise.
            wanted.max(0.2 * self.edge)
        };
        const PARTS: usize = 200;
        let span = (high - low) / PARTS as f32;
        let mut needed = vec![0.0];
        for i in 0..PARTS {
            let at = low + span * (i as f32 + 0.5);
            needed.push(needed[i] + span / step(at).max(1e-6));
        }
        let rows = (needed[PARTS].round() as usize).max(1);
        let at_row = |row: usize| {
            let goal = needed[PARTS] * row as f32 / rows as f32;
            let i = needed.partition_point(|x| *x < goal).clamp(1, PARTS);
            let t = (goal - needed[i - 1]) / (needed[i] - needed[i - 1]).max(1e-9);
            low + span * (i as f32 - 1.0 + t)
        };
        let level = |at: f32| {
            let i = slices
                .partition_point(|s| s.0 < at)
                .clamp(1, slices.len() - 1);
            let (a, b) = (&slices[i - 1], &slices[i]);
            let t = ((at - a.0) / (b.0 - a.0).max(1e-9)).clamp(0.0, 1.0);
            a.1.level + (b.1.level - a.1.level) * f64::from(t)
        };
        (0..=rows).map(|row| level(at_row(row))).collect()
    }

    /// Fills in one tube between its ends.
    fn sleeve(&mut self, which: usize, tube: &Tube, limbs: &Limbs, joints: &[(Vec3, f32)]) {
        let n = self.around[which];
        let slices = std::mem::take(&mut self.slices[which]);
        let rims = std::mem::take(&mut self.rims[which]);
        let levels = self.rows(which, &rims, &slices, joints);
        let rows = levels.len() - 1;

        let ring = |line: &Loop, start: f32| -> Vec<Vec3> {
            (0..n)
                .map(|k| line.at(start + line.length * k as f32 / n as f32))
                .collect()
        };
        // Turns a loop so that its points are opposite those of the one before.
        let follow = |line: &Loop, before: &[Vec3]| {
            let try_at = |start: f32| -> f32 {
                ring(line, start)
                    .iter()
                    .zip(before)
                    .map(|(p, q)| p.distance_squared(*q))
                    .sum()
            };
            let tries = 48 * n as usize / 4;
            let best = (0..tries).map(|i| line.length * i as f32 / tries as f32);
            best.min_by(|a, b| try_at(*a).total_cmp(&try_at(*b)))
                .expect("there are tries")
        };
        let first_free = usize::from(rims[0].is_some());
        let last_free = if rims[1].is_some() { rows } else { rows + 1 };
        let mut lines: Vec<(Loop, f32)> = Vec::new();
        let mut before: Option<Vec<Vec3>> = rims[0]
            .as_ref()
            .map(|rim| rim.iter().map(|i| self.points[*i as usize]).collect());
        for level in &levels[first_free..last_free] {
            let line = tube.slice(self.flow, *level);
            let start = before.as_ref().map_or(0.0, |before| follow(&line, before));
            before = Some(ring(&line, start));
            lines.push((line, start));
        }
        let mut top = rims[1].clone();
        if let (Some(rim), Some(before)) = (&mut top, &before) {
            let cost = |shift: usize| -> f32 {
                let at = |k: usize| self.points[rim[(k + shift) % rim.len()] as usize];
                before
                    .iter()
                    .enumerate()
                    .map(|(k, p)| p.distance_squared(at(k)))
                    .sum()
            };
            let shift = (0..rim.len())
                .min_by(|a, b| cost(*a).total_cmp(&cost(*b)))
                .unwrap_or(0);
            rim.rotate_left(shift);
            // What is left of the turn is spread over the whole tube.
            if let Some((line, start)) = lines.last() {
                let half = 0.5 * line.length;
                let turn: f32 = rim
                    .iter()
                    .enumerate()
                    .map(|(k, i)| {
                        let at = line.nearest(self.points[*i as usize]);
                        let own = start + line.length * k as f32 / n as f32;
                        (at - own + half).rem_euclid(line.length) - half
                    })
                    .sum::<f32>()
                    / (n as f32 * line.length);
                let count = lines.len() as f32 + 1.0;
                for (i, (line, start)) in lines.iter_mut().enumerate() {
                    let t = if rims[0].is_some() {
                        (i + 1) as f32 / count
                    } else {
                        1.0
                    };
                    *start += turn * t * line.length;
                }
            }
        }

        let mut rings: Vec<Vec<u32>> = rims[0].iter().cloned().collect();
        for (line, start) in &lines {
            let ids = ring(line, *start)
                .into_iter()
                .map(|p| self.add(p))
                .collect();
            rings.push(ids);
        }
        rings.extend(top);
        for pair in rings.windows(2) {
            for k in 0..n as usize {
                let next = (k + 1) % n as usize;
                self.quads
                    .push([pair[0][k], pair[1][k], pair[1][next], pair[0][next]]);
            }
        }
        let tip = |end: usize| self.flow.dense.points[limbs.ends[tube.ends[end]].point as usize];
        if rims[0].is_none() {
            self.cap(&rings[0].clone(), tip(0), false);
        }
        if rims[1].is_none() {
            self.cap(&rings[rings.len() - 1].clone(), tip(1), true);
        }
    }

    /// Closes a loop with a square of quads that bulges toward `tip`.
    fn cap(&mut self, rim: &[u32], tip: Vec3, is_top: bool) {
        self.fixed.extend(rim);
        let n = rim.len();
        let wide = n / 4;
        let tall = n / 2 - wide;
        let corner = |x: usize, y: usize| -> Option<usize> {
            if y == 0 {
                Some(x)
            } else if x == wide {
                Some(wide + y)
            } else if y == tall {
                Some(wide + tall + (wide - x))
            } else if x == 0 {
                Some(n - y)
            } else {
                None
            }
        };
        let at = |x, y| self.points[rim[corner(x, y).expect("on the rim") % n] as usize];
        let mut inner = Vec::new();
        for y in 1..tall {
            for x in 1..wide {
                let (u, v) = (x as f32 / wide as f32, y as f32 / tall as f32);
                let flat = at(x, 0).lerp(at(x, tall), v) + at(0, y).lerp(at(wide, y), u)
                    - at(0, 0)
                        .lerp(at(wide, 0), u)
                        .lerp(at(0, tall).lerp(at(wide, tall), u), v);
                let rise = 16.0 * u * (1.0 - u) * v * (1.0 - v);
                inner.push(flat.lerp(tip, 0.8 * rise));
            }
        }
        let first = self.points.len();
        self.points.extend(inner);
        let id = |x: usize, y: usize| match corner(x, y) {
            Some(i) => rim[i % n],
            None => (first + (y - 1) * (wide - 1) + x - 1) as u32,
        };
        for y in 0..tall {
            for x in 0..wide {
                let mut quad = [id(x, y), id(x + 1, y), id(x + 1, y + 1), id(x, y + 1)];
                if is_top {
                    quad.reverse();
                }
                self.quads.push(quad);
            }
        }
    }
}

/// Points at even steps along a line, both ends included.
pub(crate) fn spread(line: &[Vec3], count: i32) -> Vec<Vec3> {
    let mut along = vec![0.0];
    for step in line.windows(2) {
        along.push(along[along.len() - 1] + step[0].distance(step[1]));
    }
    let long = along[along.len() - 1];
    let at = |goal: f32| {
        let i = along
            .partition_point(|a| *a < goal)
            .clamp(1, line.len() - 1);
        let t = (goal - along[i - 1]) / (along[i] - along[i - 1]).max(1e-9);
        line[i - 1].lerp(line[i], t.clamp(0.0, 1.0))
    };
    (0..=count)
        .map(|i| at(long * i as f32 / count as f32))
        .collect()
}

/// The longest way around a tube.
fn widest(slices: &[(f32, Loop)]) -> f32 {
    slices
        .iter()
        .map(|(_, line)| line.length)
        .fold(0.0, f32::max)
}

pub(crate) fn nearest_slice(slices: &[(f32, Loop)], at: f32) -> &Loop {
    let i = slices.partition_point(|s| s.0 < at).min(slices.len() - 1);
    &slices[i].1
}

/// Places where limbs bend, with how thick they are there.
fn joints(surface: Surface) -> Vec<(Vec3, f32)> {
    let bones = surface.parts().iter().filter(|part| !part.is_muscle);
    // Curves are chains of short bones, and bend everywhere or nowhere.
    let bones = bones.filter(|part| part.posed.length() > 1.6 * part.posed.radii()[0]);
    bones
        .map(|part| (part.posed.start(), part.posed.radii()[0]))
        .collect()
}

/// Cuts a tube into loops that are at most `gap` apart.
fn slices(flow: &Flow, tube: &Tube, gap: f32) -> Vec<(f32, Loop)> {
    let [low, high] = tube.levels();
    // Not quite at the ends, where a loop can be pinched or no more than a dot.
    let inset = 1e-4 * (high - low);
    let (low, high) = (low + inset, high - inset);
    let mut lines = vec![tube.slice(flow, low)];
    let mut open = vec![(tube.slice(flow, high), 0)];
    while let Some((next, depth)) = open.pop() {
        let last = &lines[lines.len() - 1];
        let gap = gap.min(0.15 * last.length.max(next.length));
        let is_close = last.gap(&next) < gap && last.middle().distance(next.middle()) < gap;
        if depth >= 18 || is_close || next.level - last.level < 1.0 {
            lines.push(next);
        } else {
            let middle = tube.slice(flow, 0.5 * (last.level + next.level));
            open.push((next, depth + 1));
            open.push((middle, depth + 1));
        }
    }
    let mut at = 0.0;
    let mut slices: Vec<(f32, Loop)> = Vec::with_capacity(lines.len());
    for line in lines {
        if let Some((_, last)) = slices.last() {
            at += last.gap(&line).max(last.middle().distance(line.middle()));
        }
        slices.push((at, line));
    }
    slices
}

/// How many edges go around each tube, so that they fit together where tubes meet.
fn around(
    limbs: &Limbs,
    slices: &[Vec<(f32, Loop)>],
    edge: f32,
    sides: Option<&Sides>,
) -> Result<Vec<i32>, String> {
    let count = limbs.tubes.len();
    let is_middle = |tube: usize| sides.is_some_and(|sides| sides.places[tube] == Place::Middle);
    let sizes = slices.iter().map(|slices| {
        let mut lengths: Vec<f32> = slices.iter().map(|(_, line)| line.length).collect();
        lengths.sort_by(f32::total_cmp);
        lengths.get(lengths.len() / 2).copied().unwrap_or(0.0)
    });
    let sizes: Vec<f32> = sizes.collect();
    let mut edges: Vec<f32> = sizes.iter().map(|size| edge.min(size / THIN)).collect();
    // A palm needs quads that fit those of its fingers.
    for _ in 0..GRADES {
        let old = edges.clone();
        for (tube, own) in edges.iter_mut().enumerate() {
            let is_short = slices[tube]
                .last()
                .is_some_and(|(long, _)| *long < SHORT_TUBE * sizes[tube]);
            let ends = limbs.tubes[tube].ends;
            let beside = limbs.tubes.iter().zip(&old).filter(|(other, edge)| {
                is_short && **edge > 0.0 && other.ends.iter().any(|end| ends.contains(end))
            });
            *own = beside.fold(*own, |own, (_, edge)| own.min(GRADE * edge));
        }
    }
    let wanted: Vec<f32> = sizes
        .iter()
        .zip(&edges)
        .map(|(size, edge)| (size / edge.max(1e-9)).clamp(AROUND[0] as f32, AROUND[1] as f32))
        .collect();
    // Loops in the middle have a quarter on each side of both of its lines.
    let step = |tube: usize| if is_middle(tube) { 4 } else { 2 };
    let least = |tube: usize| if is_middle(tube) { 8 } else { AROUND[0] };
    let forks: Vec<Fork> = (0..limbs.ends.len())
        .filter(|end| limbs.ends[*end].kind != Kind::Tip)
        .filter_map(|end| match sides.map(|sides| sides.meets(limbs, end)) {
            None | Some(Meets::Aside) => Some(Fork::new(limbs, end)),
            Some(Meets::Middle) => sides.map(|sides| sides.fork(limbs, end)),
            Some(Meets::Nowhere) => None,
        })
        .collect::<Result<_, _>>()?;
    let used: Vec<usize> = (0..count)
        .filter(|tube| !slices[*tube].is_empty())
        .collect();
    // Short stretches between two forks matter less than long limbs.
    let long = |tube: usize| slices[tube].last().map_or(0.0, |(long, _)| *long);
    let weight = |tube: usize| (long(tube) / edge).clamp(0.3, 6.0);
    let stray = |tube: usize, count: i32| weight(tube) * (count as f32 / wanted[tube]).ln().powi(2);
    // Limbs that are alike should look alike, even if the creature is lopsided elsewhere.
    let mut alike: Vec<[usize; 2]> = Vec::new();
    if sides.is_none() {
        for (i, a) in used.iter().enumerate() {
            for b in &used[i + 1..] {
                let is_near = |x: f32, y: f32| (x / y).ln().abs() < 0.08;
                if is_near(wanted[*a], wanted[*b]) && is_near(long(*a), long(*b)) {
                    alike.push([*a, *b]);
                }
            }
        }
    }
    let unlike = |pair: &[usize; 2], counts: &[i32]| {
        let [a, b] = pair.map(|tube| f64::from(counts[tube]));
        2.0 * (a / b).ln().abs()
    };
    let strain = |fork: &Fork, counts: &[i32]| {
        100.0 * f64::from(fork.misfit(counts)) + f64::from(CRAMPED * fork.cramped(counts) as f32)
    };
    // What fits is found by small changes for the better, from different starts. That can
    // get stuck, and then one of the others goes further.
    // Limbs next to each other often can only change together.
    let mut groups: Vec<Vec<usize>> = used.iter().map(|tube| vec![*tube]).collect();
    groups.extend(alike.iter().map(|pair| pair.to_vec()));
    for fork in &forks {
        let [a, b, c] = fork.tubes;
        groups.extend([vec![a, b], vec![a, c], vec![b, c], vec![a, b, c]]);
    }
    for (i, one) in forks.iter().enumerate() {
        for other in &forks[i + 1..] {
            if one.tubes.iter().any(|tube| other.tubes.contains(tube)) {
                let both = [one.tubes, other.tubes].concat();
                let pairs = both.iter().flat_map(|a| both.iter().map(|b| vec![*a, *b]));
                groups.extend(pairs.filter(|pair| pair[0] < pair[1]));
                groups.push(both);
            }
        }
    }
    for group in &mut groups {
        group.sort_unstable();
        group.dedup();
    }
    groups.sort_unstable();
    groups.dedup();
    // What a change of these limbs has an effect on. With many limbs that is little of it all.
    let touched: Vec<(Vec<&[usize; 2]>, Vec<&Fork>)> = groups
        .iter()
        .map(|group| {
            let is_in = |tube: &usize| group.contains(tube);
            let pairs = alike.iter().filter(|pair| pair.iter().any(is_in));
            let near = forks.iter().filter(|fork| fork.tubes.iter().any(is_in));
            (pairs.collect(), near.collect())
        })
        .collect();
    let part = |which: usize, counts: &[i32]| -> f64 {
        let (pairs, forks) = &touched[which];
        let own = groups[which].iter();
        let own: f64 = own.map(|tube| f64::from(stray(*tube, counts[*tube]))).sum();
        let pairs: f64 = pairs.iter().map(|pair| unlike(pair, counts)).sum();
        let forks: f64 = forks.iter().map(|fork| strain(fork, counts)).sum();
        own + pairs + forks
    };
    let cost = |counts: &[i32]| -> f64 {
        let own = used.iter();
        let own: f64 = own.map(|tube| f64::from(stray(*tube, counts[*tube]))).sum();
        let pairs: f64 = alike.iter().map(|pair| unlike(pair, counts)).sum();
        let forks: f64 = forks.iter().map(|fork| strain(fork, counts)).sum();
        own + pairs + forks
    };
    let improve = |mut counts: Vec<i32>| {
        loop {
            let tries = (0..groups.len()).flat_map(|which| [(which, -1), (which, 1)]);
            let mut best: Option<(f64, usize, i32)> = None;
            for (which, way) in tries {
                let group = &groups[which];
                let change = |counts: &mut [i32], way: i32| {
                    for tube in group {
                        counts[*tube] += way * step(*tube);
                    }
                };
                let before = part(which, &counts);
                change(&mut counts, way);
                if group.iter().all(|tube| counts[*tube] >= least(*tube)) {
                    let better = part(which, &counts) - before;
                    if best.is_none_or(|(least, ..)| better < least) {
                        best = Some((better, which, way));
                    }
                }
                change(&mut counts, -way);
            }
            match best {
                Some((better, which, way)) if better < -1e-4 => {
                    for tube in &groups[which] {
                        counts[*tube] += way * step(*tube);
                    }
                }
                _ => return (cost(&counts), counts),
            }
        }
    };
    let near = |tube: usize, count: f32| {
        let step = step(tube);
        ((count / step as f32).round() as i32 * step).max(least(tube))
    };
    let most = wanted.iter().copied().fold(0.0, f32::max);
    let start = |of: &dyn Fn(usize) -> f32| (0..count).map(|tube| near(tube, of(tube))).collect();
    let starts: [Vec<i32>; 3] = [
        start(&|tube| wanted[tube]),
        start(&|_| 0.0),
        start(&|_| most),
    ];
    let found = starts.into_iter().map(improve);
    let best = found.min_by(|a, b| a.0.total_cmp(&b.0));
    let (_, counts) = best.expect("three starts");
    if forks.iter().any(|fork| fork.misfit(&counts) > 0) {
        return Err("its limbs are too crowded".into());
    }
    Ok(counts)
}

/// Three tubes that meet, and how their loops have to fit together.
pub(crate) struct Fork {
    /// The one that splits, and what it splits into.
    pub tubes: [usize; 3],
    pub way: Way,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Way {
    /// All are on one side.
    Free,
    /// One in the middle splits into one on the left, which is given twice, and its twin.
    Twins,
    /// All are in the middle.
    Middle,
    /// The first and the last are in the middle. The other one is on the left, and its twin
    /// leaves the middle at the same height.
    Both,
}

impl Fork {
    fn new(limbs: &Limbs, end: usize) -> Result<Self, String> {
        let is_split = limbs.ends[end].kind == Kind::Split;
        let (low, high) = if is_split { (0, 1) } else { (1, 0) };
        let at = |side: usize| {
            let tubes = 0..limbs.tubes.len();
            tubes
                .filter(move |t| limbs.tubes[*t].ends[side] == end)
                .collect::<Vec<_>>()
        };
        let tubes = [at(high), at(low)].concat().try_into();
        Ok(Self {
            tubes: tubes.map_err(|_| "a fork is not of three limbs")?,
            way: Way::Free,
        })
    }

    /// How many of the limbs that part have only one edge around their outer side. It would go
    /// straight through the flesh there, and pinch off a thin toe.
    fn cramped(&self, counts: &[i32]) -> i32 {
        let [x, a, b] = self.tubes.map(|tube| counts[tube]);
        let is_one = |edges: i32| i32::from(edges < 2);
        match self.way {
            Way::Free => is_one((x + a - b) / 2) + is_one((x + b - a) / 2),
            Way::Both => is_one(a - (a + b / 2 - x / 2) / 2),
            Way::Twins | Way::Middle => 0,
        }
    }

    /// 0 if these numbers of edges fit together, and more the less they do.
    fn misfit(&self, counts: &[i32]) -> i32 {
        let [x, a, b] = self.tubes.map(|tube| counts[tube]);
        let short = |least: i32, of: i32| (least - of).max(0);
        match self.way {
            // None may have more than the other two together, less the seam.
            Way::Free => short(2 * x.max(a).max(b) + 2, x + a + b),
            Way::Twins => short(x / 2 + 1, a),
            Way::Middle => {
                let rise = (a + b - x) / 4;
                short(1, rise) + short(1, a / 2 - rise) + short(1, b / 2 - rise)
            }
            Way::Both => {
                let seam = (a + b / 2 - x / 2) / 2;
                let near = a - seam;
                short(1, seam) + short(1, near) + short(2, x / 2 - near)
            }
        }
    }
}

impl Mesh {
    /// The point of the surface that is furthest from this mesh, and how far it is.
    fn farthest(&self, dense: &Dense) -> (u32, f32) {
        let middles = self
            .quads
            .iter()
            .map(|q| q.map(|i| self.points[i as usize]));
        let middles = middles.map(|corners| corners.iter().sum::<Vec3>() * 0.25);
        let places: Vec<Vec3> = middles.chain(self.points.iter().copied()).collect();
        let away = dense.points.par_iter().map(|p| {
            let squares = places.iter().map(|q| q.distance_squared(*p));
            squares.fold(f32::INFINITY, f32::min)
        });
        let farthest = away.enumerate().max_by(|a, b| a.1.total_cmp(&b.1));
        farthest.map_or((0, 0.0), |(i, square)| (i as u32, square.sqrt()))
    }

    /// The points that must not be moved.
    pub(crate) fn held(&self) -> impl Iterator<Item = u32> {
        let lids = self.lids.iter().map(|lid| lid.point);
        let lips = self.lips.iter().map(|lip| lip.point);
        self.fixed.iter().copied().chain(lids).chain(lips)
    }

    /// Which points are on lips or in a mouth.
    pub(crate) fn lips(&self) -> Vec<bool> {
        let mut is_lip = vec![false; self.points.len()];
        for lip in &self.lips {
            is_lip[lip.point as usize] = true;
        }
        is_lip
    }

    /// Cuts every quad in four.
    pub(crate) fn cut(&self) -> Self {
        let mut points = self.points.clone();
        let mut middles = HashMap::default();
        let mut quads = Vec::with_capacity(self.quads.len() * 4);
        for quad in &self.quads {
            let corners = quad.map(|i| self.points[i as usize]);
            let sides: [u32; 4] = std::array::from_fn(|k| {
                let (a, b) = (quad[k], quad[(k + 1) % 4]);
                *middles.entry((a.min(b), a.max(b))).or_insert_with(|| {
                    points.push(self.points[a as usize].midpoint(self.points[b as usize]));
                    points.len() as u32 - 1
                })
            });
            points.push(corners.iter().sum::<Vec3>() * 0.25);
            let center = points.len() as u32 - 1;
            for k in 0..4 {
                quads.push([quad[k], sides[k], center, sides[(k + 3) % 4]]);
            }
        }
        let lids = lids::cut(&self.lids, &middles, &self.quads, |i| quads[4 * i][2]);
        let lips = lips::cut(&self.lips, &middles, &self.quads, |i| quads[4 * i][2]);
        let mut twin = self.twin.clone();
        if !twin.is_empty() {
            let twin_of = |quad: &[u32; 4]| quad.map(|i| self.twin[i as usize]);
            let mut centers = HashMap::default();
            for (i, quad) in self.quads.iter().enumerate() {
                let mut corners = *quad;
                corners.sort_unstable();
                centers.insert(corners, quads[4 * i][2]);
            }
            twin.resize(points.len(), 0);
            for ((a, b), middle) in &middles {
                let [a, b] = [a, b].map(|i| self.twin[*i as usize]);
                twin[*middle as usize] = middles[&(a.min(b), a.max(b))];
            }
            for (i, quad) in self.quads.iter().enumerate() {
                let mut corners = twin_of(quad);
                corners.sort_unstable();
                twin[quads[4 * i][2] as usize] = centers[&corners];
            }
        }
        Self {
            points,
            quads,
            twin,
            fixed: self.fixed.clone(),
            lids,
            lips,
            middle: self.middle,
            flats: Vec::new(),
            rims: self.rims.clone(),
            hung: self.hung.clone(),
        }
    }

    /// Makes both sides the same, after the left one.
    fn even_out(&mut self) {
        for i in 0..self.twin.len() {
            let twin = self.twin[i] as usize;
            if twin == i {
                self.points[i].x = self.middle;
            } else if self.points[i].x >= self.middle && twin > i {
                self.points[twin] = across(self.middle, self.points[i]);
            } else if twin > i {
                self.points[i] = across(self.middle, self.points[twin]);
            }
        }
    }

    /// How many of these points stick out of the mesh by more than `far`. It goes straight over
    /// narrow forks, so those down in there don't count.
    fn gaps(&self, points: &[Vec3], far: f32) -> usize {
        let middles = self.quads.iter().map(|quad| {
            let [a, b, c, d] = quad.map(|i| self.points[i as usize]);
            (0.25 * (a + b + c + d), (c - a).cross(d - b))
        });
        let middles: Vec<_> = middles.collect();
        let is_gone = |p: &&Vec3| {
            let away = |(middle, _): &&(Vec3, Vec3)| middle.distance_squared(**p);
            let nearest = middles.iter().min_by(|a, b| away(a).total_cmp(&away(b)));
            nearest.is_some_and(|(middle, out)| {
                (**p - *middle).dot(out.normalize_or_zero()) > far
                    && self.points.iter().all(|q| q.distance(**p) > far)
            })
        };
        points.par_iter().filter(is_gone).count()
    }

    /// Those of the points that are further than `far` from every quad.
    fn bare(&self, points: &[Vec3], far: f32) -> Vec<Vec3> {
        const SIDE: usize = 5;
        let cube = |p: Vec3| (p / far).floor().as_ivec3();
        let mut near: HashMap<IVec3, Vec<Vec3>> = HashMap::default();
        for quad in &self.quads {
            let [a, b, c, d] = quad.map(|i| self.points[i as usize]);
            for k in 0..SIDE * SIDE {
                let [u, v] = [k % SIDE, k / SIDE].map(|i| i as f32 / (SIDE - 1) as f32);
                let p = a.lerp(b, u).lerp(d.lerp(c, u), v);
                near.entry(cube(p)).or_default().push(p);
            }
        }
        let is_bare = |p: &&Vec3| {
            let middle = cube(**p);
            !(0..27).any(|i| {
                let step = IVec3::new(i % 3, i / 3 % 3, i / 9) - 1;
                let all = near.get(&(middle + step));
                all.is_some_and(|all| all.iter().any(|q| q.distance_squared(**p) < far * far))
            })
        };
        points.par_iter().filter(is_bare).copied().collect()
    }

    /// How many quads face away from what is out there.
    fn folded(&self, surface: Surface) -> usize {
        let quads = self.quads.par_iter();
        quads.filter(|quad| self.is_folded(surface, quad)).count()
    }

    pub(crate) fn is_folded(&self, surface: Surface, quad: &[u32; 4]) -> bool {
        let [a, b, c, d] = quad.map(|i| self.points[i as usize]);
        let out = surface.gradient(0.25 * (a + b + c + d));
        (c - a).cross(d - b).normalize_or_zero().dot(out) < 0.2
    }

    pub(crate) fn append(&mut self, other: &Self) {
        let first = self.points.len() as u32;
        self.points.extend(&other.points);
        let quads = other.quads.iter().map(|quad| quad.map(|i| i + first));
        self.quads.extend(quads);
        self.fixed.extend(other.fixed.iter().map(|i| i + first));
        self.twin.extend(other.twin.iter().map(|i| i + first));
        self.rims.extend(other.rims.iter().map(|i| i + first));
        self.hung.extend(other.hung.iter().map(|hung| Hung {
            point: hung.point + first,
            ..*hung
        }));
    }

    /// The same on the other side.
    fn mirrored(&self, middle: f32) -> Self {
        Self {
            points: self.points.iter().map(|p| across(middle, *p)).collect(),
            quads: self
                .quads
                .iter()
                .map(|[a, b, c, d]| [*a, *d, *c, *b])
                .collect(),
            fixed: self.fixed.clone(),
            ..Self::default()
        }
    }

    /// Adds the right half to a left one. They share the points that are right in the middle.
    fn add_other_side(&mut self, middle: f32) {
        let mut twin: Vec<u32> = (0..self.points.len() as u32).collect();
        for i in 0..twin.len() {
            if self.points[i].x != middle {
                twin[i] = self.points.len() as u32;
                self.points.push(across(middle, self.points[i]));
            }
        }
        let twins = |quad: &[u32; 4]| quad.map(|i| twin[i as usize]);
        let other: Vec<_> = self
            .quads
            .iter()
            .map(|quad| {
                let [a, b, c, d] = twins(quad);
                [a, d, c, b]
            })
            .collect();
        self.quads.extend(other);
        let other: Vec<_> = self.fixed.iter().map(|i| twin[*i as usize]).collect();
        self.fixed.extend(other);
        for i in 0..twin.len() {
            if twin[i] as usize != i {
                twin.push(i as u32);
            }
        }
        self.twin = twin;
    }

    /// 1 if a quad has only right angles, 0 if a corner is flat, less if it is folded
    /// over. `normals` are those of the surface, one for each point.
    fn squareness(&self, quad: usize, normals: &[Vec3]) -> f32 {
        let at = |i: usize| (self.points[i], normals[i]);
        self.squareness_with(quad, &at)
    }

    /// The same with points and normals that are not in the mesh yet.
    fn squareness_with(&self, quad: usize, at: &impl Fn(usize) -> (Vec3, Vec3)) -> f32 {
        let quad = self.quads[quad].map(|i| at(i as usize));
        let corners = (0..4).map(|k| {
            let [before, (p, normal), after] = [k + 3, k, k + 1].map(|k| quad[k % 4]);
            let (next, last) = (after.0 - p, before.0 - p);
            let turn = next.normalize_or_zero().cross(last.normalize_or_zero());
            turn.dot(normal)
        });
        let worst = corners.fold(1.0, f32::min);
        // Slivers count as bad too.
        let place = |k: usize| quad[k % 4].0;
        let sides: [f32; 4] = std::array::from_fn(|k| place(k).distance(place(k + 1)));
        let [short, long] = [
            sides.iter().copied().fold(f32::INFINITY, f32::min),
            sides.iter().copied().fold(1e-9, f32::max),
        ];
        if worst > 0.0 {
            worst * (4.0 * short / long).min(1.0)
        } else {
            worst
        }
    }

    /// Points that stand out from a plate by more than `least`, and more than all around
    /// them. The highest comes first.
    fn peaks(&self, plate: &PosedPlate, least: f32) -> Vec<Vec3> {
        let heights = self.points.iter().map(|p| plate.distance(*p));
        let heights: Vec<f32> = heights.collect();
        let near = self.neighbors();
        let is_peak = |i: &usize| {
            let below = near[*i].iter().all(|n| heights[*n as usize] <= heights[*i]);
            heights[*i] > least && below
        };
        let mut peaks: Vec<usize> = (0..heights.len()).filter(is_peak).collect();
        peaks.sort_by(|a, b| heights[*b].total_cmp(&heights[*a]));
        peaks.into_iter().map(|i| self.points[i]).collect()
    }

    /// Those of the `peaks` that are far enough apart for this mesh to show each of them.
    fn apart(&self, peaks: &[Vec3]) -> Vec<Vec3> {
        let gap = 1.5 * (self.area() / self.quads.len().max(1) as f32).sqrt();
        let mut shown: Vec<Vec3> = Vec::new();
        for peak in peaks {
            if shown.iter().all(|other| other.distance(*peak) > gap) {
                shown.push(*peak);
            }
        }
        shown
    }

    pub(crate) fn area(&self) -> f32 {
        let quads = self.quads.iter().map(|quad| {
            let [a, b, c, d] = quad.map(|i| self.points[i as usize]);
            0.5 * (c - a).cross(d - b).length()
        });
        quads.sum()
    }

    /// Which way is out at each point, by the quads around it.
    pub(crate) fn normals(&self) -> Vec<Vec3> {
        let mut normals = vec![Vec3::ZERO; self.points.len()];
        for quad in &self.quads {
            let [a, b, c, d] = quad.map(|i| self.points[i as usize]);
            let out = (c - a).cross(d - b);
            quad.iter().for_each(|i| normals[*i as usize] += out);
        }
        let units = normals.into_iter().map(|out| out.normalize_or(Vec3::Y));
        units.collect()
    }

    pub(crate) fn neighbors(&self) -> Vec<Vec<u32>> {
        let mut near = vec![Vec::new(); self.points.len()];
        for quad in &self.quads {
            for k in 0..4 {
                near[quad[k] as usize].push(quad[(k + 1) % 4]);
            }
        }
        near
    }
}

/// Moves a point, and its twin with it. A point in the middle stays there.
fn put(mesh: &mut Mesh, normals: &mut [Vec3], i: usize, mut p: Vec3, mut normal: Vec3) {
    if let Some(twin) = mesh.twin.get(i).map(|twin| *twin as usize) {
        if twin == i {
            p.x = mesh.middle;
            normal.x = 0.0;
        } else {
            mesh.points[twin] = across(mesh.middle, p);
            normals[twin] = Vec3::new(-normal.x, normal.y, normal.z);
        }
    }
    (mesh.points[i], normals[i]) = (p, normal);
}

/// How fast edges that go through the air slide to where the flesh meets, and how far in one
/// step, relative to the shortest edge there. Larger steps crumple toes.
const DOWN: f32 = 1.5;
const SMALL_STEP: f32 = 0.3;
/// How many rings of quads around them get more time too.
const FOLLOW: usize = 6;

/// How much more a neighbor pulls where the skin turns by a right angle from point to point.
const GATHER: f32 = 6.0;
/// How far from a head that goes, relative to its length. By there it has faded out. Ears and
/// lips have thin rims that are looked at closely. Elsewhere all quads are needed for the shape.
const NEAR_HEAD: f32 = 0.4;

/// Evens out a mesh along the surface. The points closest to the `tips` are put right on
/// them and stay there, which keeps claws sharp.
fn ease(surface: Surface, mesh: &mut Mesh, tips: &[Vec3], rounds: usize) {
    let near = mesh.neighbors();
    let mesh_twin = mesh.twin.clone();
    let mut free = vec![true; near.len()];
    let is_lip = mesh.lips();
    let close = 1e-3 * surface.bounds().1;
    let outs = mesh.normals();
    let reach = (0..near.len()).map(|i| {
        let around = near[i].iter().map(|n| mesh.points[*n as usize]);
        let away = around.map(|n| n.distance(mesh.points[i]));
        2.0 * away.fold(0.0, f32::max)
    });
    let reach: Vec<f32> = reach.collect();
    let points = mesh.points.par_iter_mut().zip(outs.par_iter().zip(&reach));
    points
        .zip(&is_lip)
        .filter(|(_, is_lip)| !**is_lip)
        .for_each(|((p, (out, far)), _)| *p = surface.surfaced(*p, *out, *far));
    lids::place(surface, mesh);
    lips::place(surface, mesh);
    for i in mesh.held() {
        free[i as usize] = false;
    }
    for tip in tips {
        let away = |i: &usize| mesh.points[*i].distance_squared(*tip);
        let closest = (0..near.len()).min_by(|a, b| away(a).total_cmp(&away(b)));
        if let Some(i) = closest {
            mesh.points[i] = surface.settle(*tip);
            free[i] = false;
        }
    }
    let mut faces = vec![Vec::new(); near.len()];
    for (i, quad) in mesh.quads.iter().enumerate() {
        quad.iter()
            .for_each(|corner| faces[*corner as usize].push(i));
    }
    let normal = |p: Vec3| surface.gradient(p).normalize_or_zero();
    mesh.even_out();
    let mut normals: Vec<Vec3> = mesh.points.par_iter().map(|p| normal(*p)).collect();
    // The other side does the same, so it only has to be told.
    let leads = |i: usize| mesh_twin.get(i).is_none_or(|twin| i <= *twin as usize);

    // Between two fingers an edge can go through the air from one to the other, too far out.
    let gap = |p: Vec3, q: Vec3| surface.air_between(p, q);
    let through_air = |points: &[Vec3], near: &[u32], p: Vec3| {
        let gaps = near.iter().map(|n| gap(p, points[*n as usize]));
        gaps.map(|gap| gap.max(0.0)).sum::<f32>()
    };
    let spans: Vec<Vec<u32>> = (0..near.len())
        .into_par_iter()
        .map(|i| {
            let p = mesh.points[i];
            let is_span = |n: &&u32| gap(p, mesh.points[**n as usize]) > 0.0;
            near[i].iter().filter(is_span).copied().collect()
        })
        .collect();

    // It takes longer to get down there than to even out the rest, and the skin around has to
    // follow.
    let mut is_deep: Vec<bool> = spans.iter().map(|spans| !spans.is_empty()).collect();
    let more = if is_deep.contains(&true) { rounds } else { 0 };
    for _ in 0..FOLLOW {
        let grown = near.iter().zip(&is_deep);
        is_deep = grown
            .map(|(near, is)| *is || near.iter().any(|n| is_deep[*n as usize]))
            .collect();
    }

    let heads = surface.field().map_or(&[][..], |field| field.heads());
    let gather = mesh.points.par_iter().map(|p| {
        let near = heads.iter().map(|head| {
            let away = head.distance(*p).value / (NEAR_HEAD * head.posed.length);
            (2.0 - 2.0 * away).clamp(0.0, 1.0)
        });
        GATHER * near.fold(0.0, f32::max)
    });
    let gather: Vec<f32> = gather.collect();

    for round in 0..rounds + more {
        // Points gather where the skin bends a lot. If they were spread evenly, quads would lie
        // across a sharp rim at random, with some of its points in front of it and some behind.
        let bent = near.par_iter().zip(&normals).zip(&gather);
        let bent = bent.map(|((near, own), gather)| {
            let turned = near.iter().map(|n| 1.0 - own.dot(normals[*n as usize]));
            1.0 + gather * turned.sum::<f32>() / near.len().max(1) as f32
        });
        let bent: Vec<f32> = bent.collect();
        let old = &mesh.points;
        let moved: Vec<Option<(Vec3, Vec3, bool)>> = (0..old.len())
            .into_par_iter()
            .map(|i| {
                let p = old[i];
                // The way to each neighbor over the surface, and not through the flesh. The
                // shortcut would pull thin limbs with few edges around them together.
                let ways = near[i].iter().map(|n| {
                    let way = old[*n as usize] - p;
                    let way =
                        way.reject_from_normalized(normals[i]).normalize_or_zero() * way.length();
                    way * bent[*n as usize]
                });
                let total = near[i].iter().map(|n| bent[*n as usize]).sum::<f32>();
                let way = ways.sum::<Vec3>() / total;
                if !free[i] || !leads(i) || (round >= rounds && !is_deep[i]) {
                    return None;
                }
                // Down to where they meet, which is the way that the air gets thinner.
                let down = spans[i].iter().map(|n| {
                    let q = old[*n as usize];
                    let wide = gap(p, q).max(0.0);
                    let facing = -normals[*n as usize].reject_from_normalized(normals[i]);
                    facing.normalize_or_zero() * wide
                });
                let down = down.sum::<Vec3>() / spans[i].len().max(1) as f32;
                let edges = near[i].iter().map(|n| old[*n as usize].distance(p));
                let shortest = edges.fold(f32::INFINITY, f32::min);
                let down = (down * DOWN).clamp_length_max(SMALL_STEP * shortest);
                let moved = {
                    let mut p = p + way * 0.5 + down;
                    for _ in 0..3 {
                        let away = surface.distance(p);
                        if away.abs() < 1e-5 {
                            break;
                        }
                        p -= normals[i] * away;
                    }
                    if surface.distance(p).abs() > close {
                        p = surface.surfaced(p, normals[i], reach[i]);
                        if surface.distance(p).abs() > close {
                            return None;
                        }
                    }
                    let normal = if round % 3 == 2 {
                        normal(p)
                    } else {
                        normals[i]
                    };
                    (p, normal)
                };
                // Where fingers part, the skin has no one normal, and points would slip from
                // there out along one of them.
                let air = through_air(old, &near[i], moved.0);
                let was = through_air(old, &near[i], p);
                if air > 0.0 && air > was {
                    return None;
                }
                Some((moved.0, moved.1, air < 0.9 * was))
            })
            .collect();
        for (i, moved) in moved.into_iter().enumerate() {
            let Some((p, normal, is_down)) = moved else {
                continue;
            };
            let worst = |mesh: &Mesh, normals: &[Vec3]| {
                let squareness = faces[i].iter().map(|quad| mesh.squareness(*quad, normals));
                squareness.fold(1.0, f32::min)
            };
            let was = worst(mesh, &normals);
            let old = (mesh.points[i], normals[i]);
            put(mesh, &mut normals, i, p, normal);
            // No step may spoil a quad. A loop could slip off its limb otherwise.
            if !is_down && worst(mesh, &normals) < was.min(SQUARE_ENOUGH) {
                put(mesh, &mut normals, i, old.0, old.1);
            }
        }
    }

    // What is still folded over sits in sharp creases. There, points look around for a
    // better place.
    for round in 0..UNFOLD {
        let reach = 0.3 * 0.8f32.powi(round);
        let points = (0..near.len()).into_par_iter();
        let better = points.filter(|i| free[*i] && leads(*i)).filter_map(|i| {
            let mirrored = |p: Vec3| across(mesh.middle, p);
            let twin = mesh_twin.get(i).map(|twin| *twin as usize);
            let worst = |own: Vec3, normal: Vec3| {
                let at = |k: usize| {
                    if k == i {
                        (own, normal)
                    } else if twin == Some(k) {
                        (mirrored(own), normal * Vec3::new(-1.0, 1.0, 1.0))
                    } else {
                        (mesh.points[k], normals[k])
                    }
                };
                let squareness = faces[i].iter().map(|quad| mesh.squareness_with(*quad, &at));
                squareness.fold(1.0, f32::min)
            };
            let (from, up) = (mesh.points[i], normals[i]);
            let was = worst(from, up);
            if was > 0.2 {
                return None;
            }
            let away = near[i]
                .iter()
                .map(|n| mesh.points[*n as usize].distance(from));
            let step = reach * away.sum::<f32>() / near[i].len() as f32;
            let across = up.any_orthonormal_vector();
            let air_at = |i: usize, p: Vec3| through_air(&mesh.points, &near[i], p);
            let places = (0..8).map(|k| {
                let (sin, cos) = (k as f32 * TAU / 8.0).sin_cos();
                let way = across * cos + up.cross(across) * sin;
                let mut p = surface.surfaced(from + way * step, up, 2.0 * step);
                if twin == Some(i) {
                    p.x = mesh.middle;
                }
                let up = normal(p);
                if surface.distance(p).abs() > close || (air_at(i, p) > air_at(i, from)) {
                    return (-1.0, p, up);
                }
                (worst(p, up), p, up)
            });
            let best = places.max_by(|a, b| a.0.total_cmp(&b.0))?;
            (best.0 > was).then_some((i, best))
        });
        let better: Vec<_> = better.collect();
        // Points next to each other may both have moved, which can be worse.
        for (i, (_, p, up)) in better {
            let worst = |mesh: &Mesh, normals: &[Vec3]| {
                let squareness = faces[i].iter().map(|quad| mesh.squareness(*quad, normals));
                squareness.fold(1.0, f32::min)
            };
            let (was, old) = (worst(mesh, &normals), (mesh.points[i], normals[i]));
            put(mesh, &mut normals, i, p, up);
            if worst(mesh, &normals) <= was {
                put(mesh, &mut normals, i, old.0, old.1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use flesh_kernel::{Armature, Joint};

    use super::*;

    #[test]
    fn a_limb_that_got_lost_is_noticed() {
        let joint = |p: [f32; 3], radius| Joint::new(Vec3::from(p), radius, 0.01);
        let mut body = Armature::new("body", joint([0.0; 3], 0.1));
        body.sprout(Armature::ROOT, None, "nose", joint([0.0, 0.05, 0.3], 0.03));
        body.sprout(Armature::ROOT, None, "toe", joint([0.3, 0.0, 0.0], 0.03));
        let field = body.compile().unwrap();
        let surface = Surface::skin(&field);
        let density = Density {
            edge: 0.05,
            cuts: 2,
        };
        let mut mesh = mesh(surface, density).unwrap().remove(0);
        assert_eq!(missing(surface, &mesh), [""; 0]);
        // Without its toe.
        mesh.points.retain(|p| p.x < 0.2);
        assert_eq!(missing(surface, &mesh), ["toe"]);
    }
}
