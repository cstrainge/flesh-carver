use glam::{Vec2, Vec2Swizzles};
use rayon::prelude::*;

use crate::unwrap::{Flat, cells};

/// Cells along each side of the square that islands are packed in.
const SIDE: usize = 256;
/// Empty space around each island, in those cells, so that no color bleeds into another.
const GAP: f32 = 0.75;
/// Tries at making everything a bit larger.
const TRIES: usize = 9;
/// How much larger everything has to get for islands to be tilted.
const WORTH_IT: f32 = 1.12;

type Row = [u64; SIDE / 64];

/// Cells that an island takes, from its lowest corner.
struct Mask {
    rows: Vec<Row>,
    wide: usize,
}

struct Island {
    /// The turn that its quads were given.
    tilt: Vec2,
    quads: Vec<[Vec2; 4]>,
    low: Vec2,
    size: Vec2,
    area: f32,
}

impl Island {
    fn new(mut quads: Vec<[Vec2; 4]>, tilt: Vec2) -> Self {
        let points = quads.iter_mut().flatten();
        points.for_each(|p| *p = tilt.rotate(*p));
        let points = quads.iter().flatten();
        let low = points.clone().copied().fold(Vec2::INFINITY, Vec2::min);
        let size = points.copied().fold(Vec2::NEG_INFINITY, Vec2::max) - low;
        Self {
            tilt,
            area: size.x * size.y,
            quads,
            low,
            size,
        }
    }

    /// The same, turned so that it fits the smallest box.
    fn tightest(&self) -> Self {
        const TURNS: usize = 18;
        let all = (0..TURNS).map(|i| {
            let angle = std::f32::consts::FRAC_PI_2 * i as f32 / TURNS as f32;
            Self::new(self.quads.clone(), Vec2::from_angle(angle))
        });
        let best = all.min_by(|a, b| a.area.total_cmp(&b.area));
        best.expect("there are some turns")
    }
}

/// Puts the islands of all pieces next to each other in a square from 0 to 1, all at the
/// same scale. Every piece has versions from the finest on.
pub(crate) fn pack(pieces: &mut [Vec<Vec<Flat>>]) {
    let mut islands: Vec<Island> = Vec::new();
    let mut firsts = Vec::new();
    for versions in pieces.iter() {
        firsts.push(islands.len());
        let flats = versions.iter().flatten();
        let count = flats.clone().map(|flat| flat.island as usize + 1).max();
        let mut quads = vec![Vec::new(); count.unwrap_or(0)];
        flats.for_each(|flat| quads[flat.island as usize].push(flat.corners));
        islands.extend(quads.into_iter().map(|quads| Island::new(quads, Vec2::X)));
    }
    // Upright islands are nice to paint on, but not if half the square stays empty.
    let tilted: Vec<Island> = islands.par_iter().map(Island::tightest).collect();
    let [upright, tilted] = [islands, tilted].map(|islands| (packed(&islands), islands));
    let better = if tilted.0.1 > WORTH_IT * upright.0.1 {
        tilted
    } else {
        upright
    };
    let ((places, scale), islands) = better;
    for (versions, first) in pieces.iter_mut().zip(firsts) {
        for flat in versions.iter_mut().flatten() {
            let which = first + flat.island as usize;
            let (is_turned, at) = places[which];
            let island = &islands[which];
            flat.corners = flat.corners.map(|p| {
                let p = turned(island, island.tilt.rotate(p), is_turned);
                (p * scale + at) / SIDE as f32
            });
        }
    }
}

/// Where each island goes, and by how much they can all be scaled.
fn packed(islands: &[Island]) -> (Vec<(bool, Vec2)>, f32) {
    let area: f32 = islands.iter().map(|island| island.area).sum();
    if area <= 0.0 {
        return (vec![(false, Vec2::ZERO); islands.len()], 0.0);
    }
    let mut order: Vec<usize> = (0..islands.len()).collect();
    order.sort_by(|a, b| islands[*b].area.total_cmp(&islands[*a].area));

    // Cells per meter. The first always fits in the end.
    let mut low = 0.5 * SIDE as f32 / area.sqrt();
    let mut places = loop {
        if let Some(places) = place(islands, &order, low) {
            break places;
        }
        low *= 0.8;
    };
    let mut high = 1.6 * SIDE as f32 / area.sqrt();
    for _ in 0..TRIES {
        let scale = 0.5 * (low + high);
        match place(islands, &order, scale) {
            Some(better) => (places, low) = (better, scale),
            None => high = scale,
        }
    }
    (places, low)
}

/// A point of an island from its lowest corner, turned by a quarter or not.
fn turned(island: &Island, p: Vec2, is_turned: bool) -> Vec2 {
    let p = p - island.low;
    if is_turned {
        Vec2::new(island.size.y - p.y, p.x)
    } else {
        p
    }
}

/// Puts one island after the other where it is lowest, and returns where they are, or
/// nothing if one does not fit.
fn place(islands: &[Island], order: &[usize], scale: f32) -> Option<Vec<(bool, Vec2)>> {
    let edge = GAP.ceil() + 0.5;
    let masks: Vec<[Option<Mask>; 2]> = islands
        .par_iter()
        .map(|island| [false, true].map(|is_turned| mask(island, is_turned, scale, edge)))
        .collect();
    let mut taken = vec![Row::default(); SIDE];
    let mut places = vec![(false, Vec2::ZERO); islands.len()];
    for which in order {
        let spots = masks[*which].iter().enumerate().filter_map(|(turn, mask)| {
            let mask = mask.as_ref()?;
            let (x, y) = spot(mask, &taken)?;
            Some((y + mask.rows.len(), turn, x, y, mask))
        });
        let (_, turn, x, y, mask) = spots.min_by_key(|spot| (spot.0, spot.1))?;
        for (row, own) in taken[y..].iter_mut().zip(&mask.rows) {
            let own = shifted(own, x);
            row.iter_mut().zip(own).for_each(|(row, own)| *row |= own);
        }
        places[*which] = (turn == 1, Vec2::new(x as f32, y as f32) + edge);
    }
    Some(places)
}

fn mask(island: &Island, is_turned: bool, scale: f32, edge: f32) -> Option<Mask> {
    let size = if is_turned {
        island.size.yx()
    } else {
        island.size
    };
    let [wide, high] = (size * scale + 2.0 * edge)
        .to_array()
        .map(|v| v.ceil() as usize);
    if wide > SIDE || high > SIDE {
        return None;
    }
    let mut rows = vec![Row::default(); high];
    for quad in &island.quads {
        let corners = quad.map(|p| turned(island, p, is_turned) * scale + edge);
        // Half a cell more, because a corner may be anywhere in it.
        cells(corners, GAP + 0.5, |x, y| {
            let (x, y) = (x.max(0) as usize, y.max(0) as usize);
            if x < wide && y < high {
                rows[y][x / 64] |= 1 << (x % 64);
            }
        });
    }
    Some(Mask { rows, wide })
}

fn shifted(row: &Row, by: usize) -> Row {
    let (words, bits) = (by / 64, by % 64);
    std::array::from_fn(|i| {
        let word = |i: Option<usize>| i.map_or(0, |i| row[i]);
        let low = word(i.checked_sub(words)) << bits;
        let over = word(i.checked_sub(words + 1));
        low | if bits > 0 { over >> (64 - bits) } else { 0 }
    })
}

/// The lowest place where a mask is on nothing else, and there the one furthest left.
fn spot(mask: &Mask, taken: &[Row]) -> Option<(usize, usize)> {
    let ways: Vec<Vec<Row>> = (0..=SIDE - mask.wide)
        .map(|x| mask.rows.iter().map(|row| shifted(row, x)).collect())
        .collect();
    let is_free = |rows: &[Row], y: usize| {
        let mut both = rows.iter().zip(&taken[y..]);
        both.all(|(own, row)| own.iter().zip(row).all(|(a, b)| a & b == 0))
    };
    (0..=SIDE - mask.rows.len()).find_map(|y| {
        let x = ways.iter().position(|rows| is_free(rows, y))?;
        Some((x, y))
    })
}
