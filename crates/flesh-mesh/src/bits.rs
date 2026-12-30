//! Hard things whose shape is known: eyeballs, teeth and solid limbs.

use crate::maps::HashMap;
use std::f32::consts::{FRAC_1_SQRT_2, FRAC_PI_2, FRAC_PI_4, TAU};

use flesh_kernel::{PosedEye, PosedHead, PosedPlate, Vec3};
use glam::{IVec3, Vec2};

use crate::{Mesh, Shape, unwrap::Flat};

/// A cube with so many quads along each edge. Its corners are at 1 and -1.
fn cube(count: i32) -> (Vec<Vec3>, Vec<[u32; 4]>) {
    post(count, count)
}

/// The same with another number of quads along those edges that go up.
fn post(count: i32, rows: i32) -> (Vec<Vec3>, Vec<[u32; 4]>) {
    let size = IVec3::new(count, rows, count);
    let mut places = HashMap::default();
    let mut points = Vec::new();
    let mut quads = Vec::new();
    for (out, right) in [
        (IVec3::Z, IVec3::X),
        (-IVec3::Z, -IVec3::X),
        (IVec3::X, -IVec3::Z),
        (-IVec3::X, IVec3::Z),
        (IVec3::Y, IVec3::X),
        (-IVec3::Y, IVec3::X),
    ] {
        let up = out.cross(right);
        let mut point = |x: i32, y: i32| {
            let [wide, high] = [right, up].map(|way| (way.abs() * size).element_sum());
            let spot = out * size + right * (2 * x - wide) + up * (2 * y - high);
            *places.entry(spot).or_insert_with(|| {
                points.push(spot.as_vec3() / size.as_vec3());
                points.len() as u32 - 1
            })
        };
        for y in 0..(up.abs() * size).element_sum() {
            for x in 0..count {
                let corners = [(x, y), (x + 1, y), (x + 1, y + 1), (x, y + 1)];
                quads.push(corners.map(|(x, y)| point(x, y)));
            }
        }
    }
    (points, quads)
}

/// Where a quad of the cube is when the cube is unfolded: four sides in a row, with the top
/// and the bottom at the first. `half` is half the size of the box that it stands for, and
/// `cap` is the same for how far the top and the bottom reach.
fn unfolded(quad: [Vec3; 4], half: Vec3, cap: f32) -> [Vec2; 4] {
    let middle = quad.iter().sum::<Vec3>() * 0.25;
    let most = middle.abs().max_element();
    let [wide, deep] = [half.x, half.z];
    quad.map(|p| {
        let (x, y) = (p.x * wide, p.y * half.y);
        if middle.y == most {
            Vec2::new(x, half.y + (1.0 - p.z) * cap)
        } else if middle.y == -most {
            Vec2::new(x, (p.z - 1.0) * cap - half.y)
        } else if middle.z == most {
            Vec2::new(x, y)
        } else if middle.x == most {
            Vec2::new(wide + (1.0 - p.z) * deep, y)
        } else if middle.z == -most {
            Vec2::new(2.0 * (wide + deep) - x, y)
        } else {
            Vec2::new(3.0 * (wide + deep) + p.z * deep, y)
        }
    })
}

/// Even steps on a cube would crowd at its corners on a ball.
fn spread(p: Vec3) -> Vec3 {
    (p * FRAC_PI_4).map(f32::tan)
}

/// An eyeball that one joint moves, as a cube that is blown up. One side is where it
/// looks.
pub(crate) fn ball(eye: &PosedEye, cuts: usize, joint: usize) -> Shape {
    let (points, quads) = cube(2 << cuts);
    let normals = points.iter().map(|p| eye.gaze * spread(*p).normalize());
    let normals: Vec<Vec3> = normals.collect();
    // The half that looks is one island, with the pupil right in the middle, and the other
    // half is another.
    let flats = quads.iter().map(|quad: &[u32; 4]| {
        let ways = quad.map(|i| spread(points[i as usize]).normalize());
        let front = if ways.iter().map(|way| way.z).sum::<f32>() > 0.0 {
            1.0
        } else {
            -1.0
        };
        Flat {
            island: u32::from(front < 0.0),
            corners: ways.map(|way| {
                let far = (way.z * front).clamp(-1.0, 1.0).acos() * eye.size;
                Vec2::new(way.x * front, way.y).normalize_or_zero() * far
            }),
        }
    });
    let flats = flats.collect();
    let points = normals.iter().map(|out| eye.on_ball(*out));
    Shape {
        uvs: Vec::new(),
        open: Vec::new(),
        open_normals: Vec::new(),
        turning: Vec::new(),
        depths: Vec::new(),
        kinds: Vec::new(),
        mesh: Mesh {
            flats,
            points: points.collect(),
            quads,
            ..Mesh::default()
        },
        weights: vec![vec![(joint, 1.0)]; normals.len()],
        normals,
    }
}

/// All teeth of a head. The upper ones go with the first joint and the lower ones with the
/// second.
pub(crate) fn teeth(head: &PosedHead, count: usize, joints: [usize; 2]) -> Shape {
    let (cube, sides) = cube(count as i32);
    let mut shape = Shape {
        mesh: Mesh::default(),
        uvs: Vec::new(),
        open: Vec::new(),
        open_normals: Vec::new(),
        turning: Vec::new(),
        depths: Vec::new(),
        kinds: Vec::new(),
        normals: Vec::new(),
        weights: Vec::new(),
    };
    let sided = head
        .teeth
        .iter()
        .flat_map(|tooth| [(tooth, 1.0), (tooth, -1.0)]);
    for (which, (tooth, side)) in sided.enumerate() {
        let along = (tooth.tip - tooth.root).normalize_or(Vec3::Y);
        // Turned so that the quads face out on either side.
        let right = along.cross(Vec3::Z).normalize_or(Vec3::X) * -side;
        let front = right.cross(along) * side;
        let place = |p: Vec3| {
            let (middle, wide) = tooth.at(0.5 + 0.5 * p.y);
            // Squares in a square become circles in a circle.
            let flat = Vec3::new(p.x, 0.0, p.z);
            let far = p.x.abs().max(p.z.abs());
            let out = spread(flat / far.max(1e-6)).normalize_or_zero() * far;
            let out = right * out.x + front * out.z;
            // The end is as round as it is blunt.
            let q = if p.y >= 1.0 {
                tooth.surface(middle, (out + along * (1.0 - far)).normalize())
            } else if p.y > -1.0 {
                tooth.surface(middle, out)
            } else {
                middle + out * wide
            };
            let q = match head.mouth {
                Some(mouth) if tooth.is_lower => mouth.dropped(q),
                _ => q,
            };
            head.posed.outside(Vec3::new(q.x * side, q.y, q.z))
        };
        let first = shape.mesh.points.len() as u32;
        shape.mesh.points.extend(cube.iter().map(|p| place(*p)));
        let quads = sides.iter().map(|quad| quad.map(|i| i + first));
        shape.mesh.quads.extend(quads);
        // Unfolded like a box, with its sides in a row.
        let long = tooth.tip.distance(tooth.root) * head.posed.length;
        let wide = 0.25 * std::f32::consts::PI * tooth.at(0.5).1 * head.posed.length;
        shape.mesh.flats.extend(sides.iter().map(|quad| {
            let corners = quad.map(|i| cube[i as usize]);
            Flat {
                island: which as u32,
                corners: unfolded(corners, Vec3::ONE, 1.0)
                    .map(|p| Vec2::new(p.x * wide, p.y * wide.max(0.5 * long))),
            }
        }));
        let joint = joints[usize::from(tooth.is_lower)];
        let moved = cube.iter().map(|_| vec![(joint, 1.0)]);
        shape.weights.extend(moved);
    }
    shape.normals = shape.mesh.normals();
    shape
}

/// How many rows of quads soft skin in a gap has at least, and how much of it goes along with
/// the limb that comes out of there.
const SEAT_ROWS: usize = 5;
/// The same for the edge of the gap with its rim.
const RIM_ROWS: usize = 3;
const GOES_ALONG: f32 = 0.6;
/// How often folded places of a solid limb are evened out at most.
const ROUNDS: usize = 24;
/// The part of its surface that can be folded without a cure, which would dull thin blades.
const SMALL: f32 = 0.03;
/// Flat limbs shorter than this, relative to how thick they are, are seen from within.
const SHORT: f32 = 3.48;
/// How much of its good surface has to be left.
const KEPT: f32 = 0.6;

/// Which points are at a fold, and how much surface is folded and how much there is at all.
/// `distance` is how far the real surface is.
fn folds(
    points: &[Vec3],
    quads: &[[u32; 4]],
    distance: &impl Fn(Vec3) -> f32,
) -> (Vec<bool>, f32, f32) {
    let mut is_folded = vec![false; points.len()];
    let [mut folded, mut whole] = [0.0, 0.0];
    for quad in quads {
        let [a, b, c, d] = quad.map(|i| points[i as usize]);
        let normal = (c - a).cross(d - b);
        let area = 0.5 * normal.length();
        let middle = (a + b + c + d) / 4.0;
        let ahead = normal.normalize_or_zero() * 0.1 * area.sqrt();
        whole += area;
        if distance(middle + ahead) <= distance(middle - ahead) {
            folded += area;
            quad.iter().for_each(|i| is_folded[*i as usize] = true);
        }
    }
    (is_folded, folded, whole)
}

/// Evens out where quads lie on their faces. That happens at the round ends of short, fat
/// limbs, where points from the end and from the sides settle on the same spot. It keeps
/// the best that it finds.
fn unfold(
    points: &mut Vec<Vec3>,
    quads: &[[u32; 4]],
    distance: impl Fn(Vec3) -> f32,
    settle: impl Fn(Vec3) -> Vec3,
) {
    let (mut is_folded, start, whole) = folds(points, quads, &distance);
    if start < SMALL * whole {
        return;
    }
    let (mut best, mut now) = (start, points.clone());
    for _ in 0..ROUNDS {
        if best < 1e-4 * whole {
            break;
        }
        let mut sums = vec![(Vec3::ZERO, 0.0); points.len()];
        // The points around a fold make room for it.
        let mut moves = vec![false; points.len()];
        for quad in quads {
            let is_near = quad.iter().any(|i| is_folded[*i as usize]);
            for i in 0..4 {
                let [here, next] = [quad[i] as usize, quad[(i + 1) % 4] as usize];
                sums[here].0 += now[next];
                sums[here].1 += 1.0;
                sums[next].0 += now[here];
                sums[next].1 += 1.0;
                moves[here] |= is_near;
            }
        }
        for (i, (sum, count)) in sums.into_iter().enumerate() {
            if moves[i] && count > 0.0 {
                now[i] = settle(sum / count);
            }
        }
        let (next, folded, left) = folds(&now, quads, &distance);
        // Evening out must not eat the limb away.
        if left - folded < KEPT * (whole - start) {
            break;
        }
        if folded < best {
            best = folded;
            points.clone_from(&now);
        }
        is_folded = next;
    }
}

/// How many times more rows a solid limb has along it than there are on each of its sides.
const ROWS: i32 = 3;
/// One that is hardly longer than thick has fewer.
const FEW_ROWS: i32 = 2;
/// An end this thick, for the thickest place of its limb, is seen as a ball. Then rows from
/// the sides go half the way around it, or it has corners.
const BLUNT: f32 = 0.4;
/// Flat ones do without, for their ends are thin edges.
const FLAT: f32 = 0.4;
/// A first piece this short, for the one after it, is only the way in from the middle of what
/// the limb sits on. The curve doubles back there, so no row may lie on it.
const WAY_IN: f32 = 0.25;
/// The most of them, however many rings are cut into it.
const MOST_ROWS: i32 = 12;

/// Whether a solid limb is hardly longer than thick, so nearly all of it is round ends.
pub(crate) fn is_stub(plate: &PosedPlate) -> bool {
    let steps = plate.path.windows(2);
    let long: f32 = steps.map(|step| step[0].distance(step[1])).sum();
    long < 2.0 * plate.thickness
}

/// Lays the points of a post on a solid limb as they are seen from a place inside of it. That
/// can't fold, where rows across a short, thick one that bends would cross. Returns nothing if
/// much of its surface is hidden from there.
fn seen_from_within(
    plate: &PosedPlate,
    post: &[Vec3],
    distance: &impl Fn(Vec3) -> f32,
) -> Option<Vec<Vec3>> {
    // Where it is thick counts for more, or a thin tip would pull the place out of the bend.
    let (mut sum, mut all) = (Vec3::ZERO, 0.0);
    for i in 0..=16 {
        let [one, other] =
            [1.0, -1.0].map(|front| plate.limb_spot(i as f32 / 16.0, Vec2::new(0.0, front), 0.0));
        let much = one.distance_squared(other);
        sum += 0.5 * (one + other) * much;
        all += much;
    }
    let middle = sum / all.max(1e-12);
    if distance(middle) >= 0.0 {
        return None;
    }
    let ends = [0.0, 1.0].map(|end| plate.limb_spot(end, Vec2::ZERO, 0.0));
    let way = (ends[1] - ends[0]).normalize_or(Vec3::Y);
    let front = plate.limb_spot(0.5, Vec2::Y, 0.0) - plate.limb_spot(0.5, Vec2::ZERO, 0.0);
    let front = front
        .reject_from_normalized(way)
        .normalize_or(way.any_orthonormal_vector());
    let side = way.cross(front);
    // The points at both ends go right to its tips, also if it bends.
    let tips = ends.map(|end| (end - middle).normalize_or_zero());
    let half = 0.5 * ends[0].distance(ends[1]) + plate.thickness;
    let far = 2.0 * (half + plate.thickness * (1.0 / plate.narrow).max(1.0));
    let points = post.iter().map(|p| {
        let out = spread(*p).normalize();
        let out = side * (out.x * plate.thickness / plate.narrow)
            + front * (out.z * plate.thickness)
            + tips[usize::from(out.y > 0.0)] * (out.y.abs() * half);
        let out = out.normalize();
        // Out from the middle to where it ends. Something small that was sculpted may hang over.
        const STEPS: usize = 48;
        let mut inside = 0.0;
        let mut outside = None;
        for i in 1..=STEPS {
            let at = far * i as f32 / STEPS as f32;
            match (distance(middle + out * at) < 0.0, outside) {
                (true, Some(since)) if at - since > 0.3 * plate.thickness => return None,
                (true, _) => (inside, outside) = (at, None),
                (false, None) => outside = Some(at),
                (false, Some(_)) => {}
            }
        }
        let mut outside = outside?;
        for _ in 0..14 {
            let at = 0.5 * (inside + outside);
            match distance(middle + out * at) < 0.0 {
                true => inside = at,
                false => outside = at,
            }
        }
        Some(middle + out * outside)
    });
    points.collect()
}

/// A solid limb, with quads that run around it and along it to the tip. `distance` is how
/// far its surface is, with what is sculpted on it, and `shares` tells what moves a point.
pub(crate) fn limb(
    plate: &PosedPlate,
    [cuts, most]: [usize; 2],
    distance: impl Fn(Vec3) -> f32,
    shares: impl Fn(Vec3) -> Vec<(usize, f32)>,
) -> Shape {
    let count: i32 = 2 << cuts;
    let steps = plate.path.windows(2);
    let long: f32 = steps.map(|step| step[0].distance(step[1])).sum();
    let is_blunt = |end: Option<&f32>| {
        plate.narrow > FLAT && end.is_some_and(|r| *r > BLUNT * plate.thickness)
    };
    let blunt = [plate.radii.first(), plate.radii.last()].map(is_blunt);
    // The finest mesh needs four rows for each ring to show it.
    let rings = plate.rings * (plate.path.len() - 1) as f32;
    // And the finest of a long curved one needs a row for each of its pieces, or what lies on
    // it sinks in. The others have as many, so that each is a quarter of the one before.
    let pieces = (plate.path.len() - 1) as f32 / (2 << most) as f32;
    let rings = if plate.ridge > 0.0 { 0.5 * rings } else { 0.0 };
    // Half a row for each round end.
    let around = blunt.map(|is_blunt| if is_blunt { 0.5 } else { 0.0 });
    let few = match blunt == [true; 2] && is_stub(plate) {
        true => FEW_ROWS,
        false => ROWS,
    };
    let need = rings.max(pieces) + around[0] + around[1];
    let rows = (need.ceil() as i32).clamp(few, MOST_ROWS);
    let (post, quads) = post(count, rows * count);
    // Where a row is: how far along the limb, and how far around which end, from 0 to 1.
    let row = |y: f32| {
        let at = (0.5 + 0.5 * y) * rows as f32;
        let last = rows as f32 - around[1];
        if at < around[0] {
            (0.0, -(1.0 - at / around[0]))
        } else if at > last {
            (1.0, (at - last) / around[1])
        } else {
            ((at - around[0]) / (last - around[0]), 0.0)
        }
    };
    let skipped = match plate.path[..] {
        [a, b, c, ..] if a.distance(b) < WAY_IN * b.distance(c) => {
            1.0 / (plate.path.len() - 1) as f32
        }
        _ => 0.0,
    };
    let place = |p: &Vec3| {
        // Squares in a square become circles in a circle, and the ends are round.
        let flat = Vec3::new(p.x, 0.0, p.z);
        let far = p.x.abs().max(p.z.abs());
        let out = spread(flat / far.max(1e-6)).normalize_or_zero();
        let is_end = p.y.abs() == 1.0 && far < 1.0;
        let (along, past) = row(p.y);
        let (wide, beyond) = match is_end {
            true if past != 0.0 => (far * FRAC_PI_4).sin_cos(),
            true => (far * FRAC_PI_2).sin_cos(),
            false if past != 0.0 => (FRAC_PI_2 - past.abs() * FRAC_PI_4).sin_cos(),
            false => (1.0, 0.0),
        };
        let out = Vec2::new(out.x, out.z) * wide;
        plate.limb_spot(
            skipped + (1.0 - skipped) * along,
            out,
            beyond * p.y.signum(),
        )
    };
    let settle = |mut p: Vec3| {
        for _ in 0..4 {
            let step = 0.01 * plate.thickness;
            let off = |way: Vec3| distance(p + way * step) - distance(p - way * step);
            let slope = Vec3::new(off(Vec3::X), off(Vec3::Y), off(Vec3::Z)) / (2.0 * step);
            let most = 0.3 * plate.thickness;
            let away = (distance(p) / slope.length_squared().max(0.25)).clamp(-most, most);
            p -= slope * away;
        }
        p
    };
    let mut points: Vec<Vec3> = post.iter().map(|p| settle(place(p))).collect();
    let is_flat = plate.narrow < FLAT || plate.narrow > 1.0 / FLAT;
    let around = match is_flat && long < SHORT * plate.thickness {
        true => seen_from_within(plate, &post, &distance),
        false => None,
    };
    points = around.unwrap_or(points);
    unfold(&mut points, &quads, &distance, settle);
    // Half of each of its four sides, from the middle of a side to a corner of the square that
    // becomes the ellipse. Those at the edges of a flat one are narrow, and so are its ends, or
    // they would take most of its texture.
    let [broad, deep] = [plate.thickness / plate.narrow, plate.thickness];
    let arc = |far: f32, near: f32| {
        let [far, near] = [far * FRAC_1_SQRT_2, near * (1.0 - FRAC_1_SQRT_2)];
        1.03 * far.hypot(near)
    };
    let [wide, thin] = [arc(broad, deep), arc(deep, broad)];
    // The rows around an end are as long as what they cover, so the texture is not pulled.
    let turns = blunt.map(|is_blunt| if is_blunt { thin } else { 0.0 });
    let whole = turns[0] + long.max(2.0 * wide.min(thin)) + turns[1];
    let high = |y: f32| {
        let (along, past) = row(y);
        let from = turns[0] * (1.0 + past.min(0.0));
        let up = from + along * (whole - turns[0] - turns[1]) + turns[1] * past.max(0.0);
        2.0 * up / whole - 1.0
    };
    let half = Vec3::new(wide, 0.5 * whole, thin);
    let cap = if blunt == [true; 2] { thin } else { 1.5 * thin };
    let flats = quads.iter().map(|quad| Flat {
        island: 0,
        corners: unfolded(
            quad.map(|i| post[i as usize].with_y(high(post[i as usize].y))),
            half,
            cap,
        ),
    });
    let mesh = Mesh {
        flats: flats.collect(),
        quads,
        ..Mesh::default()
    };
    let mesh = Mesh { points, ..mesh };
    Shape {
        uvs: Vec::new(),
        open: Vec::new(),
        open_normals: Vec::new(),
        turning: Vec::new(),
        depths: Vec::new(),
        kinds: Vec::new(),
        normals: mesh.normals(),
        weights: mesh.points.iter().map(|p| shares(*p)).collect(),
        mesh,
    }
}

/// How much finer the mesh of a solid limb has to be for its windows: `most` or more cuts.
pub(crate) fn fine_enough(plate: &PosedPlate, most: usize, limit: usize) -> usize {
    let Some(thin) = plate.windows.iter().map(|w| w.thick).reduce(f32::min) else {
        return most;
    };
    let around = TAU * plate.thickness * (1.0 / plate.narrow).max(1.0);
    let quad = |cuts: usize| around / (8 << cuts) as f32;
    (most..limit)
        .find(|cuts| quad(*cuts) < 0.6 * thin)
        .unwrap_or(limit)
}

/// Adds the edges of all windows to the mesh of a plate that has none in it, and moves what
/// lies in them out of the way.
pub(crate) fn open_up(
    shape: &mut Shape,
    plate: &PosedPlate,
    cuts: usize,
    distance: impl Fn(Vec3) -> f32,
    shares: impl Fn(Vec3) -> Vec<(usize, f32)>,
) {
    for p in &mut shape.mesh.points {
        *p = plate.under_windows(*p);
    }
    for (which, window) in plate.windows.iter().enumerate() {
        let [around, rings] = [8 << cuts, RIM_ROWS << cuts];
        let turn = |k: usize| k as f32 * TAU / around as f32;
        let far = |row: usize| row as f32 / rings as f32;
        let step = 0.02 * window.thick;
        let slope = |p: Vec3| {
            let off = |way: Vec3| distance(p + way * step) - distance(p - way * step);
            Vec3::new(off(Vec3::X), off(Vec3::Y), off(Vec3::Z)) / (2.0 * step)
        };
        let spot = |(row, k): (usize, usize)| {
            let mut p = plate.rim_spot(which, turn(k), far(row));
            // What is deep down is out of sight, and has no surface to find but the bottom.
            let rounds = if far(row) < 0.2 { 0 } else { 4 };
            for _ in 0..rounds {
                let slope = slope(p);
                let most = 0.15 * window.thick;
                let away = distance(p) / slope.length_squared().max(0.25);
                p -= slope * away.clamp(-most, most);
            }
            if row == rings {
                p -= slope(p).normalize_or_zero() * (0.04 * window.thick);
            }
            p
        };
        let all = (0..=rings).flat_map(|row| (0..around).map(move |k| (row, k)));
        let points: Vec<Vec3> = all.map(spot).collect();
        let first = shape.mesh.points.len();
        let cells = (0..rings).flat_map(|row| (0..around).map(move |k| (row, k)));
        let corners =
            |(row, k): (usize, usize)| [(row, k), (row + 1, k), (row + 1, k + 1), (row, k + 1)];
        let index = |(row, k): (usize, usize)| (row * around + k % around) as u32;
        let quads: Vec<[u32; 4]> = cells.clone().map(|cell| corners(cell).map(index)).collect();
        // Flat, it is a ring as well.
        let flats = cells.map(|cell| Flat {
            island: 1 + which as u32,
            corners: corners(cell).map(|(row, k)| {
                Vec2::from_angle(turn(k)) * (window.thick * (1.0 + 1.2 * far(row)))
            }),
        });
        shape.mesh.flats.extend(flats);
        let ring = Mesh {
            points,
            quads,
            ..Mesh::default()
        };
        shape.normals.extend(ring.normals());
        shape.weights.extend(ring.points.iter().map(|p| shares(*p)));
        let quads = ring.quads.iter().map(|quad| quad.map(|i| i + first as u32));
        shape.mesh.quads.extend(quads);
        shape.mesh.points.extend(ring.points);
    }
}

/// Soft skin in a window of a plate, as rings around the limb that comes out of it.
/// `shares` tells what moves a point of the plate and of the limb.
pub(crate) fn seat(
    plate: &PosedPlate,
    window: usize,
    cuts: usize,
    shares: impl Fn(Vec3) -> [Vec<(usize, f32)>; 2],
) -> Shape {
    let [around, rings] = [8 << cuts, SEAT_ROWS << cuts];
    let turn = |k: usize| k as f32 * TAU / around as f32;
    let far = |row: usize| row as f32 / rings as f32;
    let all = (0..=rings).flat_map(|row| (0..around).map(move |k| (row, k)));
    let points = all
        .clone()
        .map(|(row, k)| plate.window_spot(window, turn(k), far(row)));
    let points: Vec<Vec3> = points.collect();
    let weights = all.zip(&points).map(|((row, _), p)| {
        let [mut held, own] = shares(*p);
        // The middle goes along with the limb, and the edge stays under the rim.
        let share = GOES_ALONG * (1.0 - far(row)).powi(2);
        held.iter_mut().for_each(|(_, part)| *part *= 1.0 - share);
        for (joint, part) in own {
            match held.iter_mut().find(|(other, _)| *other == joint) {
                Some((_, all)) => *all += share * part,
                None => held.push((joint, share * part)),
            }
        }
        held
    });
    let weights = weights.collect();
    let cells = (0..rings).flat_map(|row| (0..around).map(move |k| (row, k)));
    let corners =
        |(row, k): (usize, usize)| [(row, k), (row + 1, k), (row + 1, k + 1), (row, k + 1)];
    let quads = cells
        .clone()
        .map(|cell| corners(cell).map(|(row, k)| (row * around + k % around) as u32));
    let quads = quads.collect();
    // Flat, it is a ring as well.
    let wide = 2.0 * plate.windows[window].thick;
    let flats = cells.map(|cell| Flat {
        island: 0,
        corners: corners(cell)
            .map(|(row, k)| Vec2::from_angle(turn(k)) * (wide * (0.3 + 0.7 * far(row)))),
    });
    let mesh = Mesh {
        flats: flats.collect(),
        points,
        quads,
        ..Mesh::default()
    };
    Shape {
        uvs: Vec::new(),
        open: Vec::new(),
        open_normals: Vec::new(),
        turning: Vec::new(),
        depths: Vec::new(),
        kinds: Vec::new(),
        normals: mesh.normals(),
        weights,
        mesh,
    }
}
