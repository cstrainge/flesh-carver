//! Slicing off what hangs past a line.

use std::{
    collections::{BTreeSet, HashMap, VecDeque},
    ops::Range,
    sync::Arc,
};

use super::{
    Brush, Clay, Deed, EMPTY, LEAST, NODES, Outcome, PAGE, Page, PosedPlate, SIDE, Scar, Vec3,
    axis, radius, spread,
};

/// How far off flesh is at most said to be right where the skin was, in coarse voxels. That
/// ends half of it around that. With much less, what is gone shows as specks from afar.
const EMPTIED: f32 = 8.0;
/// How many bricks of each grid a cut may go through.
const MOST: [usize; 2] = [60_000, 12_000];
/// With fewer than this, all that comes off is done on the fine grid.
const SMALL: usize = 6_000;
/// How far from the cut the fine grid is always good for something, in coarse voxels.
const CLOSE: f32 = 3.0;
/// How far from the cut the distance to the mold has to be exact, in coarse voxels. That jumps
/// between muscles deep inside, so more would only make the clay steep.
const EXACT: f32 = 1.5;
/// Half the diagonal of a brick, in bricks.
const HALF: f32 = 0.87;

type Spots = [f32; SIDE * SIDE * SIDE];

/// Where to cut.
#[derive(Clone, Copy, Debug)]
pub(super) struct Cut {
    from: Vec3,
    /// Along the line and into the flesh, both as far as the cut has to meet flesh.
    sides: [Vec3; 2],
    /// Towards what comes off.
    out: Vec3,
}

impl Cut {
    fn new([a, b, deep, gone]: [Vec3; 4]) -> Option<Self> {
        let along = b - a;
        let line = along.try_normalize()?;
        let down = deep - a.lerp(b, 0.5);
        let down = down - line * down.dot(line);
        let out = line.cross(down.try_normalize()?);
        let out = if (gone - a).dot(out) < 0.0 { -out } else { out };
        Some(Self {
            from: a,
            sides: [along, down],
            out,
        })
    }

    /// How far a place is past the cut.
    fn past(&self, q: Vec3) -> f32 {
        (q - self.from).dot(self.out)
    }

    /// Whether a place next to the cut is where the line went.
    fn is_on(&self, q: Vec3, spare: f32) -> bool {
        self.sides.iter().all(|side| {
            let long = side.length();
            let at = (q - self.from).dot(*side) / long;
            (-spare..long + spare).contains(&at)
        })
    }
}

/// How far each node of some bricks is from the skin once something is gone, and from the mold.
/// Nothing is known of nodes at the end of the last brick.
struct Hole {
    grid: usize,
    bricks: Vec<[i32; 3]>,
    /// Whether more comes off around these.
    is_part: bool,
    bases: Vec<Box<Page>>,
    wanted: Vec<[Option<f32>; PAGE]>,
}

/// The nodes of some bricks. Those on the border belong to the brick that starts there.
struct Nodes<T> {
    places: HashMap<[i32; 3], usize>,
    values: Vec<[T; SIDE * SIDE * SIDE]>,
}

impl<T: Copy> Nodes<T> {
    fn spot(&self, node: [i32; 3]) -> Option<(usize, usize)> {
        let side = SIDE as i32;
        let place = self.places.get(&node.map(|i| i.div_euclid(side)))?;
        let [x, y, z] = node.map(|i| i.rem_euclid(side) as usize);
        Some((*place, x + SIDE * (y + SIDE * z)))
    }

    fn get(&self, node: [i32; 3]) -> Option<T> {
        let (brick, i) = self.spot(node)?;
        Some(self.values[brick][i])
    }
}

fn next_to(node: [i32; 3]) -> impl Iterator<Item = [i32; 3]> {
    (0..6).map(move |k| {
        let mut next = node;
        next[k / 2] += if k % 2 == 0 { 1 } else { -1 };
        next
    })
}

fn all_around(at: [i32; 3]) -> impl Iterator<Item = [i32; 3]> {
    (0..27).map(move |i| [at[0] + i % 3 - 1, at[1] + i / 3 % 3 - 1, at[2] + i / 9 - 1])
}

const NODES_OF: Range<usize> = 0..SIDE * SIDE * SIDE;

fn node_of(brick: [i32; 3], i: usize) -> [i32; 3] {
    let node = [i % SIDE, i / SIDE % SIDE, i / SIDE / SIDE];
    [0, 1, 2].map(|axis| brick[axis] * SIDE as i32 + node[axis] as i32)
}

impl Clay {
    fn cut_places(&self, scar: &Scar) -> Option<[Vec3; 4]> {
        let places = scar.points().iter().map(|point| self.mold.place(point));
        let places: Option<Vec<_>> = places.collect();
        places?.try_into().ok()
    }

    /// All cuts through this clay.
    pub(super) fn cuts(&self) -> Vec<Cut> {
        let scars = self.strokes.iter().flat_map(|(deed, _)| match deed {
            Deed::Stroke(scars) => &scars[..],
            _ => &[],
        });
        let trims = scars.filter(|scar| matches!(scar.brush(), Some((Brush::Trim, _))));
        let cuts = trims.filter_map(|scar| Cut::new(self.cut_places(scar)?));
        cuts.chain(self.cuts.iter().copied()).collect()
    }

    /// The plates and solid limbs that have nothing left to sit on, because the flesh under
    /// them was sliced off.
    pub(crate) fn severed(&self) -> Vec<Arc<str>> {
        let cuts = self.cuts();
        let Some(body) = self.body().filter(|_| !cuts.is_empty()) else {
            return Vec::new();
        };
        let is_gone = |plate: &&PosedPlate| {
            // The middle of the limb that it is on. Skin near a cut can be anywhere.
            let bones = self.bones.iter().map(|bone| {
                let (t, away) = axis(&bone.rest, plate.origin);
                let middle = bone.rest.start().lerp(bone.rest.end(), t);
                (away - radius(&bone.rest, t), middle)
            });
            let Some((_, root)) = bones.min_by(|a, b| a.0.total_cmp(&b.0)) else {
                return false;
            };
            cuts.iter().any(|cut| cut.past(root) > 0.0)
                && self.mold.distance(root) > self.lookup(root, false)
        };
        let plates = body.plates().iter().filter(is_gone);
        plates.map(|plate| plate.name.clone()).collect()
    }

    /// Slices off all flesh that hangs together past a cut: the first two places are the ends
    /// of a line over the skin, the third is how deep it goes, and the last is on the side that
    /// comes off. What is past the cut but does not hang on it stays.
    pub(super) fn trim(&mut self, places: [Vec3; 4]) {
        let Some(cut) = Cut::new(places) else {
            return;
        };
        self.clock += 1;
        // What is small, like a claw, is too thin for the coarse grid.
        let small = self.bricks_past(&cut, 1, f32::MAX);
        if let Some(bricks) = small.filter(|bricks| bricks.len() < SMALL) {
            let hole = self.hole(&cut, 1, bricks, false);
            self.empty(&cut, &hole);
        } else if let Some(bricks) = self.bricks_past(&cut, 0, f32::MAX) {
            // Of what is large only the cut itself has to be that exact.
            let close = self.bricks_past(&cut, 1, CLOSE * self.voxel);
            let holes = [Some((0, bricks)), close.map(|bricks| (1, bricks))];
            let holes = holes.into_iter().flatten();
            let holes: Vec<_> = holes
                .map(|(grid, at)| self.hole(&cut, grid, at, grid > 0))
                .collect();
            for hole in &holes {
                self.empty(&cut, hole);
            }
        }
        self.add_up();
    }

    /// The bricks that may have something to take away, or `None` if that is too many.
    /// Only those this close to the cut count.
    fn bricks_past(&self, cut: &Cut, grid: usize, close: f32) -> Option<Vec<[i32; 3]>> {
        let voxel = self.step(grid);
        let brick = voxel * SIDE as f32;
        let spare = HALF * brick + voxel;
        let middle =
            |at: [i32; 3]| self.low + (Vec3::from_array(at.map(|i| i as f32)) + 0.5) * brick;
        let is_in = |at: [i32; 3]| {
            let cell = Self::cell_of(at, grid);
            let q = middle(at);
            let past = cut.past(q);
            if self.slot(cell).is_none() || past.abs() > close {
                return false;
            }
            let distance = self.rough_base(q) - self.lookup(q, false);
            distance < spare && past > distance - 2.0 * spare
        };
        // All along the line, and as deep as it goes.
        let mut found = BTreeSet::new();
        let mut next = VecDeque::new();
        let steps = cut
            .sides
            .map(|side| (2.0 * side.length() / brick).ceil().max(1.0) as usize);
        for i in 0..=steps[0] {
            for k in 0..=steps[1] {
                let at = cut.from
                    + cut.sides[0] * (i as f32 / steps[0] as f32)
                    + cut.sides[1] * (k as f32 / steps[1] as f32);
                let at = ((at - self.low) / brick).floor().as_ivec3().to_array();
                if is_in(at) && found.insert(at) {
                    next.push_back(at);
                }
            }
        }
        while let Some(at) = next.pop_front() {
            if found.len() > MOST[grid] {
                return None;
            }
            for at in next_to(at) {
                if !found.contains(&at) && is_in(at) {
                    found.insert(at);
                    next.push_back(at);
                }
            }
        }
        // What is around the skin changes too.
        let far = 0.5 * EMPTIED * self.voxel / brick;
        // It goes on beyond some of them, and the last ones only tell the others about that.
        let rings = far.ceil() as usize + usize::from(close < f32::MAX);
        let mut all = found;
        for _ in 0..rings {
            all = all.into_iter().flat_map(all_around).collect();
        }
        let is_there = |at: &[i32; 3]| self.slot(Self::cell_of(*at, grid)).is_some();
        Some(all.into_iter().filter(is_there).collect())
    }

    /// Finds out what comes off in these bricks, and changes nothing yet.
    fn hole(&mut self, cut: &Cut, grid: usize, bricks: Vec<[i32; 3]>, is_part: bool) -> Hole {
        let voxel = self.step(grid);
        let bricks = &bricks[..];
        self.reserve(bricks, grid, 0.0);
        let seen = bricks.iter().map(|at| Self::cell_of(*at, grid));
        self.patch.marks.seen.extend(seen.collect::<BTreeSet<_>>());

        let this = &*self;
        let place = |node: [i32; 3]| this.low + Vec3::from_array(node.map(|i| i as f32)) * voxel;
        let bases = spread(bricks, |at| {
            if grid > 0 {
                return this.even_base(*at, grid);
            }
            let cell = this.cell_at(*at).expect("it was reserved");
            Box::new(*this.pages[cell.base as usize - 1])
        });
        let numbers: Vec<_> = (0..bricks.len()).collect();
        let distances = spread(&numbers, |k| {
            let mut spots: Spots = [0.0; SIDE * SIDE * SIDE];
            for (i, spot) in spots.iter_mut().enumerate() {
                let node = [i % SIDE, i / SIDE % SIDE, i / SIDE / SIDE];
                let base = bases[*k][node[0] + NODES * (node[1] + NODES * node[2])];
                *spot = base - this.lookup(place(node_of(bricks[*k], i)), false);
            }
            spots
        });
        let places: HashMap<_, _> = bricks.iter().copied().zip(0..).collect();
        let distances = Nodes {
            places,
            values: distances,
        };

        // Flesh that the cut is closer to than the skin, on both sides, as far as it hangs
        // together.
        let is_flesh = |node: [i32; 3]| distances.get(node).is_some_and(|away| away < 0.0);
        let changes = |node: [i32; 3]| {
            let away = distances.get(node);
            away.is_some_and(|away| away < 0.0 && cut.past(place(node)) > away)
        };
        let most = EMPTIED * self.voxel;
        // Whether the cut changes a node.
        let mut is_cut = Nodes {
            places: distances.places.clone(),
            values: vec![[false; SIDE * SIDE * SIDE]; bricks.len()],
        };
        let mut next = VecDeque::new();
        for at in bricks {
            for i in NODES_OF {
                let node = node_of(*at, i);
                let q = place(node);
                let is_start = (0.0..1.5 * voxel).contains(&cut.past(q));
                if is_start && cut.is_on(q, 0.5 * voxel) && is_flesh(node) {
                    let (brick, i) = is_cut.spot(node).expect("it is in one of them");
                    is_cut.values[brick][i] = true;
                    next.push_back(node);
                }
            }
        }
        let mut around = VecDeque::new();
        while let Some(node) = next.pop_front() {
            for near in next_to(node) {
                let Some((brick, i)) = is_cut.spot(near) else {
                    continue;
                };
                if is_cut.values[brick][i] {
                    continue;
                }
                if changes(near) {
                    is_cut.values[brick][i] = true;
                    next.push_back(near);
                } else if !is_flesh(near) {
                    is_cut.values[brick][i] = true;
                    around.push_back(near);
                }
            }
        }
        // As far around it as that makes a difference.
        while let Some(node) = around.pop_front() {
            for near in next_to(node) {
                if let Some((brick, i)) = is_cut.spot(near)
                    && !is_cut.values[brick][i]
                    && (0.0..0.5 * most).contains(&distances.values[brick][i])
                {
                    is_cut.values[brick][i] = true;
                    around.push_back(near);
                }
            }
        }
        // How far it is at least from there to what stays past the cut, in voxels.
        let mut room = Nodes {
            places: distances.places.clone(),
            values: vec![[f32::MAX; SIDE * SIDE * SIDE]; bricks.len()],
        };
        let mut last = Vec::new();
        for at in bricks {
            for i in NODES_OF {
                let node = node_of(*at, i);
                let (brick, i) = is_cut.spot(node).expect("it is in one of them");
                if !is_cut.values[brick][i] && changes(node) {
                    room.values[brick][i] = 0.0;
                    last.push(node);
                }
            }
        }
        // Nodes next to each other can be this close to it, compared with the steps to there.
        const STEP: f32 = 0.577;
        let mut steps = 0.0;
        while !last.is_empty() && steps * STEP * voxel < 2.0 * most {
            steps += 1.0;
            for node in std::mem::take(&mut last) {
                for near in next_to(node) {
                    if let Some((brick, i)) = room.spot(near)
                        && is_cut.values[brick][i]
                        && room.values[brick][i] == f32::MAX
                    {
                        room.values[brick][i] = (steps - 1.0) * STEP;
                        last.push(near);
                    }
                }
            }
        }

        let wanted = |node: [i32; 3]| {
            let away = distances.get(node)?;
            if !is_cut.get(node)? {
                return Some(away);
            }
            // More of it in the middle, so that a ray gets through in a few steps.
            let past = cut.past(place(node)).min(most - away.min(0.0));
            let past = past.min(room.get(node)? * voxel);
            // Falls off around the old skin, so that it does not end in a wall.
            Some(away.max(past - away.max(0.0)))
        };
        let wanted = spread(&numbers, |k| {
            let mut page = [None; PAGE];
            for (i, wanted_here) in page.iter_mut().enumerate() {
                let node = [i % NODES, i / NODES % NODES, i / NODES / NODES];
                let first = bricks[*k].map(|i| i * SIDE as i32);
                *wanted_here = wanted([0, 1, 2].map(|axis| first[axis] + node[axis] as i32));
            }
            page
        });
        Hole {
            grid,
            bricks: bricks.to_vec(),
            is_part,
            bases,
            wanted,
        }
    }

    fn empty(&mut self, cut: &Cut, hole: &Hole) {
        let Hole {
            grid,
            bricks,
            is_part,
            ..
        } = hole;
        let grid = *grid;
        let voxel = self.step(grid);
        let this = &*self;
        let place = |node: [i32; 3]| this.low + Vec3::from_array(node.map(|i| i as f32)) * voxel;
        let numbers: Vec<_> = (0..bricks.len()).collect();
        let pages = spread(&numbers, |k| {
            let at = bricks[*k];
            // Half of one would end in a wall.
            let is_whole = hole.wanted[*k].iter().all(Option::is_some);
            if *is_part && !is_whole {
                return None;
            }
            let old = this.page_at(at, grid);
            let mut new =
                Box::new(old.map_or(EMPTY, |page| Page::clone(&this.pages[page as usize - 1])));
            let mut most = 0.0f32;
            for (i, height) in new.iter_mut().enumerate() {
                let node = [i % NODES, i / NODES % NODES, i / NODES / NODES];
                let node = [0, 1, 2].map(|axis| at[axis] * SIDE as i32 + node[axis] as i32);
                if let Some(wanted) = hole.wanted[*k][i] {
                    let q = place(node);
                    // Around the middle of a limb the evened out distance is off, which would
                    // leave a tip in the middle of the cut.
                    let base = match grid > 0 && cut.past(q).abs() < EXACT * this.voxel {
                        true => this.mold.distance(q),
                        false => hole.bases[*k][i],
                    };
                    let now = base - wanted - this.others(q, grid);
                    most = most.max((now - *height).abs());
                    *height = now;
                }
            }
            (most >= LEAST * voxel).then_some((at, new))
        });
        let pages = pages.into_iter().flatten().collect();
        self.commit(Outcome { grid, pages });
    }
}
