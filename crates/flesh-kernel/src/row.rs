use glam::{Mat3, Quat, Vec3};

use crate::{Field, Part};

/// The most things in one row.
const MOST: usize = 60;

/// A line drawn on the resting skin, to put things along: plates, spines or teeth.
///
/// Anything can go in a row. [`spots`](Self::spots) says where each one goes, which way it
/// faces and how big it is.
#[derive(Clone, Debug)]
pub struct Row {
    /// What was drawn.
    line: Vec<Vec3>,
    step: f32,
    /// The radius of a limb that is hard to draw on.
    thin: f32,
    /// Where the row really goes.
    path: Vec<Step>,
}

/// A point of a row's path.
#[derive(Clone, Copy, Debug)]
struct Step {
    at: Vec3,
    /// Which way things stand here, if that is not simply out of the skin.
    out: Option<Vec3>,
}

/// How the things in a row follow each other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spacing {
    /// How long the first one is along the row, in meters.
    pub length: f32,
    /// How much of its length lies over the next, up to 0.8. Below zero there is a gap.
    pub overlap: f32,
    /// How big one at the end of the line is, compared with the first.
    pub end: f32,
}

/// A place in a row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// On the resting skin.
    pub at: Vec3,
    /// From its own frame to the world. There, y goes along the row and z out of the body.
    pub turn: Quat,
    /// Compared with the first.
    pub size: f32,
}

impl Row {
    /// Starts a row at a point on the resting skin. `step` is how fine the line is, such
    /// as an eighth of what goes there.
    pub fn new(at: Vec3, step: f32) -> Self {
        Self {
            line: vec![at],
            step: step.max(1e-4),
            thin: 0.0,
            path: vec![Step { at, out: None }],
        }
    }

    /// How thin a limb has to be, by its radius, to make it hard to draw a straight line
    /// along it. Rows run straight along the limb, on the side where they start, if the
    /// line goes about that way. On a thin one it may stray more. A line that goes around
    /// stays as it was drawn.
    pub fn thin_below(mut self, radius: f32) -> Self {
        self.thin = radius;
        self
    }

    /// Goes on to a point near the resting skin. Going back takes away what was drawn.
    pub fn draw(&mut self, flesh: &Field, to: Vec3) {
        let to = flesh.settle_at_rest(to);
        let recent = self.line.len().saturating_sub(4);
        let back = self.line[..recent]
            .iter()
            .position(|p| p.distance(to) < 1.5 * self.step);
        if let Some(i) = back {
            self.line.truncate(i + 1);
        }
        let from = self.end();
        let steps = (from.distance(to) / self.step) as usize;
        for i in 1..=steps {
            let p = flesh.settle_at_rest(from.lerp(to, i as f32 / steps as f32));
            self.line.push(p);
        }
        self.path = self.straight(flesh).unwrap_or_else(|| {
            let drawn = self.line.iter().map(|at| Step { at: *at, out: None });
            drawn.collect()
        });
    }

    /// The way along the bones under the line, if it goes about that way.
    fn straight(&self, flesh: &Field) -> Option<Vec<Step>> {
        let bones: Vec<&Part> = flesh.parts().iter().filter(|p| !p.is_muscle).collect();
        let nearest = |p: Vec3| {
            let away = |i: &usize| bones[*i].rest.distance(p).value;
            (0..bones.len()).min_by(|a, b| away(a).total_cmp(&away(b)))
        };
        let axis_at = |bone: usize, t: f32| {
            let bone = &bones[bone].rest;
            bone.start().lerp(bone.end(), t)
        };
        // How far along a bone a point is, square to it.
        let along = |bone: usize, p: Vec3| {
            let line = axis_at(bone, 1.0) - axis_at(bone, 0.0);
            let t = (p - axis_at(bone, 0.0)).dot(line) / line.length_squared().max(1e-12);
            t.clamp(0.0, 1.0)
        };
        let radius = |bone: usize, p: Vec3| p.distance(axis_at(bone, along(bone, p)));
        let is_thin = |bone: usize, p: Vec3| radius(bone, p) < self.thin;

        // The bones from the start to the end, without detours. Whatever does not go on
        // from the last one, such as a spine on the limb, is only passed over.
        let from = *self.line.first()?;
        let first = nearest(from)?;
        let mut chain = vec![first];
        let mut to = from;
        for p in &self.line {
            let bone = nearest(*p)?;
            let last = *chain.last()?;
            if let Some(i) = chain.iter().position(|b| *b == bone) {
                chain.truncate(i + 1);
            } else if joined(bones[last], bones[bone]).is_some() {
                chain.push(bone);
            } else {
                continue;
            }
            to = *p;
        }
        let last = self.end();
        // On something broad a slanted line may well be meant.
        let slant = match is_thin(first, from) && is_thin(nearest(last)?, last) {
            true => 1.0,
            false => 1.0 / 3.0,
        };

        // From where to where it goes on each of them.
        let mut spans = Vec::new();
        let mut enter = along(first, from);
        for (i, bone) in chain.iter().enumerate() {
            let (leave, next) = match chain.get(i + 1) {
                Some(next) => {
                    let [leave, next] = joined(bones[*bone], bones[*next])?;
                    (leave, next)
                }
                None => (along(*bone, to), 0.0),
            };
            spans.push((*bone, enter, leave));
            enter = next;
        }

        let around = |bone: usize, p: Vec3| {
            let [_, axis, _] = bones[bone].rest.frame();
            let way = p - axis_at(bone, along(bone, p));
            let side = way.reject_from_normalized(axis);
            // At the very end of a limb there is no side to keep to.
            (side.length() > 0.3 * way.length()).then(|| side.normalize())
        };
        let mut out = around(first, from)?;
        let mut before: Option<Vec3> = None;
        let mut path = vec![Step {
            at: from,
            out: Some(out),
        }];
        let mut length = 0.0;
        for (bone, enter, leave) in spans {
            let rest = &bones[bone].rest;
            let [_, axis, _] = rest.frame();
            let way = if leave < enter { -axis } else { axis };
            if let Some(before) = before {
                out = Quat::from_rotation_arc(before, way) * out;
            }
            before = Some(way);
            let long = (leave - enter).abs() * rest.length();
            length += long;
            let steps = (long / self.step).ceil().max(1.0) as usize;
            let mut piece = Vec::with_capacity(steps + 1);
            for i in 0..=steps {
                let foot = axis_at(bone, enter + (leave - enter) * i as f32 / steps as f32);
                // Straight up to the skin, which may be a muscle's.
                let own = -rest.distance(foot).value;
                let mut height = own;
                for _ in 0..12 {
                    let away = flesh.body_at_rest(foot + out * height);
                    height = (height - away).clamp(0.0, 2.0 * own);
                }
                // In a bend it runs into the other bone.
                if flesh.body_at_rest(foot + out * height) < -0.05 * own {
                    continue;
                }
                piece.push(Step {
                    at: flesh.settle_at_rest(foot + out * height),
                    out: Some(out),
                });
            }
            // On the inside of a bend, the two lines cross before they end. On the outside
            // their ends are the closest.
            if piece.is_empty() {
                continue;
            }
            let pairs = (0..path.len()).flat_map(|i| (0..piece.len()).map(move |j| (i, j)));
            let gap = |(i, j): (usize, usize)| path[i].at.distance_squared(piece[j].at);
            let (i, j) = pairs.min_by(|a, b| gap(*a).total_cmp(&gap(*b)))?;
            path.truncate(i + 1);
            for step in piece.drain(j..) {
                self.go_on(flesh, &mut path, step);
            }
        }
        let end = *chain.last()?;
        let end_out = around(end, to).unwrap_or(out);
        (length * slant > radius(end, to) * out.angle_between(end_out)).then_some(path)
    }

    /// Adds a step to a path, with more on the way there if that is far.
    fn go_on(&self, flesh: &Field, path: &mut Vec<Step>, to: Step) {
        let from = path[path.len() - 1];
        let steps = (from.at.distance(to.at) / self.step) as usize;
        for i in 1..steps {
            let t = i as f32 / steps as f32;
            path.push(Step {
                at: flesh.settle_at_rest(from.at.lerp(to.at, t)),
                out: from
                    .out
                    .zip(to.out)
                    .map(|(a, b)| a.lerp(b, t).normalize_or(b)),
            });
        }
        path.push(to);
    }

    /// Where the line has got to.
    pub fn end(&self) -> Vec3 {
        *self.line.last().expect("a row has a start")
    }

    pub fn length(&self) -> f32 {
        self.path
            .windows(2)
            .map(|ends| ends[0].at.distance(ends[1].at))
            .sum()
    }

    /// The places of all that fits. The first is where the line starts.
    pub fn spots(&self, flesh: &Field, spacing: Spacing) -> Vec<Spot> {
        let total = self.length();
        let size = |at: f32| 1.0 + (spacing.end - 1.0) * (at / total.max(1e-9)).min(1.0);
        let apart = (1.0 - spacing.overlap.min(0.8)) * spacing.length.max(self.step);
        let mut spots = Vec::new();
        let mut at = 0.0;
        while at <= total && spots.len() < MOST {
            let size_here = size(at).max(0.02);
            spots.push(self.spot(flesh, at, 0.5 * spacing.length * size_here, size_here));
            // Halfway between what this one and the next need.
            let mut next = at + apart * size_here;
            for _ in 0..4 {
                next = at + apart * 0.5 * (size_here + size(next).max(0.02));
            }
            at = next;
        }
        spots
    }

    /// `around` is how far to look both ways for the direction of the line.
    fn spot(&self, flesh: &Field, at: f32, around: f32, size: f32) -> Spot {
        let Step { at: p, out } = self.point(at);
        let p = flesh.settle_at_rest(p);
        let out = out.unwrap_or_else(|| flesh.normal_at_rest(p));
        let around = around.max(self.step);
        let way = self.point(at + around).at - self.point((at - around).max(0.0)).at;
        let way = way
            .reject_from_normalized(out)
            .try_normalize()
            .unwrap_or_else(|| out.any_orthonormal_vector());
        Spot {
            at: p,
            turn: Quat::from_mat3(&Mat3::from_cols(way.cross(out), way, out)).normalize(),
            size,
        }
    }

    /// The point so far along the line.
    fn point(&self, mut at: f32) -> Step {
        for ends in self.path.windows(2) {
            let [a, b] = [ends[0], ends[1]];
            let long = a.at.distance(b.at);
            if at <= long {
                let t = at / long.max(1e-9);
                return Step {
                    at: a.at.lerp(b.at, t),
                    out: a.out.zip(b.out).map(|(a, b)| a.lerp(b, t).normalize_or(b)),
                };
            }
            at -= long;
        }
        *self.path.last().expect("a row has a start")
    }
}

/// Which ends of two bones are at the same joint, as 0 or 1 along each.
fn joined(a: &Part, b: &Part) -> Option<[f32; 2]> {
    let ends = |part: &Part| [(part.rest.start(), 0.0), (part.rest.end(), 1.0)];
    let pairs = ends(a).into_iter().flat_map(|a| ends(b).map(|b| (a, b)));
    let mut same = pairs.filter(|((a, _), (b, _))| a.distance(*b) < 1e-4);
    same.next().map(|((_, a), (_, b))| [a, b])
}

impl Spacing {
    /// How steep plates have to stand to lie over the next one without cutting into it.
    /// `thickness` is half of how thick the first is.
    pub fn lift(&self, thickness: f32) -> f32 {
        let apart = (1.0 - self.overlap.min(0.8)) * self.length;
        match self.overlap > 0.0 {
            true => 2.3 * thickness / apart.max(1e-6),
            false => 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Armature, Bone, Joint};

    fn trunk() -> Field {
        let mut body = Armature::new("root", Joint::new(Vec3::ZERO, 0.1, 0.0));
        body.grow(
            Armature::ROOT,
            "top",
            Joint::new(Vec3::Y, 0.1, 0.0),
            Bone::default(),
        );
        body.compile().unwrap()
    }

    fn drawn(flesh: &Field, to: f32) -> Row {
        let mut row = Row::new(Vec3::new(0.0, 0.1, 0.1), 0.01);
        for i in 1..=20 {
            let y = 0.1 + (to - 0.1) * i as f32 / 20.0;
            row.draw(flesh, Vec3::new(0.0, y, 0.1));
        }
        row
    }

    #[test]
    fn things_are_as_far_apart_as_they_are_long() {
        let flesh = trunk();
        let row = drawn(&flesh, 0.7);
        let spacing = Spacing {
            length: 0.1,
            overlap: 0.0,
            end: 1.0,
        };
        let spots = row.spots(&flesh, spacing);
        assert!((6..=7).contains(&spots.len()), "{}", spots.len());
        for (i, spot) in spots.iter().enumerate() {
            let place = Vec3::new(0.0, 0.1 + 0.1 * i as f32, 0.1);
            assert!(spot.at.distance(place) < 3e-3, "{spot:?}");
            assert!((spot.turn * Vec3::Y).dot(Vec3::Y) > 0.99);
            assert!((spot.turn * Vec3::Z).dot(Vec3::Z) > 0.99);
        }
        let closer = Spacing {
            overlap: 0.5,
            ..spacing
        };
        assert!(row.spots(&flesh, closer).len() >= 2 * spots.len() - 1);
        let smaller = row.spots(
            &flesh,
            Spacing {
                end: 0.5,
                ..spacing
            },
        );
        assert!(smaller.len() > spots.len());
        assert!(smaller.is_sorted_by(|a, b| a.size > b.size));
        assert!(smaller.last().unwrap().size < 0.6);
    }

    #[test]
    fn going_back_makes_it_shorter() {
        let flesh = trunk();
        let mut row = drawn(&flesh, 0.7);
        for i in 0..20 {
            row.draw(&flesh, Vec3::new(0.0, 0.7 - 0.02 * i as f32, 0.1));
        }
        assert!((row.length() - 0.22).abs() < 0.03, "{}", row.length());
    }

    /// A thin leg that runs along z and then bends down.
    fn leg() -> Field {
        let joint = |y, z| Joint::new(Vec3::new(0.0, y, z), 0.024, 0.02);
        let mut leg = Armature::new("hip", joint(0.0, 0.0));
        let knee = leg.grow(Armature::ROOT, "knee", joint(0.0, 0.3), Bone::default());
        leg.grow(knee, "foot", joint(-0.25, 0.4), Bone::default());
        leg.compile().unwrap()
    }

    const SPINES: Spacing = Spacing {
        length: 0.01,
        overlap: -1.6,
        end: 1.0,
    };

    #[test]
    fn a_shaky_line_along_a_thin_leg_is_a_straight_row() {
        let flesh = leg();
        let mut row = Row::new(Vec3::new(0.0, -0.024, 0.05), 0.00125).thin_below(0.04);
        // It wanders up the side of the leg and back, and past the knee.
        for i in 1..=60 {
            let i = i as f32;
            let angle = 0.9 + 0.7 * (0.8 * i).sin();
            let ring = Vec3::new(angle.sin(), -angle.cos(), 0.0) * 0.024;
            let z = 0.05 + 0.24 * (i / 40.0).min(1.0);
            let down = ((i - 40.0) / 20.0).max(0.0);
            row.draw(&flesh, ring + Vec3::new(0.0, -0.12 * down, z + 0.05 * down));
        }
        let spots = row.spots(&flesh, SPINES);
        // Along 0.25 and then 0.13, less what the inside of the bend cuts off.
        assert!((11..=16).contains(&spots.len()), "{}", spots.len());
        for spot in &spots {
            assert!(spot.at.x.abs() < 1e-3, "{spot:?}");
            assert!((spot.turn * Vec3::Z).x.abs() < 1e-3, "{spot:?}");
        }
        for pair in spots.windows(2) {
            let apart = pair[0].at.distance(pair[1].at);
            assert!((0.018..0.028).contains(&apart), "{apart}");
        }
        for spot in spots.iter().filter(|spot| spot.at.z < 0.24) {
            assert!((spot.turn * Vec3::Z).dot(-Vec3::Y) > 0.999, "{spot:?}");
        }
    }

    #[test]
    fn a_ring_around_a_thin_leg_stays_a_ring() {
        let flesh = leg();
        let mut row = Row::new(Vec3::new(0.0, -0.024, 0.15), 0.00125).thin_below(0.04);
        for i in 1..=30 {
            let (sin, cos) = (i as f32 * 0.1).sin_cos();
            row.draw(&flesh, Vec3::new(0.024 * sin, -0.024 * cos, 0.15));
        }
        assert!((row.length() - 0.072).abs() < 0.004, "{}", row.length());
    }
}
