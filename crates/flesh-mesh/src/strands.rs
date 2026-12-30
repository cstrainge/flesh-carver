//! Hair and feathers as something solid, for [prints](crate::Solid). A lock is a thick wisp
//! with furrows along it, and a feather is a blade with a shaft and barbs.

use flesh_kernel::Vec3;

/// A lock of hair or a feather.
#[derive(Clone, Debug, PartialEq)]
pub struct Strand {
    /// From its root to its tip, with how far it goes to the sides there.
    pub points: Vec<(Vec3, f32)>,
    /// The way to the side of a feather, which is flat.
    pub side: Option<Vec3>,
}

/// How thick the blade of a feather is, in thinnest radii, before the barbs are cut in.
const BLADE: f32 = 1.25;
/// How much of that the barbs take, and how far they are apart.
const BARB: f32 = 0.25;
const BARBS: f32 = 2.5;
/// How steeply barbs lean to the tip.
const LEAN: f32 = 0.8;
/// How thick the shaft is at the root.
const SHAFT: f32 = 1.9;
/// The same for the furrows of hair. Locks thinner than this have none.
const FURROW: f32 = 0.6;
const FURROWS: f32 = 2.6;
const PLAIN: f32 = 2.5;
/// How thick hair is at the root and at the tip at least, in the same measure. A spike prints
/// well up to a fine tip, because what is below holds it.
const SPIKE: [f32; 2] = [1.3, 0.55];
/// How many pieces the leaves of the tree have at most.
const LEAF: usize = 4;

/// A straight piece of a strand.
#[derive(Clone, Copy, Debug)]
struct Piece {
    ends: [Vec3; 2],
    wide: [f32; 2],
    sides: [Vec3; 2],
    kind: Kind,
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    /// With so many furrows, this deep where it is as thick as the last number says.
    Lock { furrows: f32, deep: f32, most: f32 },
    /// How far from its root it starts, and how thick the shaft is at both ends.
    Feather { from: f32, shaft: [f32; 2] },
}

#[derive(Debug)]
struct Node {
    /// Around the middle lines of all pieces in it.
    low: Vec3,
    high: Vec3,
    /// How far they go out from there at most.
    reach: f32,
    /// The pieces in a leaf. Otherwise, one half comes right after this node, and the other
    /// starts at the second number.
    pieces: Option<[usize; 2]>,
    other: usize,
}

/// All strands of a creature, for quick answers.
#[derive(Debug, Default)]
pub(crate) struct Strands {
    pieces: Vec<Piece>,
    nodes: Vec<Node>,
    least: f32,
}

impl Strands {
    /// None gets much thinner than `least`, in radius.
    pub(crate) fn new(strands: &[Strand], least: f32) -> Self {
        let mut all = Self {
            least,
            ..Self::default()
        };
        let mut pieces: Vec<Piece> = strands.iter().flat_map(|one| cut(one, least)).collect();
        if !pieces.is_empty() {
            all.plant(&mut pieces, 0);
        }
        all.pieces = pieces;
        all
    }

    /// Makes the tree over some pieces, the first of which has a number.
    fn plant(&mut self, pieces: &mut [Piece], first: usize) {
        let ends = || pieces.iter().flat_map(|piece| piece.ends);
        let low = ends().fold(Vec3::INFINITY, Vec3::min);
        let high = ends().fold(Vec3::NEG_INFINITY, Vec3::max);
        let reach = pieces.iter().map(|piece| piece.reach(self.least));
        let own = self.nodes.len();
        self.nodes.push(Node {
            low,
            high,
            reach: reach.fold(0.0, f32::max),
            pieces: (pieces.len() <= LEAF).then_some([first, first + pieces.len()]),
            other: 0,
        });
        if pieces.len() <= LEAF {
            return;
        }
        let axis = (high - low).max_position();
        let half = pieces.len() / 2;
        let place = |piece: &Piece| piece.ends[0][axis] + piece.ends[1][axis];
        pieces.select_nth_unstable_by(half, |a, b| place(a).total_cmp(&place(b)));
        let (near, far) = pieces.split_at_mut(half);
        self.plant(near, first);
        self.nodes[own].other = self.nodes.len();
        self.plant(far, first + half);
    }

    /// The corners of a box with all of them, if there are any.
    pub(crate) fn bounds(&self) -> Option<[Vec3; 2]> {
        let root = self.nodes.first()?;
        Some([root.low - root.reach, root.high + root.reach])
    }

    /// How far a point is from the nearest strand, below zero in one, or `away` if that is
    /// less.
    pub(crate) fn distance(&self, p: Vec3, mut away: f32) -> f32 {
        if self.nodes.is_empty() {
            return away;
        }
        let bound = |node: &Node| p.distance(p.clamp(node.low, node.high)) - node.reach;
        let mut open = vec![(bound(&self.nodes[0]), 0)];
        while let Some((nearest, i)) = open.pop() {
            if nearest >= away {
                continue;
            }
            let node = &self.nodes[i];
            if let Some([from, to]) = node.pieces {
                let pieces = self.pieces[from..to].iter();
                away = pieces.fold(away, |away, piece| away.min(piece.distance(p, self.least)));
                continue;
            }
            let mut halves = [i + 1, node.other].map(|i| (bound(&self.nodes[i]), i));
            // The nearer one goes first, and mostly rules out the other.
            halves.sort_by(|a, b| b.0.total_cmp(&a.0));
            open.extend(halves);
        }
        away
    }
}

/// The pieces of a strand.
fn cut(strand: &Strand, least: f32) -> Vec<Piece> {
    let mut points = strand.points.clone();
    points.dedup_by(|b, a| a.0.distance_squared(b.0) < 1e-14);
    if points.len() < 2 {
        return Vec::new();
    }
    // It has to hold on to the skin.
    let back = (points[0].0 - points[1].0).normalize_or_zero();
    points[0].0 += back * (2.0 * least);
    let ways: Vec<Vec3> = points
        .windows(2)
        .map(|pair| (pair[1].0 - pair[0].0).normalize_or(Vec3::Y))
        .collect();
    let mut side = strand
        .side
        .unwrap_or_else(|| ways[0].any_orthonormal_vector());
    let sides: Vec<Vec3> = (0..points.len())
        .map(|i| {
            // Turned as little as it takes from one point to the next.
            let along = (ways[i.max(1) - 1] + ways[i.min(ways.len() - 1)]).normalize_or(ways[0]);
            side = side
                .reject_from_normalized(along)
                .normalize_or(along.any_orthonormal_vector());
            side
        })
        .collect();
    let lengths: Vec<f32> = std::iter::once(0.0)
        .chain(points.windows(2).scan(0.0, |sum, pair| {
            *sum += pair[0].0.distance(pair[1].0);
            Some(*sum)
        }))
        .collect();
    let long = lengths[lengths.len() - 1];
    let most = points.iter().map(|(_, wide)| *wide).fold(least, f32::max);
    let is_plain = least == 0.0 || most < PLAIN * least;
    let furrows = std::f32::consts::TAU * most / (FURROWS * least).max(1e-9);
    let pieces = (0..points.len() - 1).map(|i| Piece {
        ends: [points[i].0, points[i + 1].0],
        wide: [i, i + 1].map(|i| {
            let t = lengths[i] / long.max(1e-9);
            let least = match strand.side {
                None => least * (SPIKE[0] + (SPIKE[1] - SPIKE[0]) * t),
                Some(_) => least,
            };
            points[i].1.max(least)
        }),
        sides: [sides[i], sides[i + 1]],
        kind: match strand.side {
            None => Kind::Lock {
                furrows: if is_plain { 0.0 } else { furrows.round() },
                deep: if is_plain { 0.0 } else { FURROW * least },
                most,
            },
            Some(_) => Kind::Feather {
                from: lengths[i],
                shaft: [i, i + 1]
                    .map(|i| least * (SHAFT + (BLADE - SHAFT) * lengths[i] / long.max(1e-9))),
            },
        },
    });
    pieces.collect()
}

impl Piece {
    /// How far it goes out from its middle line at most.
    fn reach(&self, least: f32) -> f32 {
        self.wide[0].max(self.wide[1]).max(SHAFT * least)
    }

    fn distance(&self, p: Vec3, least: f32) -> f32 {
        let [a, b] = self.ends;
        let way = b - a;
        let long = way.length().max(1e-12);
        let along = (p - a).dot(way) / long;
        let t = (along / long).clamp(0.0, 1.0);
        let off = p - a - way * t;
        let mix = |ends: [f32; 2]| ends[0] + (ends[1] - ends[0]) * t;
        let wide = mix(self.wide);
        let side = self.sides[0].lerp(self.sides[1], t);
        match self.kind {
            Kind::Lock {
                furrows,
                deep,
                most,
            } => {
                let away = off.length() - wide;
                // Furrows only take something off, and need no look from afar.
                if furrows == 0.0 || away > 0.0 || away < -2.0 * deep {
                    return away;
                }
                let up = way.cross(side) / long;
                let around = off.dot(up).atan2(off.dot(side));
                let deep = deep * (wide / most);
                away + deep * (0.5 + 0.5 * (furrows * around).cos())
            }
            Kind::Feather { from, shaft } => {
                let aside = off.dot(side);
                let up = (off - side * aside).length();
                let thick = BLADE * least;
                let out = (aside.abs() - (wide - thick)).max(0.0);
                let blade = out.hypot(up) - thick;
                let shaft = off.length() - mix(shaft);
                if blade > 0.0 || least == 0.0 {
                    return blade.min(shaft);
                }
                let barb = (from + along - LEAN * aside.abs()) / (BARBS * least);
                let barb = 0.5 + 0.5 * (barb * std::f32::consts::TAU).cos();
                (blade + BARB * least * barb).min(shaft)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tree_finds_the_nearest_strand() {
        let turn = |i: usize, k: f32| (i as f32 * k).sin();
        let strands: Vec<Strand> = (0..90)
            .map(|i| {
                let root = Vec3::new(turn(i, 1.7), turn(i, 2.9), turn(i, 4.3));
                let way = Vec3::new(turn(i, 5.1), turn(i, 6.7), 0.6) * 0.1;
                let points = (0..5).map(|k| (root + way * k as f32, 0.02 - 0.004 * k as f32));
                Strand {
                    points: points.collect(),
                    side: (i % 3 == 0).then_some(Vec3::X),
                }
            })
            .collect();
        let least = 0.004;
        let tree = Strands::new(&strands, least);
        let [low, high] = tree.bounds().unwrap();
        for i in 0..2000 {
            let p = Vec3::new(turn(i, 7.3), turn(i, 8.9), turn(i, 3.1)) * 1.2;
            let pieces = tree.pieces.iter().map(|piece| piece.distance(p, least));
            let nearest = pieces.fold(f32::INFINITY, f32::min);
            assert_eq!(tree.distance(p, f32::INFINITY), nearest);
            assert_eq!(tree.distance(p, 0.05), nearest.min(0.05));
            assert!(nearest > 0.0 || p.clamp(low, high) == p);
        }
    }
}
