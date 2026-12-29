//! Hair and feathers as flat strips with a picture on them, for files.

use std::collections::BTreeMap;

use flesh_kernel::{Field, Mat3, Quat, Scar, Vec2, Vec3};
use rayon::prelude::*;

pub use crate::hair_picture::HairPicture;
use crate::{
    hair::{Lock, out_of},
    hair_picture::{Place, Tile, paint},
    studio::hung_feathers,
};

/// How many quads all hair gets in each version, from the finest to the lightest.
pub const BUDGETS: [usize; 3] = [15_000, 6_000, 2_000];
/// How many quads each feather is long in each of them.
const FEATHER_STEPS: [usize; 3] = [6, 3, 1];
/// How many feathers go with one bone.
const PANEL: usize = 3;
/// The most kinds of hair that get a picture of their own, and the same for feathers.
const KINDS: usize = 12;
/// How far a lock turns before it takes one more quad.
const BEND: f32 = 0.35;
const MOST_STEPS: usize = 12;
/// The most strips through one lock.
const CROSSED: usize = 3;
/// A feather looser than this gets a second strip across.
const LOOSE: f32 = 0.45;

/// Everything on a creature that is hair or feathers.
#[derive(Clone, Debug, Default)]
pub struct Growth {
    pub strips: Vec<Strips>,
    /// What all of them show, in one set.
    pub pictures: Vec<HairPicture>,
}

/// A lock with what it is on.
struct Rooted<'a> {
    lock: Lock,
    root: Vec3,
    /// Away from the body.
    out: Vec3,
    bone: &'a str,
}

/// Some feathers next to each other that move as one.
struct PanelOf {
    bone: StripBone,
    feathers: Vec<Lock>,
}

/// Turns all hair and feathers into strips. `flesh` is the creature at rest. There is a version
/// for each of the `budgets`, and `side` is how many pixels the pictures have along each side.
pub fn strips(flesh: &Field, strokes: &[Vec<Scar>], budgets: [usize; 3], side: usize) -> Growth {
    let all: Vec<_> = strokes
        .iter()
        .enumerate()
        .flat_map(|(i, stroke)| stroke.iter().enumerate().map(move |(j, scar)| (i, j, scar)))
        .collect();
    let locks: Vec<_> = all
        .par_iter()
        .filter_map(|(i, j, scar)| rooted(flesh, scar, (2 * i + j) as u32))
        .collect();
    let panels = panels(flesh, strokes);
    let feathers: Vec<_> = panels.iter().flat_map(|panel| &panel.feathers).collect();
    if locks.is_empty() && feathers.is_empty() {
        return Growth::default();
    }

    let (hair_kinds, hair_kind) = kinds(&locks.iter().map(|lock| &lock.lock).collect::<Vec<_>>());
    let (vane_kinds, vane_kind) = kinds(&feathers);
    let tile = |lock: &Lock, is_wide| Tile {
        lock: lock.clone(),
        is_wide,
    };
    // Of each kind of hair there is one lock, and then several together.
    let single = hair_kinds.iter().map(|i| (&locks[*i].lock, false));
    let wide = hair_kinds.iter().map(|i| (&locks[*i].lock, true));
    let vanes = vane_kinds.iter().map(|i| (feathers[*i], false));
    let tiles = single.chain(wide).chain(vanes);
    let tiles: Vec<_> = tiles.map(|(lock, is_wide)| tile(lock, is_wide)).collect();
    let (places, pictures) = paint(&tiles, side);
    let (hair_places, vane_places) = places.split_at(2 * hair_kinds.len());

    let mut strips = Vec::new();
    if !locks.is_empty() {
        let version = |budget: &usize| hair(&locks, &hair_kind, hair_places, *budget);
        strips.push(Strips {
            name: "hair".into(),
            bones: Vec::new(),
            versions: budgets.par_iter().map(version).collect(),
        });
    }
    if !panels.is_empty() {
        let version = |steps: &usize| plumage(&panels, &vane_kind, vane_places, *steps);
        strips.push(Strips {
            name: "feathers".into(),
            versions: FEATHER_STEPS.iter().map(version).collect(),
            bones: panels.into_iter().map(|panel| panel.bone).collect(),
        });
    }
    Growth { strips, pictures }
}

/// Where the bones of all feathers are in the pose of `flesh`, in the order that [`strips`] has
/// them.
pub fn feather_bones(flesh: &Field, strokes: &[Vec<Scar>]) -> Vec<StripBone> {
    let panels = panels(flesh, strokes).into_iter();
    panels.map(|panel| panel.bone).collect()
}

fn rooted<'a>(flesh: &Field, scar: &'a Scar, seed: u32) -> Option<Rooted<'a>> {
    scar.hair()?;
    let (_, fill) = scar.brush()?;
    let run = scar.run(flesh);
    if run.len() < 2 || scar.dose() <= 0.0 {
        return None;
    }
    let width = scar.dose() * scar.width();
    let lock = Lock::draped(flesh, &run, width, fill, scar.look(), seed);
    let anchors = scar.points().first()?.iter();
    let bone = anchors.max_by(|a, b| a.weight.total_cmp(&b.weight))?;
    Some(Rooted {
        out: out_of(flesh, run[0], 12.0 * width),
        lock,
        root: run[0],
        bone: &bone.bone,
    })
}

/// All rows of feathers, cut into pieces that move as one. A row that a slider hides keeps its
/// bones, so that all variants of a creature have the same ones.
fn panels(flesh: &Field, strokes: &[Vec<Scar>]) -> Vec<PanelOf> {
    let is_row = |stroke: &&(usize, &Vec<Scar>)| stroke.1.iter().any(|scar| scar.row().is_some());
    let rows: Vec<_> = strokes.iter().enumerate().collect();
    let rows = rows.iter().filter(is_row).enumerate();
    let sides = rows.flat_map(|(row, (stroke, scars))| {
        let sides = scars.iter().enumerate();
        sides.map(move |(side, scar)| (row, *stroke, side, scar))
    });
    let mut all = Vec::new();
    for (row, stroke, side, scar) in sides {
        let mut whole = scar.clone();
        whole.set_dose(1.0);
        let feathers = whole.plumes(flesh);
        let shown = hung_feathers(flesh, scar, (stroke, side));
        for (i, plumes) in feathers.chunks(PANEL).enumerate() {
            let middle = plumes[plumes.len() / 2];
            let way = middle.quill.way.normalize_or(Vec3::Y);
            let across = way.cross(middle.quill.flat);
            let across = across.normalize_or(way.any_orthonormal_vector());
            let turn = Mat3::from_cols(across, way, across.cross(way));
            let letter = ["a", "b"][side.min(1)];
            all.push(PanelOf {
                bone: StripBone {
                    name: format!("feathers_{}{letter}_{}", row + 1, i + 1),
                    root: middle.root,
                    turn: Quat::from_mat3(&turn).normalize(),
                },
                feathers: shown.iter().skip(PANEL * i).take(PANEL).cloned().collect(),
            });
        }
    }
    all
}

/// The locks that are typical, by number, and which of those each lock is the most like.
fn kinds(locks: &[&Lock]) -> (Vec<usize>, Vec<usize>) {
    let traits = |lock: &Lock| {
        let told = lock.told();
        let long: f32 = lock.points().windows(2).map(|p| p[0].0.distance(p[1].0)).sum();
        let slim = lock.points()[5].1 / long.max(1e-6);
        let mut traits = [0.0; 14];
        traits[0] = 0.2 * told[0].max(1.0).log2();
        traits[1] = 0.25 * slim.max(1e-3).log2();
        // The way it lies, how many waves there are, and colors as the eye tells them apart.
        traits[2..8].copy_from_slice(&[
            told[3],
            told[4] / 6.0,
            told[5],
            told[6],
            told[7],
            told[15],
        ]);
        for i in 0..6 {
            traits[8 + i] = 2.0 * told[8 + i].max(0.0).sqrt();
        }
        traits
    };
    let traits: Vec<_> = locks.iter().map(|lock| traits(lock)).collect();
    let mut alike = BTreeMap::<_, (usize, usize)>::new();
    for (i, traits) in traits.iter().enumerate() {
        let key = traits.map(|v| (3.0 * v).round() as i32);
        alike.entry(key).or_insert((i, 0)).1 += 1;
    }
    let mut typical: Vec<_> = alike.into_values().collect();
    typical.sort_by_key(|(first, count)| (std::cmp::Reverse(*count), *first));
    typical.truncate(KINDS);
    let typical: Vec<_> = typical.into_iter().map(|(first, _)| first).collect();
    let apart = |a: usize, b: usize| -> f32 {
        let pairs = traits[a].iter().zip(&traits[b]);
        pairs.map(|(a, b)| (a - b).powi(2)).sum()
    };
    let nearest = (0..locks.len()).map(|i| {
        let all = 0..typical.len();
        let least = all.min_by(|a, b| apart(i, typical[*a]).total_cmp(&apart(i, typical[*b])));
        least.unwrap_or(0)
    });
    let nearest = nearest.collect();
    (typical, nearest)
}

/// How many quads a lock wants along it, to go round its bends.
fn steps(lock: &Lock) -> usize {
    let ways: Vec<_> = lock
        .points()
        .windows(2)
        .map(|p| (p[1].0 - p[0].0).normalize_or_zero())
        .collect();
    let bend: f32 = ways.windows(2).map(|w| w[0].angle_between(w[1])).sum();
    let bend = if bend.is_finite() { bend } else { 0.0 };
    (1 + (bend / BEND) as usize).min(MOST_STEPS)
}

fn hair(locks: &[Rooted], kind: &[usize], places: &[Place], budget: usize) -> StripMesh {
    let want: Vec<_> = locks.iter().map(|lock| steps(&lock.lock)).collect();
    let mean = want.iter().sum::<usize>() as f32 / want.len() as f32;
    // With too many locks for that, those next to each other share a strip.
    let most = (budget as f32 / mean.clamp(1.0, 2.0)) as usize;
    let mut bunches = Vec::new();
    if most >= locks.len() {
        bunches.extend((0..locks.len()).map(|i| vec![i]));
    } else {
        let mut groups = BTreeMap::<_, Vec<usize>>::new();
        for (i, lock) in locks.iter().enumerate() {
            groups.entry((lock.bone, kind[i])).or_default().push(i);
        }
        for group in groups.into_values() {
            let share = (group.len() * most / locks.len()).max(1);
            split(locks, group, share, &mut bunches);
        }
    }
    let want = |bunch: &Vec<usize>| bunch.iter().map(|i| want[*i]).max().unwrap_or(1);
    let all: usize = bunches.iter().map(want).sum();
    let crossed = (budget / all).clamp(1, CROSSED);
    let less = (budget as f32 / all as f32).min(1.0);
    let mut mesh = StripMesh::default();
    for bunch in &bunches {
        let steps = ((want(bunch) as f32 * less) as usize).max(1);
        let kind = kind[bunch[0]];
        let place = match bunch.len() > 2 {
            true => places[places.len() / 2 + kind],
            false => places[kind],
        };
        let reach = places[kind].reach;
        lay(&mut mesh, locks, bunch, steps, crossed, place, reach);
    }
    mesh
}

/// Cuts locks into so many groups that are close together, by where they start and end.
fn split(locks: &[Rooted], mut group: Vec<usize>, count: usize, into: &mut Vec<Vec<usize>>) {
    if count < 2 || group.len() < 2 {
        into.push(group);
        return;
    }
    let place = |i: usize, axis: usize| match axis {
        0..3 => locks[i].root[axis],
        _ => locks[i].lock.points()[15].0[axis - 3],
    };
    let wide = |axis: &usize| {
        let all = group.iter().map(|i| place(*i, *axis));
        let (low, high) = all.fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), v| {
            (low.min(v), high.max(v))
        });
        high - low
    };
    let axis = (0..6).max_by(|a, b| wide(a).total_cmp(&wide(b)));
    let axis = axis.unwrap_or(0);
    group.sort_by(|a, b| place(*a, axis).total_cmp(&place(*b, axis)));
    let half = count / 2;
    let rest = group.split_off((group.len() * half / count).max(1));
    split(locks, group, half, into);
    split(locks, rest, count - half, into);
}

/// Adds the strips for some locks that go together.
fn lay(
    mesh: &mut StripMesh,
    locks: &[Rooted],
    bunch: &[usize],
    steps: usize,
    crossed: usize,
    place: Place,
    reach: f32,
) {
    let share = 1.0 / bunch.len() as f32;
    let mean = |of: &dyn Fn(&Rooted) -> Vec3| -> Vec3 {
        bunch.iter().map(|i| of(&locks[*i])).sum::<Vec3>() * share
    };
    let along = |lock: &Lock, t: f32| {
        let at = t * 15.0;
        let i = (at as usize).min(14);
        let ((a, thin), (b, thick)) = (lock.points()[i], lock.points()[i + 1]);
        let f = at - i as f32;
        (a.lerp(b, f), thin + (thick - thin) * f)
    };
    let center = |t: f32| mean(&|lock| along(&lock.lock, t).0);
    let out = mean(&|lock| lock.out).normalize_or(Vec3::Y);
    // One of them is where all of it is held.
    let middle = center(0.0);
    let away = |i: &usize| locks[*i].root.distance_squared(middle);
    let first = bunch.iter().min_by(|a, b| away(a).total_cmp(&away(b)));
    let first = *first.expect("a bunch has locks");
    let root = locks[first].root;

    let ahead = |t: f32| {
        let step = 0.5 / steps as f32;
        let way = center((t + step).min(1.0)) - center((t - step).max(0.0));
        way.normalize_or(out)
    };
    let start = ahead(0.0);
    let flat = |v: Vec3, way: Vec3| v - way * v.dot(way);
    // Locks next to each other tell which way the strip is wide. One alone lies flat on the skin
    // if it lies there at all, and else any way is as good.
    let far = bunch
        .iter()
        .map(|i| flat(locks[*i].root - middle, start))
        .max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()));
    let luck = (first as f32 * 2.399_963).rem_euclid(std::f32::consts::TAU);
    let lying = start.cross(out);
    let mut side = match far {
        Some(far) if bunch.len() > 1 && far.length() > 1e-6 => far,
        _ if lying.length() > 0.5 => lying,
        _ => Quat::from_axis_angle(start, luck) * start.any_orthonormal_vector(),
    }
    .normalize_or(start.any_orthonormal_vector());

    let rows: Vec<_> = (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let way = ahead(t);
            side = flat(side, way).normalize_or(way.any_orthonormal_vector());
            let thick = bunch.iter().map(|i| along(&locks[*i].lock, t).1).sum::<f32>() * share;
            (t, center(t), way, side, thick)
        })
        .collect();
    let flips = first.is_multiple_of(2);
    for card in 0..crossed {
        let angle = std::f32::consts::PI * card as f32 / crossed as f32;
        let rows = rows.iter().map(|(t, center, way, side, thick)| {
            let side = Quat::from_axis_angle(*way, angle) * *side;
            let spread = bunch.iter().map(|i| {
                let at = along(&locks[*i].lock, *t).0;
                (at - *center).dot(side).abs()
            });
            let half = spread.fold(0.0, f32::max) + reach * thick;
            // Lit like the skin under it, so that strips don't show where they cross.
            let face = way.cross(side);
            let face = if face.dot(out) < 0.0 { -face } else { face };
            let normal = (flat(out, *way) + 0.3 * face).normalize_or(face);
            Row {
                center: *center,
                side: side * half,
                normal,
                up: *t,
            }
        });
        let rows: Vec<_> = rows.collect();
        mesh.add(&rows, place, flips != (card == 1), Hold::Skin(root));
    }
}

fn plumage(panels: &[PanelOf], kind: &[usize], places: &[Place], steps: usize) -> StripMesh {
    let mut mesh = StripMesh::default();
    let mut number = 0;
    for (i, panel) in panels.iter().enumerate() {
        for feather in &panel.feathers {
            let place = places[kind[number]];
            number += 1;
            let across = feather.vane_side().unwrap_or(Vec3::X);
            let points = feather.points();
            let wide = points[0].1;
            let loose = 1.0 - feather.told()[15];
            for card in 0..1 + usize::from(loose > LOOSE) {
                let rows = (0..=steps).map(|i| {
                    let t = place.up * i as f32 / steps as f32;
                    let at = 15.0 * t;
                    let k = (at as usize).min(14);
                    let (a, b) = (points[k].0, points[k + 1].0);
                    let way = (b - a).normalize_or(Vec3::Y);
                    let side = (across - way * across.dot(way)).normalize_or(Vec3::X);
                    let flat = side.cross(way);
                    let [side, normal] = [[side, flat], [flat, -side]][card];
                    Row {
                        center: a + (b - a) * (at - k as f32),
                        side: side * (place.reach * wide),
                        normal,
                        up: i as f32 / steps as f32,
                    }
                });
                let rows: Vec<_> = rows.collect();
                mesh.add(&rows, place, false, Hold::Bone(i));
            }
        }
    }
    mesh
}

/// One end of a quad in a strip.
struct Row {
    center: Vec3,
    /// From the middle to the edge.
    side: Vec3,
    normal: Vec3,
    /// How far up the picture it is, from 0 to 1.
    up: f32,
}

impl StripMesh {
    fn add(&mut self, rows: &[Row], place: Place, flips: bool, hold: Hold) {
        let first = self.points.len() as u32;
        let [mut left, mut right] = [place.low.x, place.high.x];
        if flips {
            (left, right) = (right, left);
        }
        for row in rows {
            for side in [-row.side, row.side] {
                self.points.push(row.center + side);
                self.normals.push(row.normal);
                self.holds.push(hold);
            }
        }
        let up = |row: &Row| place.low.y + (place.high.y - place.low.y) * row.up;
        for (i, pair) in rows.windows(2).enumerate() {
            let at = first + 2 * i as u32;
            let [low, high] = [up(&pair[0]), up(&pair[1])];
            let mut quad = [at, at + 1, at + 3, at + 2];
            let mut uvs = [
                Vec2::new(left, low),
                Vec2::new(right, low),
                Vec2::new(right, high),
                Vec2::new(left, high),
            ];
            let way = pair[1].center - pair[0].center;
            if pair[0].side.cross(way).dot(pair[0].normal) < 0.0 {
                quad.reverse();
                uvs.reverse();
            }
            self.quads.push(quad);
            self.uvs.push(uvs);
        }
    }
}

// Until flesh-mesh has them.
#[derive(Clone, Debug, Default)]
pub struct Strips {
    pub name: String,
    pub bones: Vec<StripBone>,
    pub versions: Vec<StripMesh>,
}
#[derive(Clone, Debug)]
pub struct StripBone {
    pub name: String,
    pub root: Vec3,
    pub turn: Quat,
}
#[derive(Clone, Debug, Default)]
pub struct StripMesh {
    pub points: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub uvs: Vec<[Vec2; 4]>,
    pub quads: Vec<[u32; 4]>,
    pub holds: Vec<Hold>,
}
#[derive(Clone, Copy, Debug)]
pub enum Hold {
    Skin(Vec3),
    Bone(usize),
}

#[cfg(test)]
mod tests {
    use std::{fmt::Write, path::Path};

    use flesh_creature::Document;

    use super::*;
    use crate::Studio;

    /// Writes what `HAIR_FILE` gets into `HAIR_OUT`, to look at.
    #[test]
    #[ignore = "it only shows something"]
    fn zz_show() {
        let file = std::env::var("HAIR_FILE").unwrap();
        let out = std::env::var("HAIR_OUT").unwrap();
        let mut studio = Studio::open(Document::open(Path::new(&file)).unwrap()).unwrap();
        studio.finish_clay();
        let start = std::time::Instant::now();
        let growth = strips(&studio.resting_flesh(), studio.strokes(), BUDGETS, 2048);
        println!("ZZ took {:?}", start.elapsed());
        for strips in &growth.strips {
            println!("ZZ {} with {} bones", strips.name, strips.bones.len());
            for (i, mesh) in strips.versions.iter().enumerate() {
                println!("ZZ   {} quads", mesh.quads.len());
                let mut text = String::new();
                for p in &mesh.points {
                    writeln!(text, "v {} {} {}", p.x, p.y, p.z).unwrap();
                }
                for p in &mesh.normals {
                    writeln!(text, "vn {} {} {}", p.x, p.y, p.z).unwrap();
                }
                for uv in mesh.uvs.iter().flatten() {
                    writeln!(text, "vt {} {}", uv.x, uv.y).unwrap();
                }
                for (k, quad) in mesh.quads.iter().enumerate() {
                    let corner = |i: usize| format!("{0}/{1}/{0}", quad[i] + 1, 4 * k + i + 1);
                    let corners: Vec<_> = (0..4).map(corner).collect();
                    writeln!(text, "f {}", corners.join(" ")).unwrap();
                }
                std::fs::write(format!("{out}/{}_{i}.obj", strips.name), text).unwrap();
            }
        }
        for picture in &growth.pictures {
            let file = std::fs::File::create(format!("{out}/{}.png", picture.shows)).unwrap();
            let side = picture.side as u32;
            let mut encoder = png::Encoder::new(file, side, side);
            encoder.set_color(match picture.channels {
                3 => png::ColorType::Rgb,
                _ => png::ColorType::Grayscale,
            });
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&picture.pixels).unwrap();
        }
    }
}
