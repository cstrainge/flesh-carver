//! Taking clay along to a body of which some has changed.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use rayon::prelude::*;

use super::{Bone, Clay, Deed, Field, Marks, Mold, RESOLUTION, SIDE, bones, node_distance};

/// How much bigger or smaller the body may be before the size of the voxels does not go with
/// it anymore.
const GROWTH: f32 = 0.25;
/// A mold that is this near to where it was, in voxels, is still there.
const STILL: f32 = 1e-3;

/// Another body for clay to go on, and what is different about it.
pub(super) struct Shift {
    mold: Arc<Mold>,
    voxel: f32,
    /// Coarse bricks where the distance to the skin is not what it was, and how far from the
    /// skin that starts.
    bricks: HashMap<[i32; 3], f32>,
    /// How far from the skin every stroke goes by it, on top of how wide it is.
    near: f32,
    /// Bones that are different, new or gone.
    bones: HashSet<Arc<str>>,
}

impl Shift {
    /// How many coarse bricks are different.
    pub(super) fn len(&self) -> usize {
        self.bricks.len()
    }

    /// Whether something has to be done again because of this.
    pub(super) fn moves(&self, deed: &Deed, marks: &Marks) -> bool {
        let (is_on_it, width) = match deed {
            // One pull goes through all of the skin.
            Deed::Tight(_) => return !self.bricks.is_empty() || !self.bones.is_empty(),
            Deed::Crease(crease) => (false, crease.radius()),
            Deed::Stroke(stroke) => {
                let anchors = stroke.iter().flat_map(|scar| scar.points()).flatten();
                let mut bones = anchors.map(|anchor| &*anchor.bone);
                let widths = stroke.iter().map(|scar| match scar.brush() {
                    // A lump can be pulled from further off than the brush is wide.
                    Some((brush, _)) if brush.grabs() => 2.0 * scar.width(),
                    _ => scar.width(),
                });
                let is_on_it = bones.any(|bone| self.bones.contains(bone));
                (is_on_it, widths.fold(0.0, f32::max))
            }
        };
        let reach = self.near + width;
        let is_changed = |at: &[i32; 3]| self.bricks.get(at).is_some_and(|away| *away < reach);
        is_on_it || marks.seen.iter().any(is_changed) || marks.changed.iter().any(is_changed)
    }
}

impl Clay {
    /// Whether it can go on another body with only that made anew which is different there. It
    /// has to know what each stroke did.
    pub fn can_move_to(&self, rest: &Field) -> bool {
        let Mold::Body(_) = &*self.mold else {
            return false;
        };
        let voxel = rest.bounding_sphere().1 / RESOLUTION;
        let growth = voxel * self.coarser / self.voxel - 1.0;
        !self.is_bare() && self.remembers(0) && growth.abs() < GROWTH
    }

    /// What is different about another body.
    pub(super) fn shift_to(&self, rest: &Field) -> Shift {
        let mut body = rest.clone();
        body.set_clay(None);
        let mold = Arc::new(Mold::Body(Box::new(body.with_shortcuts())));
        let shapes = |bones: &[Bone]| -> HashMap<_, _> {
            let shape = |bone: &Bone| (bone.name.clone(), format!("{:?}", bone.rest));
            bones.iter().map(shape).collect()
        };
        let then = shapes(&self.bones);
        let now = shapes(&mold.body().map_or(Vec::new(), bones));
        let names = now.keys().chain(then.keys());
        let changed = names.filter(|name| now.get(*name) != then.get(*name));
        let bones = changed.cloned().collect();

        // Where there is a cell, and where a stroke looked without one.
        let cells = self.index.iter().enumerate().filter(|(_, cell)| **cell > 0);
        let mut bricks: HashSet<_> = cells.map(|(slot, _)| self.brick_of(slot)).collect();
        for (_, patch) in &self.strokes {
            bricks.extend(patch.iter().flat_map(|patch| &patch.marks.seen));
        }
        // The corners, the middles of the sides, and so on. Bricks share most of them.
        let half = (SIDE / 2) as i32;
        let nodes = |at: [i32; 3]| {
            (0..27).map(move |i| {
                let node = [i % 3, i / 3 % 3, i / 9];
                [0, 1, 2].map(|axis| at[axis] * SIDE as i32 + node[axis] * half)
            })
        };
        let all: HashSet<_> = bricks.iter().flat_map(|at| nodes(*at)).collect();
        let all: Vec<_> = all.into_iter().collect();
        let moved = |at: &[i32; 3]| {
            let [then, now] =
                [&self.mold, &mold].map(|mold| node_distance(mold, self.low, self.voxel, *at));
            let is_moved = (then - now).abs() > STILL * self.voxel;
            is_moved.then(|| (*at, then.abs().min(now.abs())))
        };
        let moved: HashMap<_, _> = all.par_iter().filter_map(moved).collect();
        let away = |at: [i32; 3]| {
            let moved = nodes(at).filter_map(|node| moved.get(&node).copied());
            moved.reduce(f32::min).map(|away| (at, away))
        };
        let bricks = bricks.into_iter().filter_map(away).collect();
        Shift {
            mold,
            voxel: self.voxel,
            bricks,
            // The nearest node that was looked at can be this far, and there is clay on the skin.
            near: 0.44 * SIDE as f32 * self.voxel + self.high - self.deepest,
            bones,
        }
    }

    /// How many of the strokes in it have to be done again there, not counting those that are on
    /// top of others.
    pub(super) fn moved_by(&self, shift: &Shift) -> usize {
        let strokes = self.strokes.iter();
        let marks = strokes.filter_map(|(deed, patch)| Some((deed, &patch.as_ref()?.marks)));
        marks
            .filter(|(deed, marks)| shift.moves(deed, marks))
            .count()
    }

    /// Goes on the other body. What has to be done again there must be out of it already.
    pub(super) fn move_to(&mut self, shift: Shift) {
        debug_assert_eq!(shift.voxel, self.voxel);
        self.bones = shift.mold.body().map_or(Vec::new(), bones);
        self.mold = shift.mold;
        self.known = Arc::default();
        self.bony = Arc::default();
        self.folds = None;
        let cell = |at: &[i32; 3]| Some((*at, self.index[self.slot(*at)?].checked_sub(1)?));
        let stale: Vec<_> = shift.bricks.keys().filter_map(cell).collect();
        // Rough ones have to be right as well, for what is under them now.
        let (at, cells): (Vec<_>, Vec<_>) = stale.into_iter().unzip();
        let known = self.survey(at, true).run();
        self.clock += 1;
        for (cell, page) in cells.into_iter().zip(&known.pages) {
            let cell = &mut self.cells[cell as usize];
            cell.is_exact = true;
            let base = cell.base;
            self.write(base, page.clone());
            let i = base as usize - 1;
            (self.highs[i], self.lows[i], self.slopes[i]) = (0.0, 0.0, 0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Armature, Brush, CrossSection, Joint, Part, Scar, TaperedCapsule, Vec3};

    /// A bar with fingers on it, the second of which has this long and thick a tip.
    fn hand(long: f32, thick: f32) -> Field {
        let limb = |name: String, from: Vec3, to: Vec3, radii: [f32; 2]| {
            let section = [CrossSection::default(); 2];
            let limb = TaperedCapsule::new(from, to, radii[0], radii[1], Vec3::Z, section);
            Part {
                name: name.into(),
                rest: limb.clone(),
                posed: limb,
                softness: 0.012,
                detail: None,
                is_muscle: false,
                continues: false,
                is_secondary: false,
                rooting: crate::Rooting::GoesOn,
            }
        };
        let (from, to) = (-0.3 * Vec3::X, 0.3 * Vec3::X);
        let mut parts = vec![limb("palm".into(), from, to, [0.06; 2])];
        for i in 0..4 {
            let start = Vec3::new(-0.27 + 0.18 * i as f32, 0.0, 0.0);
            let (long, thick) = if i == 1 { (long, thick) } else { (0.1, 0.03) };
            let knuckle = start + 0.16 * Vec3::Y;
            parts.push(limb(format!("{i}.1"), start, knuckle, [0.035, 0.03]));
            let tip = knuckle + long * Vec3::Y;
            parts.push(limb(format!("{i}.2"), knuckle, tip, [thick, 0.8 * thick]));
        }
        Field::new(parts)
    }

    /// A stroke up a finger, or across the palm below it.
    fn stroke(clay: &Clay, brush: Brush, finger: usize, is_on_palm: bool) -> Vec<Scar> {
        let mut scar = Scar::sculpting(brush, 0.02, 0.5);
        for i in 0..10 {
            let x = -0.27 + 0.18 * finger as f32;
            let along = i as f32 * 0.01;
            let (from, way) = match is_on_palm {
                true => (Vec3::new(x + along - 0.05, -0.04, 0.3), -Vec3::Z),
                false => (Vec3::new(x, 0.14 + along, 0.3), -Vec3::Z),
            };
            let at = hand(0.1, 0.03).raycast(from, way).expect("it is there");
            scar.extend(clay.bind(at));
        }
        vec![scar]
    }

    #[test]
    fn a_changed_finger_leaves_the_others_alone() {
        let then = hand(0.1, 0.03);
        let bare = Clay::new(then.clone());
        let brushes = [Brush::Clay, Brush::Inflate, Brush::Smooth, Brush::Crease];
        let strokes: Vec<_> = (0..16)
            .map(|i| stroke(&bare, brushes[(i / 4 + i) % 4], i % 4, i >= 8))
            .collect();
        for (long, thick) in [(0.16, 0.045), (0.06, 0.02)] {
            let mut clay = bare.clone();
            clay.follow(&then, &strokes);
            let now = hand(long, thick);
            assert!(!clay.fits(&now) && clay.can_move_to(&now));
            let shift = clay.shift_to(&now);
            let moved = clay.moved_by(&shift);
            assert!((2..=4).contains(&moved), "{moved} of 16");

            // A stroke more and one less, at the same time.
            let mut wanted = strokes.clone();
            wanted.push(stroke(&bare, Brush::Clay, 3, false));
            wanted.remove(14);
            clay.follow(&now, &wanted);
            assert!(clay.fits(&now) && clay.holds(&wanted));
            assert_eq!(clay.is_behind(&now, &wanted), Some(0));

            // The same grid with all of it from the start.
            let mut anew = Clay::with_voxel(None, clay.mold.clone(), clay.voxel);
            (anew.low, anew.first, anew.size) = (clay.low, clay.first, clay.size);
            anew.index = vec![0; clay.index.len()];
            for stroke in &wanted {
                anew.add(stroke);
            }
            let [a, b] = [&clay, &anew].map(|clay| {
                let mut body = now.clone();
                body.set_clay(Some(Arc::new(clay.clone())));
                body
            });
            let mut most = 0.0f32;
            for k in 0..8_000 {
                let at = |step: f32| (k as f32 * step).fract();
                let p = Vec3::new(
                    0.7 * at(0.618_034) - 0.35,
                    0.45 * at(0.754_878) - 0.08,
                    0.14 * at(0.569_84) - 0.07,
                );
                most = most.max((a.distance(p).value - b.distance(p).value).abs());
            }
            assert!(most < 0.05 * clay.voxel, "{} voxels", most / clay.voxel);
            assert!(
                clay.high() > 1.5 * clay.voxel,
                "only {} voxels on it",
                clay.high() / clay.voxel
            );
        }
    }

    #[test]
    fn tight_skin_only_measures_what_changed() {
        let tight = |long: f32| {
            let joint = |x: f32, y: f32, r: f32| Joint::new(Vec3::new(x, y, 0.0), r, 0.012);
            let mut body = Armature::new("palm.0", joint(-0.27, 0.0, 0.05));
            let mut palm = body.find("palm.0").unwrap();
            for i in 0..4 {
                let x = -0.27 + 0.18 * i as f32;
                if i > 0 {
                    let next = joint(x, 0.0, 0.05);
                    palm = body.grow(palm, format!("palm.{i}"), next, crate::Bone::default());
                }
                let long = if i == 1 { long } else { 0.25 };
                let tip = joint(x, long, 0.03);
                body.grow(palm, format!("finger.{i}"), tip, crate::Bone::default());
            }
            body.set_tight(0.6);
            body.compile().unwrap()
        };
        let then = tight(0.25);
        let mut clay = Clay::new(then.clone());
        clay.follow(&then, &[]);
        let known = clay.cells.len();
        let low = clay.low;

        let now = tight(0.28);
        let changed = clay.shift_to(&now).len();
        assert!(2 * changed < known, "{changed} of {known} bricks");
        clay.follow(&now, &[]);
        assert!(clay.fits(&now) && clay.low == low, "it kept its grid");

        // The same grid with all of it from the start.
        let mut anew = Clay::with_voxel(None, clay.mold.clone(), clay.voxel);
        (anew.low, anew.first, anew.size) = (clay.low, clay.first, clay.size);
        anew.index = vec![0; clay.index.len()];
        let pull = anew.own_tight(&[]);
        for task in anew.tasks(None, pull.as_ref(), &[], &[]) {
            anew.carry_out(task);
        }
        let voxel = clay.voxel;
        let [a, b] = [clay, anew].map(|clay| {
            let mut body = now.clone();
            body.set_clay(Some(Arc::new(clay)));
            body
        });
        let mut most = 0.0f32;
        for k in 0..8_000 {
            let at = |step: f32| (k as f32 * step).fract();
            let from = Vec3::new(0.7 * at(0.618_034) - 0.35, 0.45 * at(0.754_878) - 0.08, 0.3);
            if let Some(p) = a.raycast(from, -Vec3::Z) {
                most = most.max(b.distance(p).value.abs());
            }
        }
        assert!(most < 0.05 * voxel, "{} voxels", most / voxel);
    }
}
