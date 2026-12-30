//! Thin limbs that hold skin between them, like the ribs of a fan.
//!
//! Where many of them start at one point, the loops around them would get into a tangle. But
//! their shape is known: every one is a closed tube of its own, with its root in the flesh.

use std::f32::consts::FRAC_PI_4;

use flesh_kernel::{Field, Part, Vec3};
use rayon::prelude::*;

use crate::{
    Density, Mesh, Surface,
    cage::{Hung, across},
};

/// How thick a limb is at the most to count as thin, relative to the creature.
const THIN: f32 = 0.005;
/// How long quads are next to those around other limbs. These are mostly straight.
const LONG: f32 = 1.2;
/// How far two may be from mirroring each other, relative to how thick they are.
const LOPSIDED: f32 = 0.1;

/// A thin limb, with its bones in order.
struct Rib {
    /// Where its bones meet, with a few places between if they are curved, and how thick it
    /// is there.
    line: Vec<(Vec3, f32)>,
    /// Where the rows of the coarsest mesh are along it. Every piece of the line adds 1.
    rows: Vec<f32>,
    /// One way across it at every place where bones meet, and which way it runs there.
    ways: Vec<[Vec3; 2]>,
    /// The limb alone.
    flesh: Field,
}

/// The limb that a bone is of.
fn limb(part: &Part) -> &str {
    part.name
        .rsplit_once('.')
        .map_or(&part.name, |(limb, _)| limb)
}

/// The names of all limbs of a creature with `webs` that are ribs.
pub(crate) fn find(surface: Surface) -> Vec<String> {
    let parts = surface.parts();
    let thin = THIN * surface.bounds().1;
    let mut ribs: Vec<&str> = Vec::new();
    for web in surface.webs() {
        ribs.extend(web.bones[..2].iter().map(|bone| limb(&parts[*bone])));
    }
    ribs.sort_unstable();
    ribs.dedup();
    let bones = || parts.iter().filter(|part| !part.is_muscle);
    ribs.retain(|rib| {
        let own: Vec<_> = bones().filter(|part| limb(part) == *rib).collect();
        let is_thin = own.iter().all(|part| part.posed.thickest() < thin);
        let follows = |pair: &[&Part]| {
            let [a, b] = [&pair[0].posed, &pair[1].posed];
            a.end().distance(b.start()) < 0.1 * a.radii()[1]
        };
        is_thin && own.windows(2).all(follows)
    });
    // Whatever else hangs on one needs it in the mesh of the rest.
    let is_rib = |part: &Part, ribs: &[&str]| ribs.contains(&limb(part));
    loop {
        let holder = bones()
            .filter(|part| !is_rib(part, &ribs))
            .find_map(|part| {
                let p = part.posed.start();
                let holds =
                    |other: &&Part| other.name != part.name && other.posed.distance(p).value < 0.0;
                let is_held = bones().filter(holds).any(|other| !is_rib(other, &ribs));
                let rib = bones().filter(holds).find(|other| is_rib(other, &ribs));
                rib.filter(|_| !is_held).map(limb)
            });
        let Some(holder) = holder else {
            break;
        };
        ribs.retain(|rib| *rib != holder);
    }
    ribs.into_iter().map(String::from).collect()
}

/// The creature without them, or `None` if there is nothing else, or a muscle would go too.
pub(crate) fn without(field: &Field, ribs: &[String]) -> Option<Field> {
    let rest = field.only(|name| {
        let limb = name.rsplit_once('.').map_or(name, |(limb, _)| limb);
        !ribs.iter().any(|rib| rib == limb)
    })?;
    let muscles = |field: &Field| field.parts().iter().filter(|part| part.is_muscle).count();
    (muscles(&rest) == muscles(field)).then_some(rest)
}

/// Adds them to the meshes of the rest of a creature, from the coarsest to the finest.
pub(crate) fn add(field: &Field, ribs: &[String], meshes: &mut [Mesh], density: Density) {
    let ribs = ribs
        .par_iter()
        .filter_map(|rib| Rib::new(field, rib, density));
    let ribs: Vec<Rib> = ribs.collect();
    // Right ones are left ones in a mirror.
    let middle = meshes[0].middle;
    let mut twins: Vec<Option<usize>> = vec![None; ribs.len()];
    if !meshes[0].twin.is_empty() {
        for (i, rib) in ribs.iter().enumerate() {
            twins[i] = (0..ribs.len()).find(|j| *j != i && rib.mirrors(&ribs[*j], middle));
        }
    }
    let is_paired = twins.iter().all(Option::is_some);
    let mut all = Mesh::default();
    // Which rib a point is on, and where on it: the first is made of a post, whose sides are
    // from -1 to 1.
    let mut spots: Vec<(usize, Vec3)> = Vec::new();
    let mut starts = Vec::new();
    for i in 0..ribs.len() {
        starts.push(spots.len() as u32);
        // Both have as many rows, and points in the same order.
        let like = twins[i].filter(|twin| is_paired && *twin < i);
        let (own, mesh) = ribs[like.unwrap_or(i)].lay(like.is_some());
        all.append(&mesh);
        spots.extend(own.into_iter().map(|spot| (i, spot)));
    }
    if is_paired && !meshes[0].twin.is_empty() {
        all.twin = (0..)
            .zip(&spots)
            .map(|(point, (rib, _)): (u32, _)| {
                let twin = twins[*rib].expect("all have one");
                point - starts[*rib] + starts[twin]
            })
            .collect();
    }
    all.middle = middle;
    for (level, mesh) in meshes.iter_mut().enumerate() {
        if level > 0 {
            let finer = all.cut();
            spots = cut(&spots, &all, &finer);
            all = finer;
        }
        let places = spots.par_iter().map(|(rib, spot)| {
            match twins[*rib].filter(|twin| is_paired && twin < rib) {
                Some(twin) => {
                    let [p, inside] = ribs[twin].place(*spot);
                    [across(middle, p), across(middle, inside)]
                }
                None => ribs[*rib].place(*spot),
            }
        });
        let places: Vec<[Vec3; 2]> = places.collect();
        all.points = places.iter().map(|[p, _]| *p).collect();
        // The rib moves its skin, however close to it others are.
        let hung = (0..).zip(&places).map(|(point, [_, inside])| Hung {
            point,
            between: [*inside; 2],
            across: 0.0,
        });
        all.hung = hung.collect();
        if !is_paired {
            mesh.twin.clear();
        }
        mesh.append(&all);
    }
}

/// The spots of the points after every quad is cut in four.
fn cut(spots: &[(usize, Vec3)], mesh: &Mesh, finer: &Mesh) -> Vec<(usize, Vec3)> {
    let middle = |ends: &[u32]| {
        let sum: Vec3 = ends.iter().map(|i| spots[*i as usize].1).sum();
        (spots[ends[0] as usize].0, sum / ends.len() as f32)
    };
    let mut all = spots.to_vec();
    all.resize(finer.points.len(), spots[0]);
    for (quad, parts) in mesh.quads.iter().zip(finer.quads.chunks(4)) {
        all[parts[0][2] as usize] = middle(quad);
        for k in 0..4 {
            all[parts[k][1] as usize] = middle(&[quad[k], quad[(k + 1) % 4]]);
        }
    }
    all
}

impl Rib {
    fn new(field: &Field, name: &str, density: Density) -> Option<Self> {
        let is_own = |part: &&Part| !part.is_muscle && limb(part) == name;
        let own: Vec<&Part> = field.parts().iter().filter(is_own).collect();
        let first = own.first()?;
        let mut line = vec![(first.posed.start(), first.posed.radii()[0])];
        for part in &own {
            let pieces: Vec<_> = part.posed.line().pieces().collect();
            let [from, to] = part.posed.radii();
            // A few are enough for a mesh.
            let step = pieces.len().div_ceil(3);
            let count = pieces.len() / step;
            let ends = pieces.into_iter().skip(step - 1).step_by(step);
            line.extend(ends.enumerate().map(|(i, [_, end])| {
                let share = (i + 1) as f32 / count as f32;
                (end, from * (1.0 - share) + to * share)
            }));
        }
        let run = |i: usize| (line[i + 1].0 - line[i].0).normalize_or_zero();
        let last = line.len() - 1;
        let mut across = run(0).any_orthonormal_vector();
        let ways = (0..=last).map(|i| {
            let along = match i {
                0 => run(0),
                _ if i == last => run(last - 1),
                _ => (run(i - 1) + run(i)).normalize_or(run(i)),
            };
            across = across
                .reject_from_normalized(along)
                .normalize_or(along.any_orthonormal_vector());
            [across, along]
        });
        let ways = ways.collect();
        let mut rows = vec![0.0];
        for (i, pair) in line.windows(2).enumerate() {
            let long = pair[0].0.distance(pair[1].0) / (LONG * density.edge);
            let count = (long.round() as usize).max(1);
            rows.extend((1..=count).map(|k| i as f32 + k as f32 / count as f32));
        }
        let flesh =
            field.only(|part| part.rsplit_once('.').map_or(part, |(limb, _)| limb) == name)?;
        Some(Self {
            line,
            rows,
            ways,
            flesh,
        })
    }

    fn mirrors(&self, other: &Self, middle: f32) -> bool {
        self.rows.len() == other.rows.len()
            && self.line.len() == other.line.len()
            && self.line.iter().zip(&other.line).all(|((p, r), (q, s))| {
                across(middle, *p).distance(*q) < LOPSIDED * r && (r - s).abs() < LOPSIDED * r
            })
    }

    /// The coarsest quads, with the spots of their points. In a mirror they face the other way.
    fn lay(&self, is_mirrored: bool) -> (Vec<Vec3>, Mesh) {
        let ring = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
        let last = self.rows.len() - 1;
        let spots = (0..=last).flat_map(|row| {
            let y = 2.0 * row as f32 / last as f32 - 1.0;
            ring.map(|(x, z)| Vec3::new(x, y, z))
        });
        let mut quads = vec![[0, 1, 2, 3]];
        for row in 0..last as u32 {
            let at = 4 * row;
            quads.extend((0..4).map(|k| {
                let next = (k + 1) % 4;
                [at + k, at + 4 + k, at + 4 + next, at + next]
            }));
        }
        let top = 4 * last as u32;
        quads.push([top + 3, top + 2, top + 1, top]);
        if is_mirrored {
            quads.iter_mut().for_each(|quad| quad.reverse());
        }
        let spots: Vec<Vec3> = spots.collect();
        let mesh = Mesh {
            points: vec![Vec3::ZERO; spots.len()],
            quads,
            ..Mesh::default()
        };
        (spots, mesh)
    }

    /// Where a spot is, and the place inside the rib that it belongs to.
    fn place(&self, spot: Vec3) -> [Vec3; 2] {
        let mix = |a: Vec3, b: Vec3, t: f32| a + (b - a) * t;
        let last = self.rows.len() - 1;
        let row = (0.5 + 0.5 * spot.y) * last as f32;
        let i = (row as usize).min(last - 1);
        let at = self.rows[i] + (self.rows[i + 1] - self.rows[i]) * (row - i as f32);
        let i = (at as usize).min(self.line.len() - 2);
        let t = at - i as f32;
        let [(a, r), (b, s)] = [self.line[i], self.line[i + 1]];
        let (inside, radius) = (mix(a, b, t), r + (s - r) * t);
        let [across, along] = [0, 1].map(|k| {
            let [a, b] = [self.ways[i][k], self.ways[i + 1][k]];
            mix(a, b, t).normalize_or(a)
        });
        // Squares become circles, and those at the ends become half a ball.
        let far = spot.x.abs().max(spot.z.abs());
        let round = Vec3::new(spot.x, 0.0, spot.z) / far.max(1e-6) * FRAC_PI_4;
        let round = round.map(f32::tan).normalize_or_zero() * far;
        let out = across * round.x + across.cross(along) * round.z;
        let out = out + along * (spot.y.signum() * (1.0 - far));
        let out = out.normalize_or(along);
        let mut p = inside + out * radius;
        for _ in 0..8 {
            let away = self.flesh.whole_skin(p);
            if away.abs() < 1e-3 * radius {
                break;
            }
            p -= out * away.clamp(-0.5 * radius, 0.5 * radius);
        }
        [p, inside]
    }
}
