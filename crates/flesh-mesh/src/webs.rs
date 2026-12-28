//! The skin between the limbs of fins, wings and webbed hands.
//!
//! Its shape is known, so its quads run in straight rows from limb to limb and out along them.
//! Every web is a closed pillow of its own. Three of its edges are hidden in the flesh that it
//! hangs on, and the skin flows up to there the way it does in the creature.

use std::collections::HashMap;

use flesh_kernel::{Vec3, WebPanel};
use rayon::prelude::*;

use crate::{
    Density, Mesh, Surface,
    cage::{Hung, across},
};

/// How long quads are next to those around limbs. Skin like this is mostly flat.
const LONG: f32 = 1.6;
/// How far the two sides of a web may be from mirroring each other, relative to the length of
/// an edge.
const LOPSIDED: f32 = 0.1;

/// A place on the skin of a web.
#[derive(Clone, Copy, Debug)]
struct Spot {
    /// From one limb to the other, or to the free edge of a frill, from 0 to 1.
    across: f32,
    /// Out along them. Every panel adds 1.
    along: f32,
    /// 1 on the front, -1 on the back and 0 at the rim.
    side: f32,
}

struct Sheet<'a> {
    panels: Vec<&'a WebPanel>,
    /// How many quads there are across, and along each panel.
    columns: usize,
    rows: Vec<usize>,
}

/// Adds the webs of a creature to the meshes of the rest of it, from the coarsest to the
/// finest.
pub(crate) fn add(surface: Surface, meshes: &mut [Mesh], density: Density) {
    let mut sheets: Vec<Sheet> = Vec::new();
    for panel in surface.webs() {
        match sheets.last_mut() {
            Some(sheet) if sheet.panels[0].web == panel.web => sheet.panels.push(panel),
            _ => sheets.push(Sheet {
                panels: vec![panel],
                columns: 0,
                rows: Vec::new(),
            }),
        }
    }
    sheets
        .iter_mut()
        .for_each(|sheet| sheet.divide(density.edge));
    let plain = surface.without_webs();
    let plain = plain.as_ref().map(|field| surface.on(field));
    let mut skins: Vec<(Vec<Spot>, Mesh)> = sheets.iter().map(Sheet::lay).collect();
    let is_mirrored = !meshes[0].twin.is_empty();
    let mut is_paired = is_mirrored;
    if is_mirrored {
        let twins = twins(&sheets, meshes[0].middle, density.edge);
        match twins {
            Some(twins) => {
                let mut first = 0;
                let starts: Vec<u32> = skins
                    .iter()
                    .map(|(spots, _)| {
                        first += spots.len() as u32;
                        first - spots.len() as u32
                    })
                    .collect();
                for (i, (other, flips)) in twins.into_iter().enumerate() {
                    let names: HashMap<[i32; 3], u32> = (0..)
                        .zip(&skins[other].0)
                        .map(|(k, spot)| (name(*spot), k))
                        .collect();
                    let twin = skins[i].0.iter().map(|spot| {
                        // Those are in the numbers of all webs together for now.
                        starts[other] + names[&name(flips.apply(*spot))]
                    });
                    skins[i].1.twin = twin.collect();
                }
            }
            None => is_paired = false,
        }
    }
    let mut all = Mesh::default();
    let mut spots: Vec<(usize, Spot)> = Vec::new();
    for (i, (own, mut skin)) in skins.into_iter().enumerate() {
        let twin = std::mem::take(&mut skin.twin);
        all.append(&skin);
        all.twin.extend(twin);
        spots.extend(own.into_iter().map(|spot| (i, spot)));
    }
    all.middle = meshes[0].middle;
    if !is_paired {
        all.twin.clear();
    }
    for (level, mesh) in meshes.iter_mut().enumerate() {
        if level > 0 {
            let finer = all.cut();
            spots = cut(&spots, &all, &finer);
            all = finer;
        }
        let places = spots.par_iter().map(|(sheet, spot)| {
            let (p, out, thick) = sheets[*sheet].place(*spot);
            // Hidden in a limb it stays as it is.
            let is_out = plain.is_none_or(|plain| plain.distance(p) > 0.0);
            if spot.side == 0.0 || !is_out {
                return p;
            }
            surface.settle_facing(p, out * spot.side.signum(), thick)
        });
        all.points = places.collect();
        let rims = (0..).zip(&spots).filter(|(_, (_, spot))| spot.side == 0.0);
        all.rims = rims.map(|(i, _)| i).collect();
        let hung = (0..).zip(&spots).map(|(point, (sheet, spot))| Hung {
            point,
            between: [0.0, 1.0].map(|across| {
                // Nothing holds the far end of a frill, so it goes where its foot goes.
                let across = if sheets[*sheet].is_frill() {
                    0.0
                } else {
                    across
                };
                sheets[*sheet].place(Spot { across, ..*spot }).0
            }),
            across: spot.across,
        });
        all.hung = hung.collect();
        if is_mirrored && !is_paired {
            mesh.twin.clear();
        }
        mesh.append(&all);
    }
}

/// The spots of the points after every quad is cut in four.
fn cut(spots: &[(usize, Spot)], mesh: &Mesh, finer: &Mesh) -> Vec<(usize, Spot)> {
    let middle = |ends: &[u32]| {
        let ends = ends.iter().map(|i| spots[*i as usize]);
        let share = 1.0 / ends.len() as f32;
        let zero = Spot {
            across: 0.0,
            along: 0.0,
            side: 0.0,
        };
        ends.fold((0, zero), |(_, sum), (sheet, spot)| {
            let sum = Spot {
                across: sum.across + share * spot.across,
                along: sum.along + share * spot.along,
                side: sum.side + share * spot.side,
            };
            (sheet, sum)
        })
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

/// A spot in whole numbers, to find it again.
fn name(spot: Spot) -> [i32; 3] {
    [spot.across, spot.along, spot.side].map(|x| (x * 4096.0).round() as i32)
}

/// How the spots of a web lie on its twin.
#[derive(Clone, Copy)]
struct Flips {
    across: bool,
    side: bool,
}

impl Flips {
    fn apply(self, spot: Spot) -> Spot {
        Spot {
            across: if self.across {
                1.0 - spot.across
            } else {
                spot.across
            },
            along: spot.along,
            side: if self.side { -spot.side } else { spot.side },
        }
    }
}

/// The twin of every web, or `None` if one has none.
fn twins(sheets: &[Sheet], middle: f32, edge: f32) -> Option<Vec<(usize, Flips)>> {
    let find = |sheet: &Sheet| {
        let ways = (0..sheets.len()).flat_map(|other| [false, true].map(|flip| (other, flip)));
        let shape = |sheet: &Sheet| (sheet.columns, sheet.rows.clone());
        let ways = ways.filter(|(other, _)| shape(&sheets[*other]) == shape(sheet));
        let found = ways.map(|(other, flip)| {
            let flips = Flips {
                across: flip,
                side: false,
            };
            let ends = (0..=sheet.rows.len()).flat_map(|along| [0.0, 0.3, 1.0].map(|u| (u, along)));
            let mut far: f32 = 0.0;
            let mut facing = 0.0;
            for (across_it, along) in ends {
                let spot = Spot {
                    across: across_it,
                    along: along as f32,
                    side: 0.0,
                };
                let (p, out, _) = sheet.place(spot);
                let (q, other_out, _) = sheets[other].place(flips.apply(spot));
                far = far.max(across(middle, p).distance(q));
                facing += across(0.0, out).dot(other_out);
            }
            (
                far,
                other,
                Flips {
                    across: flip,
                    side: facing < 0.0,
                },
            )
        });
        let best = found.min_by(|a, b| a.0.total_cmp(&b.0))?;
        (best.0 < LOPSIDED * edge).then_some((best.1, best.2))
    };
    sheets.iter().map(find).collect()
}

impl Sheet<'_> {
    fn is_frill(&self) -> bool {
        self.panels[0].is_frill
    }

    /// Finds how many quads fit.
    fn divide(&mut self, edge: f32) {
        // Always from side to side first.
        let corners = |web: &WebPanel| match (web.is_frill, web.panel.corners) {
            (true, [a0, a1, b0, b1]) => [a0, b0, a1, b1],
            (false, corners) => corners,
        };
        let count = |long: f32| ((long / (LONG * edge)).round() as usize).max(1);
        let wide = self.panels.iter().map(|web| {
            let [a0, a1, b0, b1] = corners(web);
            0.5 * (a0.distance(b0) + a1.distance(b1))
        });
        self.columns = count(wide.fold(0.0, f32::max)).max(2);
        let rows = self.panels.iter().map(|web| {
            let [a0, a1, b0, b1] = corners(web);
            count(a0.distance(a1).max(b0.distance(b1)))
        });
        self.rows = rows.collect();
        if let [only] = self.rows[..] {
            self.rows[0] = only.max(2);
        }
    }

    /// Where a spot is, which way the front faces there, and half of how thick the skin is.
    fn place(&self, spot: Spot) -> (Vec3, Vec3, f32) {
        let index = (spot.along as usize).min(self.panels.len() - 1);
        let panel = &self.panels[index].panel;
        let (u, v) = (spot.across, spot.along - index as f32);
        let point = |u: f32, v: f32| match self.is_frill() {
            true => panel.point(v, u),
            false => panel.point(u, v),
        };
        let p = point(u, v);
        const STEP: f32 = 0.01;
        let slope = |du: f32, dv: f32| {
            let at = |sign: f32| {
                let u = (u + sign * du).clamp(0.0, 1.0);
                point(u, (v + sign * dv).clamp(0.0, 1.0))
            };
            at(1.0) - at(-1.0)
        };
        let out = slope(STEP, 0.0).cross(slope(0.0, STEP)).normalize_or_zero();
        let out_there = if self.is_frill() { u } else { v };
        let thick = panel.thick[0] + (panel.thick[1] - panel.thick[0]) * out_there;
        // Round toward the rim.
        let from_rim = 1.0 - spot.side.abs();
        let high = thick * spot.side.signum() * (1.0 - from_rim * from_rim).max(0.0).sqrt();
        (p + out * high, out, thick)
    }

    /// The coarsest quads, with the spots of their points.
    fn lay(&self) -> (Vec<Spot>, Mesh) {
        let mut lines = vec![0.0];
        for (panel, rows) in self.rows.iter().enumerate() {
            lines.extend((1..=*rows).map(|k| panel as f32 + k as f32 / *rows as f32));
        }
        let (wide, long) = (self.columns, lines.len() - 1);
        let mut names = HashMap::new();
        let mut spots = Vec::new();
        let mut mesh = Mesh::default();
        for side in [1.0, -1.0] {
            let mut point = |x: usize, y: usize| {
                let is_rim = x == 0 || y == 0 || x == wide || y == long;
                let side = if is_rim { 0.0 } else { side };
                *names.entry((x, y, side as i32)).or_insert_with(|| {
                    spots.push(Spot {
                        across: x as f32 / wide as f32,
                        along: lines[y],
                        side,
                    });
                    spots.len() as u32 - 1
                })
            };
            for y in 0..long {
                for x in 0..wide {
                    let corners = [(x, y), (x + 1, y), (x + 1, y + 1), (x, y + 1)];
                    let mut quad = corners.map(|(x, y)| point(x, y));
                    if side < 0.0 {
                        quad.reverse();
                    }
                    mesh.quads.push(quad);
                }
            }
        }
        mesh.points = vec![Vec3::ZERO; spots.len()];
        (spots, mesh)
    }
}
