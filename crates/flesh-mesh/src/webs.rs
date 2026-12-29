//! The skin between the limbs of fins, wings and webbed hands.
//!
//! Its shape is known, so its quads run in straight rows from limb to limb and out along them.
//! Every web is a closed pillow of its own. Three of its edges are hidden in the flesh that it
//! hangs on, and the skin flows up to there the way it does in the creature.

use crate::maps::HashMap;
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
    /// From one limb to the other, or to the free edge of a frill. Every strip adds 1.
    across: f32,
    /// Out along them. Every panel adds 1.
    along: f32,
    /// 1 on the front, -1 on the back and 0 at the rim.
    side: f32,
}

struct Sheet<'a> {
    /// Strip by strip.
    panels: Vec<&'a WebPanel>,
    /// Where they are among the webs of the creature.
    places: Vec<usize>,
    /// How many quads there are across each strip, and along each panel of one.
    columns: Vec<usize>,
    rows: Vec<usize>,
}

/// Adds the webs of a creature to the meshes of the rest of it, from the coarsest to the
/// finest.
pub(crate) fn add(surface: Surface, meshes: &mut [Mesh], density: Density) {
    let mut sheets: Vec<Sheet> = Vec::new();
    for (place, panel) in surface.webs() {
        match sheets.last_mut() {
            Some(sheet) if sheet.panels[0].web == panel.web => {
                sheet.panels.push(panel);
                sheet.places.push(place);
            }
            _ => sheets.push(Sheet {
                panels: vec![panel],
                places: vec![place],
                columns: Vec::new(),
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
                        starts[other] + names[&name(flips.apply(*spot, sheets[i].strips()))]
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
            ..sheets[*sheet].hold(*spot)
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
    fn apply(self, spot: Spot, strips: usize) -> Spot {
        Spot {
            across: if self.across {
                strips as f32 - spot.across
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
        let ways = ways.filter(|(other, flip)| {
            let other = &sheets[*other];
            let mut columns = other.columns.clone();
            if *flip {
                columns.reverse();
            }
            columns == sheet.columns && other.rows == sheet.rows
        });
        let strips = sheet.strips();
        let found = ways.map(|(other, flip)| {
            let flips = Flips {
                across: flip,
                side: false,
            };
            let wide = [0.0, 0.3, 1.0].map(|u| u * strips as f32);
            let ends = (0..=sheet.rows.len()).flat_map(|along| wide.map(|u| (u, along)));
            let mut far: f32 = 0.0;
            let mut facing = 0.0;
            for (across_it, along) in ends {
                let spot = Spot {
                    across: across_it,
                    along: along as f32,
                    side: 0.0,
                };
                let (p, out, _) = sheet.place(spot);
                let (q, other_out, _) = sheets[other].place(flips.apply(spot, strips));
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
        let strips = 1 + self.panels.iter().map(|web| web.strip).max().unwrap_or(0);
        let long = self.panels.len() / strips;
        let columns = self.panels.chunks(long).map(|strip| {
            let wide = strip.iter().map(|web| {
                let [a0, a1, b0, b1] = corners(web);
                0.5 * (a0.distance(b0) + a1.distance(b1))
            });
            // Cut in two once, there is a point on top of every pleat.
            let pleats = match strip[0].is_frill {
                true => 1,
                false => strip[0].panel.pleats as usize,
            };
            count(wide.fold(0.0, f32::max)).next_multiple_of(2 * pleats)
        });
        self.columns = columns.collect();
        let rows = (0..long).map(|row| {
            let rows = self.panels.iter().skip(row).step_by(long).map(|web| {
                let [a0, a1, b0, b1] = corners(web);
                count(a0.distance(a1).max(b0.distance(b1)))
            });
            rows.max().unwrap_or(1)
        });
        self.rows = rows.collect();
        if let [only] = self.rows[..] {
            self.rows[0] = only.max(2);
        }
    }

    fn strips(&self) -> usize {
        self.columns.len()
    }

    /// The panel that a spot is on, and where on it.
    fn at(&self, spot: Spot) -> (usize, f32, f32) {
        let strip = (spot.across as usize).min(self.strips() - 1);
        let row = (spot.along as usize).min(self.rows.len() - 1);
        let (u, v) = (spot.across - strip as f32, spot.along - row as f32);
        (strip * self.rows.len() + row, u, v)
    }

    /// What holds the skin at a spot.
    fn hold(&self, spot: Spot) -> Hung {
        let (index, u, v) = self.at(spot);
        let side = |across: f32| self.place(Spot { across, ..spot }).0;
        let strips = self.strips() as f32;
        let holds = if self.is_frill() {
            // Nothing holds the far end of a frill, so it goes where its foot goes.
            vec![(side(0.0), 1.0)]
        } else if self.strips() == 1 {
            vec![(side(0.0), 1.0 - u), (side(1.0), u)]
        } else {
            self.hang(index, u, v)
        };
        let (_, front, _) = self.place(spot);
        const STEP: f32 = 0.01;
        let [back, on] = [-STEP, STEP].map(|step| side((spot.across + step).clamp(0.0, strips)));
        Hung {
            point: 0,
            holds,
            panel: Some(self.places[index]),
            across: u,
            along: v,
            facing: [front, (on - back).normalize_or_zero()],
            side: spot.side,
        }
    }

    /// The same for skin that hangs from a limb between two others. Each line down from a joint
    /// of the limb ends on the way from one tip to the other.
    fn hang(&self, index: usize, u: f32, v: f32) -> Vec<(Vec3, f32)> {
        let long = self.rows.len();
        let (strip, row) = (index / long, index % long);
        let corners = |strip: usize, row: usize| self.panels[strip * long + row].panel.corners;
        let tips = [
            corners(0, long - 1)[1],
            corners(self.strips() - 1, long - 1)[3],
        ];
        let wide = |strip: usize| {
            let [from, _, to, _] = corners(strip, 0);
            from.distance(to)
        };
        let whole: f32 = (0..self.strips()).map(wide).sum();
        let own = corners(strip, row);
        let low = v * (1.0 - self.panels[index].panel.hang * 4.0 * u * (1.0 - u));
        let mut holds = Vec::new();
        for (line, part, ends) in [(strip, 1.0 - u, [0, 1]), (strip + 1, u, [2, 3])] {
            for (corner, part) in [(ends[0], part * (1.0 - low)), (ends[1], part * low)] {
                let p = own[corner];
                if line == 0 || line == self.strips() {
                    holds.push((p, part));
                    continue;
                }
                let from = corners(line, 0)[0];
                let at = (0..line).map(wide).sum::<f32>() / whole.max(1e-9);
                let to = tips[0].lerp(tips[1], at);
                let far = (from.distance(p) / from.distance(to).max(1e-9)).min(1.0);
                holds.push((from, part * (1.0 - far)));
                holds.push((tips[0], part * far * (1.0 - at)));
                holds.push((tips[1], part * far * at));
            }
        }
        holds.retain(|(_, part)| *part > 0.0);
        holds
    }

    /// Where a spot is, which way the front faces there, and half of how thick the skin is.
    fn place(&self, spot: Spot) -> (Vec3, Vec3, f32) {
        let (index, u, v) = self.at(spot);
        let panel = &self.panels[index].panel;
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
        let mut across = vec![0.0];
        for (strip, columns) in self.columns.iter().enumerate() {
            across.extend((1..=*columns).map(|k| strip as f32 + k as f32 / *columns as f32));
        }
        let (wide, long) = (across.len() - 1, lines.len() - 1);
        let mut names = HashMap::default();
        let mut spots = Vec::new();
        let mut mesh = Mesh::default();
        for side in [1.0, -1.0] {
            let mut point = |x: usize, y: usize| {
                let is_rim = x == 0 || y == 0 || x == wide || y == long;
                let side = if is_rim { 0.0 } else { side };
                *names.entry((x, y, side as i32)).or_insert_with(|| {
                    spots.push(Spot {
                        across: across[x],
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
