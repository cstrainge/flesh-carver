use glam::{DVec2, DVec3};
use rayon::prelude::*;

/// Lays a piece of surface that has a single edge flat, stretching it as little as it can
/// and never folding it over. How bad a triangle is counts how much it was stretched and
/// how much it was squeezed (its symmetric Dirichlet energy).
pub(crate) struct Sheet {
    triangles: Vec<Triangle>,
    /// The points next to each, with how firmly they hold on to each other.
    near: Vec<Vec<(usize, f64)>>,
    /// The sum of those.
    firm: Vec<f64>,
}

struct Triangle {
    corners: [usize; 3],
    /// How each corner adds to the slope of a value over the triangle as it was.
    slopes: [DVec2; 3],
    area: f64,
}

/// How far a flat triangle is from its shape on the surface.
#[derive(Clone, Copy, Default)]
struct Change {
    /// Where one step along each axis of the triangle goes.
    x: DVec2,
    y: DVec2,
}

impl Change {
    fn det(self) -> f64 {
        self.x.perp_dot(self.y)
    }

    fn square(self) -> f64 {
        self.x.length_squared() + self.y.length_squared()
    }

    /// 4 if nothing changed.
    fn badness(self) -> f64 {
        let det = self.det();
        if det <= 0.0 {
            return f64::INFINITY;
        }
        self.square() * (1.0 + 1.0 / (det * det))
    }

    /// The most that any line got longer or shorter, as a factor.
    fn stretch(self) -> f64 {
        let (sum, det) = (self.square(), self.det());
        let root = (sum * sum - 4.0 * det * det).max(0.0).sqrt();
        let long = (0.5 * (sum + root)).sqrt();
        let short = det.abs() / long.max(1e-12);
        long.max(1.0 / short.max(1e-12))
    }
}

impl Sheet {
    pub(crate) fn new(points: &[DVec3], quads: &[[usize; 4]]) -> Self {
        // Both ways to cut a quad in two count, so that neither is favored.
        let halves = quads
            .iter()
            .flat_map(|[a, b, c, d]| [[*a, *b, *c], [*a, *c, *d], [*b, *c, *d], [*b, *d, *a]]);
        let whole: f64 = quads
            .iter()
            .map(|q| {
                let [a, b, c, d] = q.map(|i| points[i]);
                0.5 * (c - a).cross(d - b).length()
            })
            .sum();
        let least = 1e-4 * whole / quads.len().max(1) as f64;
        let mut near: Vec<Vec<(usize, f64)>> = vec![Vec::new(); points.len()];
        let mut triangles = Vec::new();
        for corners in halves {
            let [a, b, c] = corners.map(|i| points[i]);
            let (ab, ac) = (b - a, c - a);
            let long = ab.length().max(1e-9);
            let way = ab / long;
            let along = ac.dot(way);
            // Slivers are taken for a bit wider than they are.
            let high = (ac - way * along).length().max(2.0 * least / long);
            let flat = [DVec2::ZERO, DVec2::new(long, 0.0), DVec2::new(along, high)];
            let twice = long * high;
            let slopes = std::array::from_fn(|k| {
                let side = flat[(k + 2) % 3] - flat[(k + 1) % 3];
                side.perp() / twice
            });
            let area = 0.25 * twice;
            for k in 0..3 {
                let (i, j) = (corners[k], corners[(k + 1) % 3]);
                let slopes: &[DVec2; 3] = &slopes;
                let pull = (-slopes[k].dot(slopes[(k + 1) % 3])).max(0.1 / twice) * area;
                for (i, j) in [(i, j), (j, i)] {
                    match near[i].iter_mut().find(|(other, _)| *other == j) {
                        Some((_, sum)) => *sum += pull,
                        None => near[i].push((j, pull)),
                    }
                }
            }
            triangles.push(Triangle {
                corners,
                slopes,
                area,
            });
        }
        let firm = near.iter().map(|near| near.iter().map(|n| n.1).sum());
        Self {
            firm: firm.collect(),
            triangles,
            near,
        }
    }

    fn change(&self, triangle: &Triangle, flat: &[DVec2]) -> Change {
        let mut change = Change::default();
        for (i, slope) in triangle.corners.iter().zip(triangle.slopes) {
            change.x += flat[*i] * slope.x;
            change.y += flat[*i] * slope.y;
        }
        change
    }

    fn badness(&self, flat: &[DVec2]) -> f64 {
        let all = self.triangles.iter();
        all.map(|t| t.area * self.change(t, flat).badness()).sum()
    }

    /// Puts the edge on a circle and every other point in the middle of its neighbors,
    /// which folds nothing.
    pub(crate) fn start(&self, points: &[DVec3], edge: &[usize]) -> Vec<DVec2> {
        let area: f64 = self.triangles.iter().map(|t| t.area).sum();
        let radius = (area / std::f64::consts::PI).sqrt();
        let long = |i: usize| points[edge[i]].distance(points[edge[(i + 1) % edge.len()]]);
        let whole: f64 = (0..edge.len()).map(long).sum();
        let mut flat = vec![DVec2::ZERO; points.len()];
        let mut is_free = vec![true; points.len()];
        let mut along = 0.0;
        // Even steps are mixed in, because points that are too close are hard to part.
        for (i, point) in edge.iter().enumerate() {
            let part = 0.5 * along / whole.max(1e-12) + 0.5 * i as f64 / edge.len() as f64;
            flat[*point] = DVec2::from_angle(std::f64::consts::TAU * part) * radius;
            is_free[*point] = false;
            along += long(i);
        }
        let mean = |values: &[DVec2], i: usize| {
            // Firmly held ones count more, or small quads would grow and large ones shrink.
            let near = self.near[i].iter().map(|(n, firm)| values[*n] * *firm);
            near.sum::<DVec2>() / self.firm[i]
        };
        for _ in 0..20_000 {
            let mut most: f64 = 0.0;
            for i in (0..flat.len()).filter(|i| is_free[*i]) {
                let way = mean(&flat, i) - flat[i];
                flat[i] += way * 1.6;
                most = most.max(way.length_squared());
            }
            if most.sqrt() < 1e-7 * radius {
                break;
            }
        }
        flat
    }

    /// Makes it better step by step, and returns whether nothing is folded.
    pub(crate) fn relax(&self, flat: &mut Vec<DVec2>, rounds: usize) -> bool {
        let mut badness = self.badness(flat);
        if !badness.is_finite() {
            return false;
        }
        let mut last = flat.clone();
        for round in 0..rounds {
            // Going on a bit in the same way as before gets there much sooner.
            let swing = 0.9 * (round as f64 / (round as f64 + 5.0));
            let ahead: Vec<DVec2> = flat
                .iter()
                .zip(&last)
                .map(|(p, q)| *p + (*p - *q) * swing)
                .collect();
            let from = if self.badness(&ahead) < 1.05 * badness {
                ahead
            } else {
                flat.clone()
            };
            let slope = self.slope(&from);
            let way = self.solve(&slope);
            let gain: f64 = slope.iter().zip(&way).map(|(a, b)| a.dot(*b)).sum();
            let here = self.badness(&from);
            let mut step = (0.9 * self.farthest(&from, &way)).min(1.0);
            let mut better = None;
            for _ in 0..30 {
                let there: Vec<DVec2> = from
                    .iter()
                    .zip(&way)
                    .map(|(p, way)| *p - *way * step)
                    .collect();
                let badness = self.badness(&there);
                if badness < here - 1e-4 * step * gain {
                    better = Some((there, badness));
                    break;
                }
                step *= 0.6;
            }
            let Some((there, now)) = better else {
                break;
            };
            let is_done = (badness - now).abs() < 1e-6 * badness;
            last = std::mem::replace(flat, there);
            badness = now;
            if is_done {
                break;
            }
        }
        true
    }

    /// How the badness grows with every point.
    fn slope(&self, flat: &[DVec2]) -> Vec<DVec2> {
        let mut slope = vec![DVec2::ZERO; flat.len()];
        for triangle in &self.triangles {
            let change = self.change(triangle, flat);
            let (det, square) = (change.det(), change.square());
            let same = 2.0 * (1.0 + 1.0 / (det * det));
            let turned = -2.0 * square / (det * det * det);
            // The determinant grows with x this way, and with y the other.
            let x = change.x * same - change.y.perp() * turned;
            let y = change.y * same + change.x.perp() * turned;
            for (i, s) in triangle.corners.iter().zip(triangle.slopes) {
                slope[*i] += (x * s.x + y * s.y) * triangle.area;
            }
        }
        slope
    }

    /// Spreads a pull on some points over all, as if they hung together by springs
    /// (conjugate gradients).
    fn solve(&self, pull: &[DVec2]) -> Vec<DVec2> {
        let count = pull.len();
        // One of all the places it could be, or it would drift.
        let hold = 1e-6 * self.firm.iter().sum::<f64>() / count as f64;
        let apply = |x: &[DVec2]| -> Vec<DVec2> {
            let row = |i: usize| {
                let near = self.near[i].iter().map(|(n, firm)| x[*n] * *firm);
                x[i] * (self.firm[i] + hold) - near.sum::<DVec2>()
            };
            (0..count)
                .into_par_iter()
                .with_min_len(512)
                .map(row)
                .collect()
        };
        let dot =
            |a: &[DVec2], b: &[DVec2]| -> DVec2 { a.iter().zip(b).map(|(a, b)| *a * *b).sum() };
        let ratio = |a: DVec2, b: DVec2| DVec2::new(a.x / b.x.max(1e-300), a.y / b.y.max(1e-300));
        let scaled = |r: &[DVec2]| -> Vec<DVec2> {
            r.iter()
                .zip(&self.firm)
                .map(|(r, f)| *r / (*f + hold))
                .collect()
        };
        let mut x = vec![DVec2::ZERO; count];
        let mut rest = pull.to_vec();
        let mut z = scaled(&rest);
        let mut way = z.clone();
        let mut size = dot(&rest, &z);
        let first = size;
        for _ in 0..400 {
            let there = apply(&way);
            let step = ratio(size, dot(&way, &there));
            for i in 0..count {
                x[i] += way[i] * step;
                rest[i] -= there[i] * step;
            }
            z = scaled(&rest);
            let now = dot(&rest, &z);
            if now.x <= 1e-5 * first.x && now.y <= 1e-5 * first.y {
                break;
            }
            let keep = ratio(now, size);
            for i in 0..count {
                way[i] = z[i] + way[i] * keep;
            }
            size = now;
        }
        x
    }

    /// How far all points can go against this way until a triangle is flat.
    fn farthest(&self, flat: &[DVec2], way: &[DVec2]) -> f64 {
        let limits = self.triangles.iter().map(|triangle| {
            let [a, b, c] = triangle.corners;
            let (p, q) = (flat[b] - flat[a], flat[c] - flat[a]);
            let (dp, dq) = (way[a] - way[b], way[a] - way[c]);
            let square = dp.perp_dot(dq);
            let line = p.perp_dot(dq) + dp.perp_dot(q);
            let now = p.perp_dot(q);
            if square.abs() < 1e-18 {
                return if line < 0.0 {
                    -now / line
                } else {
                    f64::INFINITY
                };
            }
            let under = line * line - 4.0 * square * now;
            if under < 0.0 {
                return f64::INFINITY;
            }
            let half = -0.5 * (line + under.sqrt().copysign(line));
            let roots = [half / square, now / half];
            let ahead = roots.into_iter().filter(|t| *t > 0.0);
            ahead.fold(f64::INFINITY, f64::min)
        });
        limits.fold(f64::INFINITY, f64::min)
    }

    /// How much the surface around each point was stretched or squeezed, 1 if not at all.
    pub(crate) fn stretches(&self, flat: &[DVec2]) -> Vec<f64> {
        let mut sums = vec![(0.0, 0.0); flat.len()];
        for triangle in &self.triangles {
            let stretch = self.change(triangle, flat).stretch().min(1e3);
            for i in triangle.corners {
                sums[i].0 += stretch * triangle.area;
                sums[i].1 += triangle.area;
            }
        }
        sums.into_iter().map(|(sum, area)| sum / area).collect()
    }
}
