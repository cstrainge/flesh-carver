//! Bones that a stroke cannot dig into.
//!
//! The brush digs as if they were not there, and right after each dab the clay is brought back
//! to the bone wherever it went below. That happens on a finer grid than the one that was dug
//! on, so what comes to light has the shape of the bone.

use std::{
    collections::{BTreeSet, HashMap},
    sync::{Mutex, OnceLock, PoisonError},
};

use super::{
    Arc, Clay, EMPTY, Field, NODES, Outcome, Page, SIDE, Scar, Vec3, children, do_same, spread,
};
use crate::{
    memo::{Digest, Key},
    snug::{self, Skeleton},
};

/// The bones of a creature at rest, with what was sculpted on them.
#[derive(Debug)]
pub(crate) struct Floor {
    skeleton: Arc<Skeleton>,
    key: Key,
    strokes: Vec<Vec<Scar>>,
    /// Made when the first stroke gets there.
    bones: OnceLock<Field>,
}

impl Floor {
    pub fn new(body: &Field, strokes: &[Vec<Scar>]) -> Option<Self> {
        let skeleton = body.skeleton()?.clone();
        let mut digest = Digest::new();
        for key in skeleton.bones.rest_keys() {
            digest.put(key);
        }
        Some(Self {
            skeleton,
            key: digest.key(),
            strokes: snug::on_bones(strokes),
            bones: OnceLock::new(),
        })
    }

    pub fn is_like(&self, other: &Self) -> bool {
        let mut both = self.strokes.iter().zip(&other.strokes);
        self.key == other.key
            && self.strokes.len() == other.strokes.len()
            && both.all(|(a, b)| do_same(a, b))
    }

    fn bones(&self) -> &Field {
        self.bones.get_or_init(|| {
            let mut bones = self.skeleton.bones.clone();
            if !self.strokes.is_empty() {
                let mut clay = Clay::new(bones.clone());
                clay.follow(&bones, &self.strokes);
                bones.set_clay(Some(Arc::new(clay)));
            }
            bones
        })
    }

    /// Whether a place at rest is in a bone, or no further than this from one.
    pub fn is_within(&self, p: Vec3, near: f32) -> bool {
        self.away(p) < near && self.distance(p) < near
    }

    fn distance(&self, p: Vec3) -> f32 {
        let bones = self.bones();
        snug::sculpted(bones, p, bones.body_at_rest(p))
    }

    /// How far off a bone is at least.
    fn away(&self, p: Vec3) -> f32 {
        let bones = self.bones();
        let high = bones.coat().map_or(0.0, |coat| coat.clay().high());
        bones.body_at_rest(p) - high
    }
}

/// Whether any of these strokes ends at the bones.
fn any_stops<'a>(strokes: impl IntoIterator<Item = &'a Vec<Scar>>) -> bool {
    let mut strokes = strokes.into_iter();
    strokes.any(|stroke| stroke.iter().any(Scar::stops))
}

impl Clay {
    /// Gets to know the bones under it, for a stroke in hand that [ends](Scar::stops) there.
    pub fn know_bones(&mut self, rest: &Field, strokes: &[Vec<Scar>]) {
        let new = self.mold.body().and_then(|_| Floor::new(rest, strokes));
        self.stand_on(new.map(Arc::new));
    }

    /// Keeps the ones that it knows already if they are the same.
    pub(super) fn stand_on(&mut self, floor: Option<Arc<Floor>>) {
        if !self.stands_on(floor.as_deref()) {
            self.floor = floor;
            self.bony = Arc::default();
        }
    }

    pub(super) fn stands_on(&self, floor: Option<&Floor>) -> bool {
        match (self.floor.as_deref(), floor) {
            (Some(own), Some(other)) => own.is_like(other),
            (own, other) => own.is_none() && other.is_none(),
        }
    }

    /// The bones for these strokes, if one of them ends there. Otherwise it stays with those
    /// that it knows.
    pub(super) fn floor_for(
        &self,
        rest: Option<&Field>,
        strokes: &[Vec<Scar>],
    ) -> Option<Arc<Floor>> {
        let body = self.mold.body();
        if body.is_none() || !any_stops(strokes) {
            return self.floor.clone();
        }
        let known = self.floor.as_deref().filter(|_| rest.is_none());
        let floor = match known {
            Some(floor) => Some(Floor {
                skeleton: floor.skeleton.clone(),
                key: floor.key,
                strokes: snug::on_bones(strokes),
                bones: OnceLock::new(),
            }),
            None => Floor::new(rest.or(body)?, strokes),
        };
        floor.map(Arc::new)
    }

    /// Brings the clay back to the bones wherever the last dab of a stroke that ends there went
    /// below. What was below before the stroke stays there.
    pub(super) fn lay_bare(&mut self) {
        let dug = std::mem::take(&mut self.dug);
        if !dug.is_empty() {
            self.lift(&dug, |clay, at, grid| clay.heights(at, grid, true));
            self.dug.clear();
        }
    }

    /// Brings the clay in these bricks back to the bones, or to how high it is `allowed` to be
    /// there if that is lower. Returns what it changed for that.
    pub(super) fn lift(
        &mut self,
        dug: &BTreeSet<(usize, [i32; 3])>,
        allowed: impl Fn(&Self, [i32; 3], usize) -> Box<Page> + Sync,
    ) -> Vec<(usize, [i32; 3])> {
        let mut lifted = Vec::new();
        let Some(floor) = self.floor.clone() else {
            return lifted;
        };
        let mut fine = BTreeSet::new();
        let mut finest = BTreeSet::new();
        for (grid, at) in dug {
            match grid {
                0 => fine.extend(children(*at)),
                1 => drop(fine.insert(*at)),
                _ => drop(finest.insert(*at)),
            }
        }
        if !self.tables.is_empty() {
            // What is finest there may go deeper between the nodes of the others.
            let inside = fine.iter().flat_map(|at| children(*at));
            finest.extend(inside.filter(|at| self.page_at(*at, 2).is_some()));
        }
        for (grid, bricks) in [(1, fine), (2, finest)] {
            let bricks: Vec<_> = bricks.into_iter().collect();
            let pages = self.lifted(&floor, &bricks, grid, &allowed);
            if pages.is_empty() {
                continue;
            }
            let bricks: Vec<_> = pages.iter().map(|(at, _)| *at).collect();
            self.reserve(&bricks, grid, 0.0);
            self.commit(Outcome { grid, pages });
            lifted.extend(bricks.into_iter().map(|at| (grid, at)));
        }
        lifted
    }

    fn lifted(
        &self,
        floor: &Floor,
        bricks: &[[i32; 3]],
        grid: usize,
        allowed: &(impl Fn(&Self, [i32; 3], usize) -> Box<Page> + Sync),
    ) -> Vec<([i32; 3], Box<Page>)> {
        let brick = self.step(grid) * SIDE as f32;
        // Half the diagonal, and as much again because clay can be steep.
        let is_near = |at: &[i32; 3]| {
            let middle = self.low + Vec3::from_array(at.map(|i| i as f32 + 0.5)) * brick;
            let now = self.rough_base(middle) - self.lookup(middle, false);
            floor.away(middle) < now + (2.0 + self.steepness()) * 0.87 * brick
        };
        let pages = spread(bricks, |at| {
            if !is_near(at) {
                return None;
            }
            let bones = self.bone_heights(floor, *at, grid);
            let now = self.heights(*at, grid, false);
            if now.iter().zip(&*bones).all(|(now, bone)| now >= bone) {
                return None;
            }
            let allowed = allowed(self, *at, grid);
            let least = allowed.iter().zip(&*bones).map(|(a, b)| a.min(*b));
            let missing = least.zip(&*now).map(|(least, now)| least - now);
            if !missing.clone().any(|more| more > 0.0) {
                return None;
            }
            let old = self.page_at(*at, grid);
            let mut new = Box::new(old.map_or(EMPTY, |page| *self.pages[page as usize - 1]));
            for (height, more) in new.iter_mut().zip(missing) {
                *height += more.max(0.0);
            }
            Some((*at, new))
        });
        pages.into_iter().flatten().collect()
    }

    /// How much steeper than usual the clay can be.
    fn steepness(&self) -> f32 {
        self.slope.min(2.0)
    }

    fn node(&self, at: [i32; 3], grid: usize, i: usize) -> Vec3 {
        let node = [i % NODES, i / NODES % NODES, i / NODES / NODES];
        let node = [0, 1, 2].map(|axis| (at[axis] * SIDE as i32 + node[axis] as i32) as f32);
        self.low + Vec3::from_array(node) * self.step(grid)
    }

    /// How high the clay is at the nodes of a brick of one of the finer grids, all of it.
    pub(super) fn heights(&self, at: [i32; 3], grid: usize, before: bool) -> Box<Page> {
        if grid != 1 {
            let height = |i| self.lookup(self.node(at, grid, i), before);
            return Box::new(std::array::from_fn(height));
        }
        let mut all = self.coarse_height(at, before);
        let own = self
            .page_at(at, 1)
            .and_then(|page| self.values(page, before));
        if let Some(own) = own {
            all.iter_mut().zip(own).for_each(|(all, own)| *all += own);
        }
        if !self.tables.is_empty() {
            for (i, all) in all.iter_mut().enumerate() {
                *all += self.sample(self.node(at, 1, i), 2, before);
            }
        }
        all
    }

    /// How high the clay is at the nodes of a brick where it lies on the bones.
    fn bone_heights(&self, floor: &Floor, at: [i32; 3], grid: usize) -> Arc<Page> {
        /// So many are 60 MB.
        const MOST: usize = 20_000;
        let lock = || self.bony.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(page) = lock().get(&(grid, at)) {
            return page.clone();
        }
        let base = (grid == 1).then(|| self.true_base(at));
        let height = |i| {
            let q = self.node(at, grid, i);
            let base = base.as_ref();
            base.map_or_else(|| self.mold.distance(q), |base| base[i]) - floor.distance(q)
        };
        let page: Arc<Page> = Arc::new(std::array::from_fn(height));
        let mut known = lock();
        if known.len() >= MOST {
            known.clear();
        }
        known.insert((grid, at), page.clone());
        page
    }
}

/// How high the bones are at the nodes of bricks of a grid, for those that were asked for. All
/// copies of a clay share it, until one of them is on something else.
#[derive(Debug, Default)]
pub(super) struct Bony(Mutex<HashMap<Place, Arc<Page>>>);

/// A grid and a brick of it.
type Place = (usize, [i32; 3]);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Armature, Bone, Brush, Joint};

    /// An upright limb and what its bones are.
    fn limb() -> [Field; 2] {
        let joint = |y: f32| Joint::new(Vec3::Y * y, 0.12, 0.02);
        let mut body = Armature::new("hip", joint(0.0));
        let root = body.find("hip").unwrap();
        body.grow(root, "knee", joint(0.8), Bone::default());
        let rest = body.compile().unwrap();
        let bones = body.compile_bones(&Default::default(), &rest);
        [rest, bones]
    }

    /// The same places over and over, up and down the front.
    fn stroke(on: &Field, brush: Brush, width: f32, strength: f32, times: usize) -> Scar {
        let mut scar = Scar::sculpting(brush, width, strength);
        let clay = Clay::new(on.clone());
        for i in 0..times {
            let y = 0.4 + 0.04 * ((i % 9) as f32 / 4.0 - 1.0);
            let at = on.raycast(Vec3::new(0.0, y, 1.0), -Vec3::Z).unwrap();
            scar.extend(clay.bind(at));
        }
        scar
    }

    fn sculpted_with(rest: &Field, strokes: &[Vec<Scar>]) -> (Clay, Field) {
        let mut clay = Clay::new(rest.clone());
        clay.follow(rest, strokes);
        let mut body = rest.clone();
        body.set_clay(Some(Arc::new(clay.clone())));
        (clay, body)
    }

    /// How far the bones are from the skin at places in the wound.
    fn gaps(body: &Field, bones: &Field) -> Vec<f32> {
        let mut gaps = Vec::new();
        for i in -4..=4 {
            for k in -4..=4 {
                let from = Vec3::new(0.005 * i as f32, 0.4 + 0.008 * k as f32, 1.0);
                let at = body.raycast(from, -Vec3::Z).unwrap();
                gaps.push(snug::sculpted(bones, at, bones.body_at_rest(at)));
            }
        }
        gaps
    }

    fn least(gaps: &[f32]) -> f32 {
        gaps.iter().copied().fold(f32::INFINITY, f32::min)
    }

    fn most(gaps: &[f32]) -> f32 {
        gaps.iter().copied().fold(f32::NEG_INFINITY, f32::max)
    }

    /// Goes over the same place until it is this deep in the flesh.
    fn dig(on: &Field, width: f32, times: usize, stops: bool) -> Vec<Vec<Scar>> {
        let dig = stroke(on, Brush::Clay, width, -1.0, 27).with_stop(stops);
        vec![vec![dig]; times]
    }

    #[test]
    fn a_cut_ends_at_the_bone() {
        let [rest, bones] = limb();
        let (_, through) = sculpted_with(&rest, &dig(&rest, 0.09, 3, false));
        let deep = least(&gaps(&through, &bones));
        assert!(deep < -0.01, "{deep}");
        for (width, times) in [(0.09, 3), (0.04, 8)] {
            let (_, body) = sculpted_with(&rest, &dig(&rest, width, times, true));
            let gaps = gaps(&body, &bones);
            assert!(least(&gaps) > -1e-3, "{width}: {}", least(&gaps));
            // All of the middle of it is bare.
            let bare = gaps.iter().filter(|gap| gap.abs() < 1e-3).count();
            assert!(bare > gaps.len() / 2, "{width}: {bare} of {}", gaps.len());
        }
    }

    #[test]
    fn what_was_sculpted_on_the_bone_comes_to_light() {
        let [rest, bones] = limb();
        let plain = dig(&rest, 0.09, 3, true);
        let knob = stroke(&bones, Brush::Inflate, 0.02, 1.0, 40).put_in_bone(true);
        let mut knobbly = plain.clone();
        knobbly.push(vec![knob]);
        let (mut clay, smooth) = sculpted_with(&rest, &plain);
        let mut shaped = Clay::new(bones.clone());
        shaped.follow(&bones, &snug::on_bones(&knobbly));
        let mut bones = bones;
        bones.set_clay(Some(Arc::new(shaped)));
        // It stood out of the smooth one.
        assert!(least(&gaps(&smooth, &bones)) < -2e-3);

        // The bone was made after the wound.
        assert!(
            clay.is_behind(&rest, &knobbly)
                .is_none_or(|count| count > 0)
        );
        clay.follow(&rest, &knobbly);
        let mut body = rest.clone();
        body.set_clay(Some(Arc::new(clay.clone())));
        let there = gaps(&body, &bones);
        assert!(least(&there) > -1.5e-3, "{}", least(&there));
        assert_eq!(clay.is_behind(&rest, &knobbly), Some(0));
        let (_, anew) = sculpted_with(&rest, &knobbly);
        for (a, b) in there.iter().zip(gaps(&anew, &bones)) {
            assert!((a - b).abs() < 2e-4, "{a} {b}");
        }
    }

    #[test]
    fn a_wound_can_be_worked_on() {
        let [rest, bones] = limb();
        let wound = dig(&rest, 0.09, 3, true);
        let more = |brush, width, strength| {
            let mut all = wound.clone();
            all.push(vec![
                stroke(&rest, brush, width, strength, 27).with_stop(true),
            ]);
            all
        };
        for (brush, width, strength) in [
            (Brush::Smooth, 0.05, 1.0),
            (Brush::Crease, 0.03, 1.0),
            (Brush::Inflate, 0.03, -1.0),
            (Brush::Flat, 0.05, 1.0),
        ] {
            let (_, body) = sculpted_with(&rest, &more(brush, width, strength));
            let least = least(&gaps(&body, &bones));
            assert!(least > -1.5e-3, "{brush:?}: {least}");
        }
        // It can be covered again.
        let (_, body) = sculpted_with(&rest, &more(Brush::Clay, 0.06, 1.0));
        assert!(most(&gaps(&body, &bones)) > 0.01);
    }

    /// Drawing it bit by bit is the same as doing the whole stroke.
    #[test]
    fn it_ends_there_while_the_hand_still_moves() {
        let [rest, bones] = limb();
        let mut strokes = dig(&rest, 0.09, 3, true);
        let (mut clay, _) = sculpted_with(&rest, &strokes[1..]);
        clay.know_bones(&rest, &strokes);
        clay.begin();
        let last = strokes.pop().unwrap();
        for i in 0..last[0].points().len() {
            clay.sculpt(&last[0], i..i + 1);
        }
        let mut live = rest.clone();
        live.set_clay(Some(Arc::new(clay.clone())));
        let live = gaps(&live, &bones);
        assert!(least(&live) > -1e-3, "{}", least(&live));
        clay.finish(&last);
        strokes.push(last);
        assert_eq!(clay.is_behind(&rest, &strokes), Some(0));
        let (_, anew) = sculpted_with(&rest, &strokes);
        for (a, b) in live.iter().zip(gaps(&anew, &bones)) {
            assert!((a - b).abs() < 2e-5, "{a} {b}");
        }
    }

    /// Two layers that each end at the bone do not get through it together either.
    #[test]
    fn layers_end_there_together() {
        let [rest, bones] = limb();
        let one = dig(&rest, 0.09, 2, true);
        let (plain, alone) = sculpted_with(&rest, &one);
        assert!(least(&gaps(&alone, &bones)) > 5e-3);
        let name: Arc<str> = "deeper".into();
        let mut both = one.clone();
        both.extend(one.iter().map(|stroke| {
            let on_it = |scar: &Scar| scar.on_slider(Some(name.clone()));
            stroke.iter().map(on_it).collect::<Vec<_>>()
        }));
        let mut sheet = plain.sheet(name);
        sheet.follow_here(&both, &|| false);
        let mut stack = super::super::Stack::new(&plain);
        let mut worn = |weight: f32| {
            let mut body = rest.clone();
            body.set_clay(Some(stack.wear(&plain, &[(&sheet, weight)])));
            gaps(&body, &bones)
        };
        let together = worn(1.0);
        assert!(least(&together) > -1e-3, "{}", least(&together));
        assert!(least(&together) < 1e-3, "{}", least(&together));
        // Nothing of that is left behind.
        for (a, b) in worn(0.0).iter().zip(gaps(&alone, &bones)) {
            assert!((a - b).abs() < 2e-5, "{a} {b}");
        }
        for (a, b) in worn(1.0).iter().zip(&together) {
            assert!((a - b).abs() < 2e-5, "{a} {b}");
        }
    }

    /// Such points are asked for when something is posed or colored in small bricks.
    #[test]
    fn only_the_wound_is_open_and_not_what_is_deep_behind_it() {
        let [rest, bones] = limb();
        let cut = |scar: &Scar| scar.with_cut(true);
        let dug = dig(&rest, 0.05, 5, true);
        let strokes: Vec<Vec<_>> = dug.iter().map(|s| s.iter().map(cut).collect()).collect();
        let (clay, body) = sculpted_with(&rest, &strokes);
        assert!(least(&gaps(&body, &bones)) < 0.002);
        let cuts = crate::Cuts::new(&rest, &strokes).unwrap();
        let cuts = cuts.on(&body);
        for i in -8..=8 {
            let angle = 0.1 * i as f32;
            let out = -Vec3::new(angle.sin(), 0.0, angle.cos());
            let skin = body.raycast(Vec3::Y * 0.4 + out, -out).unwrap();
            for deep in 0..8 {
                let p = skin - out * (0.5 * deep as f32 * clay.voxel());
                assert_eq!(cuts.depth(p, None), 0.0, "{deep} at {angle}");
            }
        }
        // All the way down the walls, though no brush was at the skin that is closest to them.
        let mut walls = 0;
        for i in -40..=40 {
            let from = Vec3::new(0.0025 * i as f32, 0.4, 1.0);
            let at = body.raycast(from, -Vec3::Z).unwrap();
            let was = rest.raycast(from, -Vec3::Z).unwrap();
            if was.z - at.z > 0.03 {
                walls += 1;
                assert!(cuts.depth(at, None) > 0.0, "at {at}");
            }
        }
        assert!(walls > 5, "{walls}");
    }

    #[test]
    fn a_brush_with_a_formula_stops_too() {
        let [rest, bones] = limb();
        let recipe = crate::Recipe::new("dig", "rise = -0.3 * fade(away)", &[]).unwrap();
        let recipe = Arc::new(recipe);
        let gaps_with = |stops: bool| {
            let mut strokes = dig(&rest, 0.09, 3, true);
            let (_, body) = sculpted_with(&rest, &strokes);
            let clay = Clay::new(rest.clone());
            let mut scar = Scar::own(recipe.clone(), 0.05, 1.0).with_stop(stops);
            for i in 0..9 {
                let from = Vec3::new(0.0, 0.36 + 0.01 * i as f32, 1.0);
                scar.extend(clay.bind(body.raycast(from, -Vec3::Z).unwrap()));
            }
            strokes.push(vec![scar]);
            let (_, body) = sculpted_with(&rest, &strokes);
            least(&gaps(&body, &bones))
        };
        let [stops, breaks] = [true, false].map(gaps_with);
        assert!(stops > -0.0005, "{stops}");
        assert!(breaks < -0.003, "{breaks}");
    }
}
