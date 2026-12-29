//! Rows of feathers, which open and shut with the limb they are on.

use std::sync::Arc;

use glam::{Mat3, Quat, Vec3};

use crate::{
    Brush, Field, Scar, mirrored,
    scar::{bind, place, place_freely, turn_of},
};

/// The most feathers in one row.
pub const MOST_FEATHERS: u32 = 400;

/// How a feather lies.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quill {
    /// From its root to its tip.
    pub way: Vec3,
    /// Out of its flat side.
    pub flat: Vec3,
}

/// One feather of a [row](Scar::feathers).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Feather {
    pub root: Vec3,
    pub quill: Quill,
    /// How wide it is from its shaft to its edge.
    pub width: f32,
}

/// What a [`Scar`] knows about the feathers on it.
#[derive(Clone, Debug, PartialEq)]
pub struct FeatherRow {
    pub count: u32,
    /// One for each point of the row, in the frame of what holds that. Only those at both ends
    /// matter, but the others take their place where a limb is cut off.
    pub quills: Arc<[Quill]>,
}

impl Quill {
    pub(crate) fn turned(self, turn: Quat) -> Self {
        self.each(|p| turn * p)
    }

    /// The same with both of its directions changed.
    pub fn each(self, change: impl Fn(Vec3) -> Vec3) -> Self {
        Self {
            way: change(self.way),
            flat: change(self.flat),
        }
    }

    fn frame(self) -> Quat {
        let way = self.way.normalize_or(Vec3::Y);
        let side = way.cross(self.flat);
        let side = side.normalize_or(way.any_orthonormal_vector());
        Quat::from_mat3(&Mat3::from_cols(side, way, side.cross(way)))
    }

    /// One between two, `t` of the way. It turns as far from the first for every step.
    pub fn between(self, other: Self, t: f32) -> Self {
        let turn = self.frame().slerp(other.frame(), t);
        let long = self.way.length() + (other.way.length() - self.way.length()) * t;
        Self {
            way: turn * Vec3::Y * long,
            flat: turn * Vec3::Z,
        }
    }
}

impl FeatherRow {
    /// The same with every quill changed.
    pub fn each(&self, change: impl Fn(Quill) -> Quill) -> Self {
        Self {
            count: self.count,
            quills: self.quills.iter().map(|quill| change(*quill)).collect(),
        }
    }

    pub(crate) fn mirrored(&self) -> Self {
        self.each(|quill| quill.each(mirrored))
    }
}

impl Scar {
    /// A row of feathers with roots along `line`, in the pose of `flesh`. The first and the last
    /// feather lie as `ends` say, and those between share the turn from one to the other. So
    /// the row opens and shuts as the limb bends. `width` runs from the shaft to the edge, and
    /// `zipped` from 0 for loose fluff to 1 for a closed blade. `None` if there is nothing
    /// to see.
    pub fn feathers(
        width: f32,
        zipped: f32,
        count: u32,
        flesh: &Field,
        line: &[Vec3],
        ends: [Quill; 2],
    ) -> Option<Self> {
        let last = line.len().checked_sub(1).filter(|last| *last > 0)?;
        let mut points = Vec::with_capacity(line.len());
        let mut quills = Vec::with_capacity(line.len());
        for (i, root) in line.iter().enumerate() {
            let mut anchors = bind(flesh, flesh.settle(*root));
            // The first one tells which way the feather is turned.
            anchors.sort_by(|a, b| b.weight.total_cmp(&a.weight));
            let back = turn_of(flesh, &anchors)?.inverse();
            let quill = ends[0].between(ends[1], i as f32 / last as f32);
            quills.push(quill.turned(back));
            points.push(anchors);
        }
        let row = FeatherRow {
            count: count.clamp(1, MOST_FEATHERS),
            quills: quills.into(),
        };
        let row = Self::sculpting(Brush::Feathers, width, zipped)
            .with_points(points)
            .with_row(row);
        row.is_visible().then_some(row)
    }

    /// Every feather of a row in the pose of `flesh`. Empty if this is something else, or what
    /// it was on is gone.
    pub fn plumes(&self, flesh: &Field) -> Vec<Feather> {
        let dose = self.dose();
        let Some(row) = self.row().filter(|_| dose > 0.0) else {
            return Vec::new();
        };
        let held = self.points().iter().zip(row.quills.iter());
        let held: Vec<_> = held
            .filter_map(|(anchors, quill)| {
                Some((
                    place(flesh, anchors)?,
                    quill.turned(turn_of(flesh, anchors)?),
                ))
            })
            .collect();
        let (Some((_, first)), Some((_, end))) = (held.first(), held.last()) else {
            return Vec::new();
        };
        let last = row.count.saturating_sub(1).max(1) as f32;
        let feather = |i: u32| {
            let t = i as f32 / last;
            let along = t * (held.len() - 1) as f32;
            let before = (along as usize).min(held.len() - 1);
            let after = (before + 1).min(held.len() - 1);
            let quill = first.between(*end, t);
            Feather {
                root: held[before].0.lerp(held[after].0, along - before as f32),
                quill: Quill {
                    way: quill.way * dose,
                    ..quill
                },
                width: self.width() * dose,
            }
        };
        (0..row.count).map(feather).collect()
    }

    /// The same row with so many feathers.
    pub fn with_count(&self, count: u32) -> Self {
        let row = self.row().map(|row| FeatherRow {
            count: count.clamp(1, MOST_FEATHERS),
            ..row.clone()
        });
        row.map_or(self.clone(), |row| self.with_row(row))
    }

    /// The same row with its first and its last feather as `ends` say, in the pose of `flesh`.
    pub fn fanned(&self, flesh: &Field, ends: [Quill; 2]) -> Option<Self> {
        let row = self.row()?;
        let last = self.points().len().saturating_sub(1).max(1) as f32;
        let quills = self.points().iter().enumerate().map(|(i, anchors)| {
            let back = turn_of(flesh, anchors)?.inverse();
            Some(ends[0].between(ends[1], i as f32 / last).turned(back))
        });
        let row = self.with_row(FeatherRow {
            count: row.count,
            quills: quills.collect::<Option<_>>()?,
        });
        row.is_visible().then_some(row)
    }

    /// The same row on a body whose bones have changed. Both are at rest.
    pub(crate) fn moved_row(&self, old: &Field, new: &Field) -> Option<Self> {
        let row = self.row()?;
        let mut points = Vec::new();
        let mut quills = Vec::new();
        for (anchors, quill) in self.points().iter().zip(row.quills.iter()) {
            let (Some(at), Some(turn)) = (place_freely(old, anchors), turn_of(old, anchors)) else {
                continue;
            };
            let mut anchors = bind(new, new.settle(at));
            anchors.sort_by(|a, b| b.weight.total_cmp(&a.weight));
            quills.push(quill.turned(turn_of(new, &anchors)?.inverse() * turn));
            points.push(anchors);
        }
        let row = FeatherRow {
            count: row.count,
            quills: quills.into(),
        };
        let row = self.with_points(points).with_row(row);
        row.is_visible().then_some(row)
    }
}
