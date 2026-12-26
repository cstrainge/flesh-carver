use glam::{Mat3, Quat, Vec3};

use crate::Field;

/// The most things in one row.
const MOST: usize = 60;

/// A line drawn on the resting skin, to put things along: plates, spines or teeth.
///
/// Anything can go in a row. [`spots`](Self::spots) says where each one goes, which way it
/// faces and how big it is.
#[derive(Clone, Debug)]
pub struct Row {
    line: Vec<Vec3>,
    step: f32,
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
        }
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
        let from = *self.line.last().expect("a row has a start");
        let steps = (from.distance(to) / self.step) as usize;
        for i in 1..=steps {
            let p = flesh.settle_at_rest(from.lerp(to, i as f32 / steps as f32));
            self.line.push(p);
        }
    }

    pub fn length(&self) -> f32 {
        self.line
            .windows(2)
            .map(|ends| ends[0].distance(ends[1]))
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
        let p = flesh.settle_at_rest(self.point(at));
        let out = flesh.normal_at_rest(p);
        let around = around.max(self.step);
        let way = self.point(at + around) - self.point((at - around).max(0.0));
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
    fn point(&self, mut at: f32) -> Vec3 {
        for ends in self.line.windows(2) {
            let long = ends[0].distance(ends[1]);
            if at <= long {
                return ends[0].lerp(ends[1], at / long.max(1e-9));
            }
            at -= long;
        }
        *self.line.last().expect("a row has a start")
    }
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
}
